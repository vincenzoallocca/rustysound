//! Audio-device and FxSound virtual-driver integration boundary.
//!
//! The existing driver and passthrough protocol are preserved during the
//! migration. This crate currently provides platform-independent planning,
//! buffer ownership and worker-stop primitives; it does not open devices or
//! process live audio.

use std::sync::atomic::{AtomicBool, Ordering};

pub const BACKEND_STATUS: &str =
    "WASAPI endpoint enumeration and mix-format inspection implemented; live stream and driver bridge pending";

/// Fixed-size audio format description suitable for passing across the
/// application/audio boundary without heap allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub frames_per_buffer: u32,
}

impl AudioFormat {
    pub const fn is_valid(self) -> bool {
        self.sample_rate_hz > 0 && self.channels > 0 && self.frames_per_buffer > 0
    }
}

/// A checked description of the storage required for one interleaved f32
/// processing buffer. Compute this on the control thread, before audio starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferPlan {
    pub frames: usize,
    pub channels: usize,
    pub sample_count: usize,
    pub byte_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferPlanError {
    InvalidFormat,
    InvalidUpsampleRatio,
    SizeOverflow,
}

impl BufferPlan {
    /// Build a storage plan for capture frames after applying the legacy
    /// passthrough supported integer upsample ratio (1..=16).
    pub fn for_format(format: AudioFormat, upsample_ratio: u8) -> Result<Self, BufferPlanError> {
        if !format.is_valid() {
            return Err(BufferPlanError::InvalidFormat);
        }
        if !(1..=16).contains(&upsample_ratio) {
            return Err(BufferPlanError::InvalidUpsampleRatio);
        }

        let frames = usize::try_from(format.frames_per_buffer)
            .map_err(|_| BufferPlanError::SizeOverflow)?
            .checked_mul(usize::from(upsample_ratio))
            .ok_or(BufferPlanError::SizeOverflow)?;
        let channels = usize::from(format.channels);
        let sample_count = frames
            .checked_mul(channels)
            .ok_or(BufferPlanError::SizeOverflow)?;
        let byte_count = sample_count
            .checked_mul(std::mem::size_of::<f32>())
            .ok_or(BufferPlanError::SizeOverflow)?;

        Ok(Self {
            frames,
            channels,
            sample_count,
            byte_count,
        })
    }
}

/// The three reusable application-side buffers owned by one device session.
/// Allocate on the control thread before starting the worker. The processing
/// path should use slices and must not resize them. This type does not own
/// WASAPI buffers or COM interfaces.
#[derive(Debug)]
pub struct AudioBufferSet {
    capture: Vec<f32>,
    playback: Vec<f32>,
    file_playback: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioBufferAllocationError {
    InvalidPlan,
    AllocationFailed,
}

impl AudioBufferSet {
    /// Allocate all three buffers before audio starts. Allocation failure is
    /// recoverable; no buffer growth is required during packet processing.
    pub fn try_new(plan: BufferPlan) -> Result<Self, AudioBufferAllocationError> {
        let expected_samples = plan
            .frames
            .checked_mul(plan.channels)
            .ok_or(AudioBufferAllocationError::InvalidPlan)?;
        let expected_bytes = expected_samples
            .checked_mul(std::mem::size_of::<f32>())
            .ok_or(AudioBufferAllocationError::InvalidPlan)?;
        if plan.frames == 0
            || plan.channels == 0
            || plan.sample_count != expected_samples
            || plan.byte_count != expected_bytes
        {
            return Err(AudioBufferAllocationError::InvalidPlan);
        }

        let capture = Self::zeroed_buffer(plan.sample_count)?;
        let playback = Self::zeroed_buffer(plan.sample_count)?;
        let file_playback = Self::zeroed_buffer(plan.sample_count)?;
        Ok(Self {
            capture,
            playback,
            file_playback,
        })
    }

    fn zeroed_buffer(sample_count: usize) -> Result<Vec<f32>, AudioBufferAllocationError> {
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(sample_count)
            .map_err(|_| AudioBufferAllocationError::AllocationFailed)?;
        buffer.resize(sample_count, 0.0);
        Ok(buffer)
    }

    pub fn capture(&self) -> &[f32] {
        &self.capture
    }

    pub fn capture_mut(&mut self) -> &mut [f32] {
        &mut self.capture
    }

    pub fn playback(&self) -> &[f32] {
        &self.playback
    }

    pub fn playback_mut(&mut self) -> &mut [f32] {
        &mut self.playback
    }

    pub fn file_playback(&self) -> &[f32] {
        &self.file_playback
    }

    pub fn file_playback_mut(&mut self) -> &mut [f32] {
        &mut self.file_playback
    }

    pub fn sample_capacity(&self) -> usize {
        self.capture.len()
    }
}
/// Direction of a Windows audio endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDeviceDirection {
    Render,
    Capture,
}

/// Stable endpoint information returned by WASAPI enumeration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub direction: AudioDeviceDirection,
    pub is_default: bool,
    pub is_fxsound_virtual_driver: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub block_align_bytes: u32,
    pub sample_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioDeviceError {
    UnsupportedPlatform,
    Wasapi(String),
}

/// Resolved FxSound routing topology.
///
/// FxSound captures the virtual *render* endpoint in loopback mode, runs the
/// DSP, then renders to a physical output endpoint. These are deliberately
/// distinct IDs to prevent accidental loopback-to-self feedback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxSoundRoutePlan {
    pub loopback_capture_endpoint_id: String,
    pub physical_render_endpoint_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxSoundRouteError {
    NoVirtualRenderEndpoint,
    MultipleVirtualRenderEndpoints,
    NoPhysicalRenderEndpoint,
    AmbiguousPhysicalRenderEndpoint,
    SelectedOutputNotFound,
    SelectedOutputIsNotRender,
    SelectedOutputIsVirtual,
}

impl FxSoundRoutePlan {
    /// Resolve the virtual FxSound render endpoint and a physical render
    /// endpoint. If more than one physical endpoint exists, the caller must
    /// supply an explicit endpoint ID; never guess based on enumeration order.
    pub fn resolve(
        devices: &[AudioDevice],
        selected_output_id: Option<&str>,
    ) -> Result<Self, FxSoundRouteError> {
        let mut virtual_endpoints = devices.iter().filter(|device| {
            device.direction == AudioDeviceDirection::Render
                && device.is_fxsound_virtual_driver
        });
        let virtual_endpoint = virtual_endpoints
            .next()
            .ok_or(FxSoundRouteError::NoVirtualRenderEndpoint)?;
        if virtual_endpoints.next().is_some() {
            return Err(FxSoundRouteError::MultipleVirtualRenderEndpoints);
        }

        let physical_endpoint = if let Some(selected_id) = selected_output_id {
            let selected = devices
                .iter()
                .find(|device| device.id == selected_id)
                .ok_or(FxSoundRouteError::SelectedOutputNotFound)?;
            if selected.direction != AudioDeviceDirection::Render {
                return Err(FxSoundRouteError::SelectedOutputIsNotRender);
            }
            if selected.is_fxsound_virtual_driver {
                return Err(FxSoundRouteError::SelectedOutputIsVirtual);
            }
            selected
        } else {
            let mut physical_endpoints = devices.iter().filter(|device| {
                device.direction == AudioDeviceDirection::Render
                    && !device.is_fxsound_virtual_driver
            });
            let first = physical_endpoints
                .next()
                .ok_or(FxSoundRouteError::NoPhysicalRenderEndpoint)?;
            if physical_endpoints.next().is_some() {
                return Err(FxSoundRouteError::AmbiguousPhysicalRenderEndpoint);
            }
            first
        };

        if virtual_endpoint.id == physical_endpoint.id {
            return Err(FxSoundRouteError::SelectedOutputIsVirtual);
        }

        Ok(Self {
            loopback_capture_endpoint_id: virtual_endpoint.id.clone(),
            physical_render_endpoint_id: physical_endpoint.id.clone(),
        })
    }
}

#[cfg(windows)]
struct WasapiComApartmentGuard;

#[cfg(windows)]
impl Drop for WasapiComApartmentGuard {
    fn drop(&mut self) {
        // SAFETY: this guard is created only after successful COM initialization,
        // and it is dropped after all WASAPI interfaces owned by the caller.
        unsafe { wasapi::deinitialize() };
    }
}

/// Identify the friendly-name strings published by the FxSound virtual driver.
pub fn is_fxsound_virtual_endpoint(friendly_name: &str) -> bool {
    let normalized = friendly_name.to_ascii_lowercase();
    normalized.contains("fxsound audio enhancer") || normalized.contains("fxsound speakers")
}

/// Enumerate active Windows render and capture endpoints.
///
/// COM is initialized on the calling thread. Keep this on a control/UI
/// thread, never on the real-time processing path.
#[cfg(windows)]
pub fn enumerate_audio_devices() -> Result<Vec<AudioDevice>, AudioDeviceError> {
    use wasapi::{initialize_mta, DeviceEnumerator, Direction};

    initialize_mta()
        .ok()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let _com_apartment = WasapiComApartmentGuard;
    let enumerator =
        DeviceEnumerator::new().map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let mut devices = Vec::new();

    for (direction, app_direction) in [
        (Direction::Render, AudioDeviceDirection::Render),
        (Direction::Capture, AudioDeviceDirection::Capture),
    ] {
        let default_id = enumerator
            .get_default_device(direction)
            .ok()
            .and_then(|device| device.get_id().ok());

        let collection = enumerator
            .get_device_collection(direction)
            .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
        let count = collection
            .get_nbr_devices()
            .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;

        for index in 0..count {
            let device = collection
                .get_device_at_index(index)
                .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
            let id = device
                .get_id()
                .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
            let name = device
                .get_friendlyname()
                .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
            let audio_client = device
                .get_iaudioclient()
                .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
            let mix_format = audio_client
                .get_mixformat()
                .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
            let sample_type = mix_format
                .get_subformat()
                .map(|sample_type| format!("{sample_type:?}"))
                .unwrap_or_else(|_| "Unknown".to_owned());

            devices.push(AudioDevice {
                is_default: default_id.as_deref() == Some(id.as_str()),
                is_fxsound_virtual_driver: is_fxsound_virtual_endpoint(&name),
                id,
                name,
                direction: app_direction,
                sample_rate_hz: mix_format.get_samplespersec(),
                channels: mix_format.get_nchannels(),
                bits_per_sample: mix_format.get_bitspersample(),
                block_align_bytes: mix_format.get_blockalign(),
                sample_type,
            });
        }
    }

    Ok(devices)
}

/// Non-Windows builds intentionally expose the same API but cannot enumerate
/// Windows audio endpoints.
#[cfg(not(windows))]
pub fn enumerate_audio_devices() -> Result<Vec<AudioDevice>, AudioDeviceError> {
    Err(AudioDeviceError::UnsupportedPlatform)
}

/// Play a short low-level test tone through the default WASAPI render endpoint.
///
/// This diagnostic is opt-in and is not the FxSound virtual-driver path. It
/// uses shared-mode float output and preallocates its render buffer before
/// starting the stream. Run it only when audible test audio is acceptable.
#[cfg(windows)]
pub fn play_wasapi_test_tone(duration_seconds: u32) -> Result<(), AudioDeviceError> {
    use std::time::{Duration, Instant};
    use wasapi::{initialize_mta, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

    if !(1..=10).contains(&duration_seconds) {
        return Err(AudioDeviceError::Wasapi(
            "test tone duration must be between 1 and 10 seconds".to_owned(),
        ));
    }

    initialize_mta()
        .ok()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let _com_apartment = WasapiComApartmentGuard;
    let enumerator =
        DeviceEnumerator::new().map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let device = enumerator
        .get_default_device(Direction::Render)
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let mix_format = audio_client
        .get_mixformat()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let sample_rate = mix_format.get_samplespersec();
    let channels = usize::from(mix_format.get_nchannels());
    if sample_rate == 0 || channels == 0 || channels > 8 {
        return Err(AudioDeviceError::Wasapi(
            "default render endpoint has an unsupported channel layout".to_owned(),
        ));
    }

    let desired_format = WaveFormat::new(
        32,
        32,
        SampleType::Float,
        sample_rate as usize,
        channels,
        None,
    );
    let (default_period, _) = audio_client
        .get_device_period()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    audio_client
        .initialize_client(
            &desired_format,
            Direction::Render,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: default_period,
            },
            None,
        )
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;

    let event = audio_client
        .set_get_eventhandle()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    let buffer_frames = audio_client
        .get_buffer_size()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?
        as usize;
    let render_client = audio_client
        .get_audiorenderclient()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;

    let bytes_per_frame = channels * std::mem::size_of::<f32>();
    let mut buffer = vec![0_u8; buffer_frames * bytes_per_frame];
    let mut phase = 0.0_f32;
    fill_test_tone(&mut buffer, channels, sample_rate, &mut phase);

    render_client
        .write_to_device(&buffer, None)
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;
    audio_client
        .start_stream()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?;

    let deadline = Instant::now() + Duration::from_secs(u64::from(duration_seconds));
    let result = loop {
        if Instant::now() >= deadline {
            break Ok(());
        }
        if let Err(error) = event.wait_for_event(1_000) {
            break Err(AudioDeviceError::Wasapi(error.to_string()));
        }
        let available_frames = audio_client
            .get_available_space_in_frames()
            .map_err(|error| AudioDeviceError::Wasapi(error.to_string()))?
            as usize;
        let byte_count = available_frames * bytes_per_frame;
        if byte_count > buffer.len() {
            break Err(AudioDeviceError::Wasapi(
                "WASAPI returned more render frames than the preallocated buffer".to_owned(),
            ));
        }
        fill_test_tone(&mut buffer[..byte_count], channels, sample_rate, &mut phase);
        if let Err(error) = render_client.write_to_device(&buffer[..byte_count], None) {
            break Err(AudioDeviceError::Wasapi(error.to_string()));
        }
    };

    let stop_result = audio_client
        .stop_stream()
        .map_err(|error| AudioDeviceError::Wasapi(error.to_string()));
    result?;
    stop_result
}

#[cfg(windows)]
fn fill_test_tone(buffer: &mut [u8], channels: usize, sample_rate: u32, phase: &mut f32) {
    let bytes_per_frame = channels * std::mem::size_of::<f32>();
    let phase_step = 2.0 * std::f32::consts::PI * 440.0 / sample_rate as f32;
    for frame in buffer.chunks_exact_mut(bytes_per_frame) {
        let sample = phase.sin() * 0.02;
        *phase += phase_step;
        if *phase >= 2.0 * std::f32::consts::PI {
            *phase -= 2.0 * std::f32::consts::PI;
        }
        let bytes = sample.to_le_bytes();
        for channel in frame.chunks_exact_mut(std::mem::size_of::<f32>()) {
            channel.copy_from_slice(&bytes);
        }
    }
}

/// Non-Windows builds cannot open a WASAPI render stream.
#[cfg(not(windows))]
pub fn play_wasapi_test_tone(_duration_seconds: u32) -> Result<(), AudioDeviceError> {
    Err(AudioDeviceError::UnsupportedPlatform)
}

/// Cross-thread stop request for a single audio worker.
/// The control/device-notification side calls request_stop; the worker polls
/// is_stop_requested. Release/Acquire publishes the request across threads.
/// Reset is valid only after the previous worker has definitively joined.
#[derive(Debug, Default)]
pub struct WorkerStopSignal {
    requested: AtomicBool,
}

impl WorkerStopSignal {
    pub const fn new() -> Self {
        Self {
            requested: AtomicBool::new(false),
        }
    }

    pub fn request_stop(&self) {
        self.requested.store(true, Ordering::Release);
    }

    pub fn is_stop_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }

    pub fn reset_after_worker_join(&self) {
        self.requested.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo_format() -> AudioFormat {
        AudioFormat {
            sample_rate_hz: 48_000,
            channels: 2,
            frames_per_buffer: 480,
        }
    }

    fn endpoint(
        id: &str,
        direction: AudioDeviceDirection,
        is_virtual: bool,
    ) -> AudioDevice {
        AudioDevice {
            id: id.to_owned(),
            name: id.to_owned(),
            direction,
            is_default: false,
            is_fxsound_virtual_driver: is_virtual,
            sample_rate_hz: 48_000,
            channels: 2,
            bits_per_sample: 32,
            block_align_bytes: 8,
            sample_type: "Float".to_owned(),
        }
    }

    #[test]
    fn route_plan_uses_virtual_loopback_and_distinct_physical_output() {
        let devices = [
            endpoint("fxsound", AudioDeviceDirection::Render, true),
            endpoint("speakers", AudioDeviceDirection::Render, false),
            endpoint("microphone", AudioDeviceDirection::Capture, false),
        ];
        let route = FxSoundRoutePlan::resolve(&devices, None).unwrap();
        assert_eq!(route.loopback_capture_endpoint_id, "fxsound");
        assert_eq!(route.physical_render_endpoint_id, "speakers");
    }

    #[test]
    fn route_plan_requires_explicit_choice_when_multiple_outputs_exist() {
        let devices = [
            endpoint("fxsound", AudioDeviceDirection::Render, true),
            endpoint("speakers", AudioDeviceDirection::Render, false),
            endpoint("headphones", AudioDeviceDirection::Render, false),
        ];
        assert_eq!(
            FxSoundRoutePlan::resolve(&devices, None),
            Err(FxSoundRouteError::AmbiguousPhysicalRenderEndpoint)
        );
        let route = FxSoundRoutePlan::resolve(&devices, Some("headphones")).unwrap();
        assert_eq!(route.physical_render_endpoint_id, "headphones");
    }

    #[test]
    fn route_plan_rejects_virtual_output_to_prevent_feedback() {
        let devices = [
            endpoint("fxsound", AudioDeviceDirection::Render, true),
            endpoint("speakers", AudioDeviceDirection::Render, false),
        ];
        assert_eq!(
            FxSoundRoutePlan::resolve(&devices, Some("fxsound")),
            Err(FxSoundRouteError::SelectedOutputIsVirtual)
        );
    }

    #[test]
    fn rejects_zero_sized_formats() {
        let mut format = stereo_format();
        format.frames_per_buffer = 0;
        assert_eq!(
            BufferPlan::for_format(format, 1),
            Err(BufferPlanError::InvalidFormat)
        );
    }

    #[test]
    fn computes_interleaved_f32_storage_with_upsampling() {
        let plan = BufferPlan::for_format(stereo_format(), 2).unwrap();
        assert_eq!(plan.frames, 960);
        assert_eq!(plan.channels, 2);
        assert_eq!(plan.sample_count, 1_920);
        assert_eq!(plan.byte_count, 7_680);
    }

    #[test]
    fn rejects_upsample_ratios_outside_legacy_range() {
        assert_eq!(
            BufferPlan::for_format(stereo_format(), 17),
            Err(BufferPlanError::InvalidUpsampleRatio)
        );
    }

    #[test]
    fn allocates_three_reusable_buffers_before_processing() {
        let plan = BufferPlan::for_format(stereo_format(), 1).unwrap();
        let mut buffers = AudioBufferSet::try_new(plan).unwrap();
        assert_eq!(buffers.sample_capacity(), 960);
        assert_eq!(buffers.playback().len(), 960);
        assert_eq!(buffers.file_playback().len(), 960);
        assert!(buffers.capture().iter().all(|sample| *sample == 0.0));
        buffers.capture_mut()[0] = 0.25;
        buffers.playback_mut()[1] = -0.5;
        buffers.file_playback_mut()[2] = 1.0;
        assert_eq!(buffers.capture()[0], 0.25);
        assert_eq!(buffers.playback()[1], -0.5);
        assert_eq!(buffers.file_playback()[2], 1.0);
    }

    #[test]
    fn rejects_inconsistent_public_buffer_plan() {
        let mut plan = BufferPlan::for_format(stereo_format(), 1).unwrap();
        plan.sample_count += 1;
        assert_eq!(
            AudioBufferSet::try_new(plan).err(),
            Some(AudioBufferAllocationError::InvalidPlan)
        );
    }

    #[test]
    fn worker_stop_signal_is_visible_across_threads() {
        let signal = std::sync::Arc::new(WorkerStopSignal::new());
        let worker_signal = std::sync::Arc::clone(&signal);
        let worker = std::thread::spawn(move || {
            while !worker_signal.is_stop_requested() {
                std::thread::yield_now();
            }
        });

        signal.request_stop();
        worker.join().unwrap();
        assert!(signal.is_stop_requested());
        signal.reset_after_worker_join();
        assert!(!signal.is_stop_requested());
    }
}
