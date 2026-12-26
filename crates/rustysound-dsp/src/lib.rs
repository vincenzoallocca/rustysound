//! Real-time-safe Rust DSP building blocks.
//!
//! This is an independently implemented starter chain, not a port or
//! numerically equivalent replacement for FxSound's proprietary/reference
//! processing graph. All coefficient calculation happens on configuration
//! calls; process_interleaved performs no heap allocation.

pub const EQ_BAND_FREQUENCIES_HZ: [f32; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
pub const MAX_CHANNELS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DspError {
    InvalidSampleRate,
    InvalidChannelCount,
    InvalidBand,
    InvalidGain,
    InvalidBufferLength,
}

#[derive(Debug, Clone, Copy)]
struct BiquadCoefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BiquadCoefficients {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn peaking_eq(sample_rate_hz: f32, frequency_hz: f32, gain_db: f32, q: f32) -> Self {
        if gain_db.abs() < 0.0001 || frequency_hz >= sample_rate_hz * 0.49 {
            return Self::IDENTITY;
        }

        let a = 10.0_f32.powf(gain_db / 40.0);
        let omega = 2.0 * std::f32::consts::PI * frequency_hz / sample_rate_hz;
        let alpha = omega.sin() / (2.0 * q);
        let cos = omega.cos();
        let a0 = 1.0 + alpha / a;

        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, input: f32, coefficients: BiquadCoefficients) -> f32 {
        let output = coefficients.b0 * input + self.z1;
        self.z1 = coefficients.b1 * input - coefficients.a1 * output + self.z2;
        self.z2 = coefficients.b2 * input - coefficients.a2 * output;
        output
    }
}

/// Ten-band peaking equalizer with fixed state for up to eight channels.
#[derive(Debug, Clone)]
pub struct GraphicEq10 {
    sample_rate_hz: f32,
    channels: usize,
    gains_db: [f32; 10],
    coefficients: [BiquadCoefficients; 10],
    states: [[BiquadState; MAX_CHANNELS]; 10],
}

impl GraphicEq10 {
    pub fn new(sample_rate_hz: u32, channels: usize) -> Result<Self, DspError> {
        if sample_rate_hz < 8_000 {
            return Err(DspError::InvalidSampleRate);
        }
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(DspError::InvalidChannelCount);
        }

        let mut eq = Self {
            sample_rate_hz: sample_rate_hz as f32,
            channels,
            gains_db: [0.0; 10],
            coefficients: [BiquadCoefficients::IDENTITY; 10],
            states: [[BiquadState::default(); MAX_CHANNELS]; 10],
        };
        eq.rebuild_coefficients();
        Ok(eq)
    }

    pub fn set_band_gain_db(&mut self, band: usize, gain_db: f32) -> Result<(), DspError> {
        if band >= EQ_BAND_FREQUENCIES_HZ.len() {
            return Err(DspError::InvalidBand);
        }
        if !gain_db.is_finite() || !(-12.0..=12.0).contains(&gain_db) {
            return Err(DspError::InvalidGain);
        }
        self.gains_db[band] = gain_db;
        self.coefficients[band] = BiquadCoefficients::peaking_eq(
            self.sample_rate_hz,
            EQ_BAND_FREQUENCIES_HZ[band],
            gain_db,
            1.0,
        );
        self.states[band] = [BiquadState::default(); MAX_CHANNELS];
        Ok(())
    }

    pub fn band_gains_db(&self) -> &[f32; 10] {
        &self.gains_db
    }

    /// Process interleaved f32 samples in place, without allocating.
    pub fn process_interleaved(&mut self, samples: &mut [f32]) -> Result<(), DspError> {
        if samples.len() % self.channels != 0 {
            return Err(DspError::InvalidBufferLength);
        }

        for frame in samples.chunks_exact_mut(self.channels) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut value = *sample;
                for band in 0..EQ_BAND_FREQUENCIES_HZ.len() {
                    value = self.states[band][channel].process(value, self.coefficients[band]);
                }
                *sample = value;
            }
        }
        Ok(())
    }

    fn rebuild_coefficients(&mut self) {
        for band in 0..EQ_BAND_FREQUENCIES_HZ.len() {
            self.coefficients[band] = BiquadCoefficients::peaking_eq(
                self.sample_rate_hz,
                EQ_BAND_FREQUENCIES_HZ[band],
                self.gains_db[band],
                1.0,
            );
        }
    }
}

/// Minimal processor chain: preamp followed by the ten-band equalizer.
#[derive(Debug, Clone)]
pub struct DspProcessor {
    enabled: bool,
    preamp_gain: f32,
    equalizer: GraphicEq10,
}

impl DspProcessor {
    pub fn new(sample_rate_hz: u32, channels: usize) -> Result<Self, DspError> {
        Ok(Self {
            enabled: true,
            preamp_gain: 1.0,
            equalizer: GraphicEq10::new(sample_rate_hz, channels)?,
        })
    }

    /// Apply the persisted application configuration before the audio worker starts.
    /// Coefficients and validation are performed here, never in the sample callback.
    pub fn configure(&mut self, settings: &rustysound_core::AppSettings) -> Result<(), DspError> {
        if !settings.effects.master_gain_db.is_finite()
            || !(-24.0..=12.0).contains(&settings.effects.master_gain_db)
        {
            return Err(DspError::InvalidGain);
        }
        self.set_preamp_db(settings.effects.master_gain_db)?;
        for (band, gain_db) in settings.equalizer_db.iter().copied().enumerate() {
            self.equalizer.set_band_gain_db(band, gain_db)?;
        }
        self.enabled = settings.effects.enabled;
        Ok(())
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_preamp_db(&mut self, gain_db: f32) -> Result<(), DspError> {
        if !gain_db.is_finite() || !(-24.0..=12.0).contains(&gain_db) {
            return Err(DspError::InvalidGain);
        }
        self.preamp_gain = 10.0_f32.powf(gain_db / 20.0);
        Ok(())
    }

    pub fn equalizer_mut(&mut self) -> &mut GraphicEq10 {
        &mut self.equalizer
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) -> Result<(), DspError> {
        if !self.enabled {
            return Ok(());
        }
        for sample in samples.iter_mut() {
            *sample *= self.preamp_gain;
        }
        self.equalizer.process_interleaved(samples)
    }
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginalDfxError {
    CreateFailed,
    InvalidSignalFormat,
    InvalidBufferLength,
    InvalidEffect,
    InvalidGain,
    ProcessingFailed(i32),
}

#[cfg(windows)]
mod original_dfx {
    use super::OriginalDfxError;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    extern "C" {
        fn rustysound_dfx_create() -> *mut c_void;
        fn rustysound_dfx_destroy(instance: *mut c_void);
        fn rustysound_dfx_set_signal_format(
            instance: *mut c_void,
            bits_per_sample: i32,
            channels: i32,
            sample_rate: i32,
            valid_bits: i32,
        ) -> i32;
        fn rustysound_dfx_process_audio(
            instance: *mut c_void,
            input: *mut f32,
            output: *mut f32,
            sample_frames: i32,
            check_duplicate_buffers: i32,
        ) -> i32;
        fn rustysound_dfx_power_on(instance: *mut c_void, enabled: i32);
        fn rustysound_dfx_eq_on(instance: *mut c_void, enabled: i32);
        fn rustysound_dfx_set_effect_value(instance: *mut c_void, effect: i32, value: f32);
        fn rustysound_dfx_set_master_gain(instance: *mut c_void, gain_db: f32);
        fn rustysound_dfx_set_eq_band(instance: *mut c_void, band: i32, gain_db: f32);
        fn rustysound_dfx_set_eq_band_frequency(
            instance: *mut c_void,
            band: i32,
            frequency_hz: f32,
        );
        fn rustysound_dfx_set_num_bands(instance: *mut c_void, num_bands: i32);
        fn rustysound_dfx_get_num_eq_bands(instance: *mut c_void) -> i32;
        fn rustysound_dfx_get_eq_band_frequency(instance: *mut c_void, band: i32) -> f32;
        fn rustysound_dfx_get_spectrum_values(
            instance: *mut c_void,
            values: *mut f32,
            array_size: i32,
        );
    }

    /// Owner for the upstream FxSound DfxDsp object.
    ///
    /// The object is deliberately not Send or Sync: create, configure,
    /// process and destroy it on the same dedicated audio worker thread.
    pub struct OriginalDfxDsp {
        instance: NonNull<c_void>,
        channels: usize,
        eq_bands_configured: usize,
    }

    impl OriginalDfxDsp {
        pub fn new() -> Result<Self, OriginalDfxError> {
            let instance = NonNull::new(unsafe { rustysound_dfx_create() })
                .ok_or(OriginalDfxError::CreateFailed)?;
            Ok(Self {
                instance,
                channels: 0,
                eq_bands_configured: 0,
            })
        }

        pub fn set_signal_format(
            &mut self,
            bits_per_sample: u16,
            channels: u16,
            sample_rate_hz: u32,
            valid_bits: u16,
        ) -> Result<(), OriginalDfxError> {
            if bits_per_sample == 0
                || channels == 0
                || sample_rate_hz == 0
                || valid_bits == 0
                || valid_bits > bits_per_sample
                || sample_rate_hz > i32::MAX as u32
            {
                return Err(OriginalDfxError::InvalidSignalFormat);
            }
            self.channels = usize::from(channels);
            let result = unsafe {
                rustysound_dfx_set_signal_format(
                    self.instance.as_ptr(),
                    i32::from(bits_per_sample),
                    i32::from(channels),
                    sample_rate_hz as i32,
                    i32::from(valid_bits),
                )
            };
            if result != 0 {
                return Err(OriginalDfxError::ProcessingFailed(result));
            }
            Ok(())
        }

        /// Retry the upstream format negotiation. The original FxSound
        /// passthrough explicitly tolerates an initial non-zero result and
        /// retries on subsequent audio packets.
        pub fn set_signal_format_with_retry(
            &mut self,
            bits_per_sample: u16,
            channels: u16,
            sample_rate_hz: u32,
            valid_bits: u16,
            attempts: usize,
        ) -> Result<(), OriginalDfxError> {
            if attempts == 0 {
                return Err(OriginalDfxError::InvalidSignalFormat);
            }
            let mut last_error = None;
            for _ in 0..attempts {
                match self.set_signal_format(bits_per_sample, channels, sample_rate_hz, valid_bits)
                {
                    Ok(()) => return Ok(()),
                    Err(error @ OriginalDfxError::ProcessingFailed(_)) => {
                        last_error = Some(error);
                    }
                    Err(error) => return Err(error),
                }
            }
            Err(last_error.unwrap_or(OriginalDfxError::InvalidSignalFormat))
        }

        pub fn configure_from_settings(
            &mut self,
            settings: &rustysound_core::AppSettings,
        ) -> Result<(), OriginalDfxError> {
            if self.eq_bands_configured != rustysound_core::EQ_BANDS {
                self.set_num_eq_bands(rustysound_core::EQ_BANDS)?;
            }
            self.set_power_on(settings.effects.enabled);
            self.set_equalizer_on(settings.effects.enabled);
            self.set_master_gain_db(settings.effects.master_gain_db)?;
            for (effect, value) in settings.fx.as_array().into_iter().enumerate() {
                self.set_effect_value(effect, value)?;
            }
            for (band, frequency_hz) in settings.equalizer_hz.iter().copied().enumerate() {
                self.set_eq_band_frequency_hz(band, frequency_hz)?;
            }
            for (band, gain_db) in settings.equalizer_db.iter().copied().enumerate() {
                self.set_eq_band_gain_db(band, gain_db)?;
            }
            Ok(())
        }

        pub fn set_num_eq_bands(&mut self, bands: usize) -> Result<(), OriginalDfxError> {
            if bands == 0 || bands > 31 {
                return Err(OriginalDfxError::InvalidEffect);
            }
            unsafe { rustysound_dfx_set_num_bands(self.instance.as_ptr(), bands as i32) };
            self.eq_bands_configured = bands;
            Ok(())
        }

        pub fn num_eq_bands(&self) -> usize {
            let count = unsafe { rustysound_dfx_get_num_eq_bands(self.instance.as_ptr()) };
            usize::try_from(count).unwrap_or(0)
        }

        pub fn eq_band_frequency_hz(&self, band: usize) -> f32 {
            let Ok(index) = i32::try_from(band) else {
                return 0.0;
            };
            unsafe { rustysound_dfx_get_eq_band_frequency(self.instance.as_ptr(), index) }
        }

        pub fn read_spectrum(&self, out: &mut [f32]) {
            let Ok(count) = i32::try_from(out.len()) else {
                return;
            };
            if count > 0 {
                unsafe {
                    rustysound_dfx_get_spectrum_values(
                        self.instance.as_ptr(),
                        out.as_mut_ptr(),
                        count,
                    )
                };
            }
        }

        pub fn process_in_place(
            &mut self,
            samples: &mut [f32],
            sample_frames: usize,
            check_duplicate_buffers: bool,
        ) -> Result<(), OriginalDfxError> {
            let expected_samples = sample_frames
                .checked_mul(self.channels)
                .ok_or(OriginalDfxError::InvalidBufferLength)?;
            let frame_count =
                i32::try_from(sample_frames).map_err(|_| OriginalDfxError::InvalidBufferLength)?;
            if self.channels == 0 || samples.len() != expected_samples {
                return Err(OriginalDfxError::InvalidBufferLength);
            }
            let pointer = samples.as_mut_ptr();
            let result = unsafe {
                rustysound_dfx_process_audio(
                    self.instance.as_ptr(),
                    pointer,
                    pointer,
                    frame_count,
                    i32::from(check_duplicate_buffers),
                )
            };
            if result != 0 {
                return Err(OriginalDfxError::ProcessingFailed(result));
            }
            Ok(())
        }

        pub fn process_interleaved(
            &mut self,
            input: &[f32],
            output: &mut [f32],
            sample_frames: usize,
            check_duplicate_buffers: bool,
        ) -> Result<(), OriginalDfxError> {
            let expected_samples = sample_frames
                .checked_mul(self.channels)
                .ok_or(OriginalDfxError::InvalidBufferLength)?;
            if self.channels == 0
                || input.len() != expected_samples
                || output.len() != expected_samples
            {
                return Err(OriginalDfxError::InvalidBufferLength);
            }

            output.copy_from_slice(input);
            self.process_in_place(output, sample_frames, check_duplicate_buffers)
        }

        pub fn set_equalizer_on(&mut self, enabled: bool) {
            unsafe { rustysound_dfx_eq_on(self.instance.as_ptr(), i32::from(enabled)) };
        }

        pub fn set_power_on(&mut self, enabled: bool) {
            unsafe { rustysound_dfx_power_on(self.instance.as_ptr(), i32::from(enabled)) };
        }

        pub fn set_effect_value(
            &mut self,
            effect: usize,
            value: f32,
        ) -> Result<(), OriginalDfxError> {
            if effect >= 5 {
                return Err(OriginalDfxError::InvalidEffect);
            }
            if !value.is_finite() || !(0.0..=10.0).contains(&value) {
                return Err(OriginalDfxError::InvalidGain);
            }
            unsafe {
                rustysound_dfx_set_effect_value(self.instance.as_ptr(), effect as i32, value)
            };
            Ok(())
        }

        pub fn set_master_gain_db(&mut self, gain_db: f32) -> Result<(), OriginalDfxError> {
            if !gain_db.is_finite() || !(-24.0..=12.0).contains(&gain_db) {
                return Err(OriginalDfxError::InvalidGain);
            }
            unsafe { rustysound_dfx_set_master_gain(self.instance.as_ptr(), gain_db) };
            Ok(())
        }

        pub fn set_eq_band_frequency_hz(
            &mut self,
            band: usize,
            frequency_hz: f32,
        ) -> Result<(), OriginalDfxError> {
            if band >= rustysound_core::EQ_BANDS || !(20.0..=20_000.0).contains(&frequency_hz) {
                return Err(OriginalDfxError::InvalidEffect);
            }
            unsafe {
                rustysound_dfx_set_eq_band_frequency(
                    self.instance.as_ptr(),
                    band as i32,
                    frequency_hz,
                )
            };
            Ok(())
        }

        pub fn set_eq_band_gain_db(
            &mut self,
            band: usize,
            gain_db: f32,
        ) -> Result<(), OriginalDfxError> {
            if band >= 10 {
                return Err(OriginalDfxError::InvalidEffect);
            }
            if !gain_db.is_finite() || !(-12.0..=12.0).contains(&gain_db) {
                return Err(OriginalDfxError::InvalidGain);
            }
            unsafe { rustysound_dfx_set_eq_band(self.instance.as_ptr(), band as i32, gain_db) };
            Ok(())
        }
    }

    impl Drop for OriginalDfxDsp {
        fn drop(&mut self) {
            unsafe { rustysound_dfx_destroy(self.instance.as_ptr()) };
        }
    }
}

#[cfg(windows)]
pub use original_dfx::OriginalDfxDsp;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_equalizer_is_transparent() {
        let mut eq = GraphicEq10::new(48_000, 2).unwrap();
        let mut samples = [0.25, -0.5, 0.75, -1.0];
        let original = samples;
        eq.process_interleaved(&mut samples).unwrap();
        for (actual, expected) in samples.iter().zip(original) {
            assert!((actual - expected).abs() < 1.0e-6);
        }
    }

    #[test]
    fn equalizer_changes_signal_when_band_is_boosted() {
        let mut eq = GraphicEq10::new(48_000, 2).unwrap();
        eq.set_band_gain_db(5, 6.0).unwrap();
        let mut samples = [0.5; 512];
        eq.process_interleaved(&mut samples).unwrap();
        assert!(samples.iter().any(|sample| (*sample - 0.5).abs() > 1.0e-4));
    }

    #[test]
    fn rejects_invalid_channel_count_and_buffer_alignment() {
        assert_eq!(
            GraphicEq10::new(48_000, 0).err(),
            Some(DspError::InvalidChannelCount)
        );
        let mut eq = GraphicEq10::new(48_000, 2).unwrap();
        assert_eq!(
            eq.process_interleaved(&mut [0.1, 0.2, 0.3]),
            Err(DspError::InvalidBufferLength)
        );
    }

    #[test]
    fn bands_above_nyquist_are_safely_bypassed() {
        let mut eq = GraphicEq10::new(8_000, 2).unwrap();
        eq.set_band_gain_db(9, 12.0).unwrap();
        let mut samples = [0.25, -0.5, 0.75, -1.0];
        let original = samples;
        eq.process_interleaved(&mut samples).unwrap();
        assert_eq!(samples, original);
    }

    #[test]
    fn application_settings_configure_the_dsp_chain() {
        let mut settings = rustysound_core::AppSettings::default();
        assert!(settings.apply_preset("Voice"));
        let mut dsp = DspProcessor::new(48_000, 2).unwrap();
        dsp.configure(&settings).unwrap();
        assert!(dsp.is_enabled());
        assert_eq!(dsp.equalizer_mut().band_gains_db(), &settings.equalizer_db);
    }

    #[test]
    fn disabled_effects_leave_samples_untouched() {
        let mut settings = rustysound_core::AppSettings::default();
        settings.effects.enabled = false;
        settings.effects.master_gain_db = 6.0;
        settings.equalizer_db[0] = 8.0;
        let mut dsp = DspProcessor::new(48_000, 2).unwrap();
        dsp.configure(&settings).unwrap();
        let mut samples = [0.25, -0.5, 0.75, -1.0];
        let original = samples;
        dsp.process_interleaved(&mut samples).unwrap();
        assert_eq!(samples, original);
    }

    #[test]
    fn preamp_and_eq_processor_is_configurable() {
        let mut dsp = DspProcessor::new(48_000, 2).unwrap();
        dsp.set_preamp_db(-3.0).unwrap();
        dsp.equalizer_mut().set_band_gain_db(2, 3.0).unwrap();
        let mut samples = [0.25, -0.25, 0.5, -0.5];
        dsp.process_interleaved(&mut samples).unwrap();
        assert!(samples.iter().all(|sample| sample.is_finite()));
    }
}
