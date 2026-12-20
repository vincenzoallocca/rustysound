//! Live WASAPI loopback capture -> DSP -> render passthrough engine.
//!
//! Captures system audio from the installed FxSound virtual render endpoint via
//! shared-mode WASAPI loopback, invokes the caller-provided processor on the
//! dedicated worker thread, converts channels/sample rate if needed using
//! preallocated buffers, and renders to the selected physical output endpoint.

use crate::WorkerStopSignal;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineState {
    Stopped,
    Starting,
    Running,
    WaitingForVirtualDriver,
    Reconnecting(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub state: EngineState,
    pub capture_device_name: String,
    pub capture_is_default: bool,
    pub output_device_id: String,
    pub output_device_name: String,
    pub capture_sample_rate_hz: u32,
    pub capture_channels: u16,
    pub output_sample_rate_hz: u32,
    pub output_channels: u16,
    pub peak_level: f32,
    pub underruns: u64,
    pub dropped_frames: u64,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            state: EngineState::Stopped,
            capture_device_name: String::new(),
            capture_is_default: false,
            output_device_id: String::new(),
            output_device_name: String::new(),
            capture_sample_rate_hz: 0,
            capture_channels: 0,
            output_sample_rate_hz: 0,
            output_channels: 0,
            peak_level: 0.0,
            underruns: 0,
            dropped_frames: 0,
        }
    }
}

/// Real-time audio processor owned exclusively by the audio worker thread.
/// Intentionally not required to be `Send` or `Sync`.
pub trait AudioBlockProcessor {
    fn set_format(&mut self, sample_rate_hz: u32, channels: u16) -> Result<(), String>;
    fn process_in_place(&mut self, samples: &mut [f32], frames: usize) -> Result<(), String>;
}

struct SharedEngineControl {
    stop: WorkerStopSignal,
    restart_generation: AtomicU64,
    requested_output_id: Mutex<Option<String>>,
    snapshot: Mutex<EngineSnapshot>,
}

impl SharedEngineControl {
    fn update_snapshot(&self, f: impl FnOnce(&mut EngineSnapshot)) {
        if let Ok(mut guard) = self.snapshot.try_lock() {
            f(&mut guard);
        }
    }

    fn set_state(&self, state: EngineState) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.state = state;
        }
    }
}

pub struct AudioEngine {
    shared: Arc<SharedEngineControl>,
    worker: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start<P, F>(initial_output_id: Option<String>, processor_factory: F) -> Self
    where
        P: AudioBlockProcessor,
        F: FnOnce() -> Result<P, String> + Send + 'static,
    {
        let shared = Arc::new(SharedEngineControl {
            stop: WorkerStopSignal::new(),
            restart_generation: AtomicU64::new(0),
            requested_output_id: Mutex::new(initial_output_id),
            snapshot: Mutex::new(EngineSnapshot {
                state: EngineState::Starting,
                ..EngineSnapshot::default()
            }),
        });
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("rustysound-audio".to_owned())
            .spawn(move || {
                #[cfg(windows)]
                run_windows_engine(worker_shared, processor_factory);

                #[cfg(not(windows))]
                {
                    let _ = processor_factory;
                    worker_shared.set_state(EngineState::Error(
                        "Live WASAPI audio engine is supported only on Windows".to_owned(),
                    ));
                }
            })
            .ok();

        Self { shared, worker }
    }

    pub fn set_output_device(&self, output_device_id: Option<String>) {
        if let Ok(mut guard) = self.shared.requested_output_id.lock() {
            *guard = output_device_id;
        }
        self.shared
            .restart_generation
            .fetch_add(1, Ordering::Release);
    }

    pub fn request_restart(&self) {
        self.shared
            .restart_generation
            .fetch_add(1, Ordering::Release);
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.shared
            .snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.shared.stop.request_stop();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.shared.set_state(EngineState::Stopped);
        self.shared.update_snapshot(|s| s.peak_level = 0.0);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Convert interleaved f32 frames from `in_ch` channels to `out_ch` channels
/// using preallocated slices. Returns the number of frames written.
pub fn convert_channels_f32(
    input: &[f32],
    in_ch: usize,
    output: &mut [f32],
    out_ch: usize,
    frames: usize,
) -> usize {
    if in_ch == 0 || out_ch == 0 || frames == 0 {
        return 0;
    }
    let max_in_frames = input.len() / in_ch;
    let max_out_frames = output.len() / out_ch;
    let count = frames.min(max_in_frames).min(max_out_frames);

    if in_ch == out_ch {
        let samples = count * in_ch;
        output[..samples].copy_from_slice(&input[..samples]);
        return count;
    }

    for frame in 0..count {
        let src = &input[frame * in_ch..(frame + 1) * in_ch];
        let dst = &mut output[frame * out_ch..(frame + 1) * out_ch];
        match (in_ch, out_ch) {
            (1, _) => {
                dst.fill(src[0]);
            }
            (2, 1) => {
                dst[0] = (src[0] + src[1]) * 0.5;
            }
            (2, 4) => {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = src[1];
            }
            (2, 6) => {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = (src[0] + src[1]) * 0.5;
                dst[3] = 0.0;
                dst[4] = src[0];
                dst[5] = src[1];
            }
            (2, 8) => {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = (src[0] + src[1]) * 0.5;
                dst[3] = 0.0;
                dst[4] = src[0];
                dst[5] = src[1];
                dst[6] = src[0];
                dst[7] = src[1];
            }
            (6, 2) | (8, 2) => {
                dst[0] = src[0];
                dst[1] = src[1];
            }
            (6, 4) => {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[4];
                dst[3] = src[5];
            }
            (6, 8) => {
                dst[..6].copy_from_slice(&src[..6]);
                dst[6] = src[4];
                dst[7] = src[5];
            }
            _ => {
                if out_ch == 1 {
                    let sum: f32 = src.iter().copied().sum();
                    dst[0] = sum / in_ch as f32;
                } else {
                    for (ch, slot) in dst.iter_mut().enumerate() {
                        *slot = if ch < in_ch { src[ch] } else { 0.0 };
                    }
                }
            }
        }
    }
    count
}

/// Allocation-free linear resampler with fractional phase continuity across packets.
#[derive(Debug, Clone)]
pub struct LinearResampler {
    in_rate: f64,
    out_rate: f64,
    channels: usize,
    phase: f64,
    prev_frame: [f32; 8],
    has_prev: bool,
}

impl LinearResampler {
    pub fn new(in_rate: u32, out_rate: u32, channels: usize) -> Self {
        Self {
            in_rate: f64::from(in_rate.max(1)),
            out_rate: f64::from(out_rate.max(1)),
            channels: channels.clamp(1, 8),
            phase: 0.0,
            prev_frame: [0.0; 8],
            has_prev: false,
        }
    }

    pub fn is_bypass(&self) -> bool {
        (self.in_rate - self.out_rate).abs() < f64::EPSILON
    }

    /// Resample interleaved `input` (`in_frames` frames) into `output`.
    /// Returns the number of output frames written.
    pub fn process(&mut self, input: &[f32], in_frames: usize, output: &mut [f32]) -> usize {
        if in_frames == 0 || self.channels == 0 {
            return 0;
        }
        let max_out_frames = output.len() / self.channels;
        if self.is_bypass() {
            let count = in_frames.min(max_out_frames);
            let samples = count * self.channels;
            output[..samples].copy_from_slice(&input[..samples]);
            return count;
        }

        if !self.has_prev {
            self.prev_frame[..self.channels].copy_from_slice(&input[..self.channels]);
            self.has_prev = true;
        }

        let step = self.in_rate / self.out_rate;
        let mut out_idx = 0;

        while out_idx < max_out_frames {
            let pos = self.phase;
            let idx0 = pos.floor() as isize;
            if idx0 >= in_frames as isize - 1 {
                break;
            }
            let frac = (pos - idx0 as f64) as f32;
            let dst = &mut output[out_idx * self.channels..(out_idx + 1) * self.channels];

            for (ch, slot) in dst.iter_mut().enumerate() {
                let s0 = if idx0 < 0 {
                    self.prev_frame[ch]
                } else {
                    input[idx0 as usize * self.channels + ch]
                };
                let s1 = input[(idx0 + 1) as usize * self.channels + ch];
                *slot = s0 + (s1 - s0) * frac;
            }
            self.phase += step;
            out_idx += 1;
        }

        // Keep the last input frame for continuity on the next packet.
        let last_start = (in_frames - 1) * self.channels;
        self.prev_frame[..self.channels]
            .copy_from_slice(&input[last_start..last_start + self.channels]);
        self.phase -= in_frames as f64;
        if self.phase < -1.0 {
            self.phase = -1.0;
        }

        out_idx
    }
}

#[cfg(windows)]
fn run_windows_engine<P, F>(shared: Arc<SharedEngineControl>, processor_factory: F)
where
    P: AudioBlockProcessor,
    F: FnOnce() -> Result<P, String>,
{
    use std::time::Duration;

    // Raise worker priority for glitch-free audio forwarding.
    unsafe {
        let thread = windows_sys::Win32::System::Threading::GetCurrentThread();
        windows_sys::Win32::System::Threading::SetThreadPriority(
            thread,
            windows_sys::Win32::System::Threading::THREAD_PRIORITY_HIGHEST,
        );
    }

    if let Err(error) = wasapi::initialize_mta().ok() {
        shared.set_state(EngineState::Error(format!(
            "COM initialization failed: {error}"
        )));
        return;
    }
    let _com_guard = crate::WasapiComApartmentGuard;

    let mut processor = match processor_factory() {
        Ok(processor) => processor,
        Err(error) => {
            shared.set_state(EngineState::Error(format!(
                "DSP initialization failed: {error}"
            )));
            return;
        }
    };

    while !shared.stop.is_stop_requested() {
        let generation = shared.restart_generation.load(Ordering::Acquire);
        let requested_output = shared
            .requested_output_id
            .lock()
            .ok()
            .and_then(|guard| guard.clone());

        match run_windows_session(
            &shared,
            &mut processor,
            requested_output.as_deref(),
            generation,
        ) {
            SessionExit::Stopped => break,
            SessionExit::RestartRequested => continue,
            SessionExit::VirtualDriverMissing => {
                shared.set_state(EngineState::WaitingForVirtualDriver);
                sleep_interruptible(&shared, generation, Duration::from_millis(500));
            }
            SessionExit::OutputMissing => {
                shared.set_state(EngineState::Error(
                    "No physical output audio device found".to_owned(),
                ));
                sleep_interruptible(&shared, generation, Duration::from_millis(500));
            }
            SessionExit::Reconnect(reason) => {
                shared.set_state(EngineState::Reconnecting(reason));
                shared.update_snapshot(|s| s.peak_level = 0.0);
                sleep_interruptible(&shared, generation, Duration::from_millis(350));
            }
        }
    }

    shared.set_state(EngineState::Stopped);
}

#[cfg(windows)]
enum SessionExit {
    Stopped,
    RestartRequested,
    VirtualDriverMissing,
    OutputMissing,
    Reconnect(String),
}

#[cfg(windows)]
fn sleep_interruptible(shared: &SharedEngineControl, generation: u64, total: std::time::Duration) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if shared.stop.is_stop_requested()
            || shared.restart_generation.load(Ordering::Acquire) != generation
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(windows)]
fn decode_samples_to_f32(
    raw: &[u8],
    frames: usize,
    channels: usize,
    bits_per_sample: u16,
    is_float: bool,
    out: &mut [f32],
) -> usize {
    let sample_count = (frames * channels).min(out.len());
    if is_float && bits_per_sample == 32 {
        let byte_count = sample_count * 4;
        if raw.len() < byte_count {
            return 0;
        }
        for (dst, chunk) in out[..sample_count]
            .iter_mut()
            .zip(raw[..byte_count].chunks_exact(4))
        {
            *dst = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        sample_count / channels
    } else if !is_float && bits_per_sample == 16 {
        let byte_count = sample_count * 2;
        if raw.len() < byte_count {
            return 0;
        }
        const SCALE: f32 = 1.0 / 32768.0;
        for (dst, chunk) in out[..sample_count]
            .iter_mut()
            .zip(raw[..byte_count].chunks_exact(2))
        {
            *dst = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 * SCALE;
        }
        sample_count / channels
    } else if !is_float && bits_per_sample == 32 {
        let byte_count = sample_count * 4;
        if raw.len() < byte_count {
            return 0;
        }
        const SCALE: f32 = 1.0 / 2_147_483_648.0;
        for (dst, chunk) in out[..sample_count]
            .iter_mut()
            .zip(raw[..byte_count].chunks_exact(4))
        {
            *dst = i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as f32 * SCALE;
        }
        sample_count / channels
    } else {
        0
    }
}

#[cfg(windows)]
fn encode_f32_to_bytes(samples: &[f32], out: &mut [u8]) -> usize {
    let count = samples.len().min(out.len() / 4);
    for (sample, chunk) in samples[..count]
        .iter()
        .zip(out[..count * 4].chunks_exact_mut(4))
    {
        chunk.copy_from_slice(&sample.clamp(-1.0, 1.0).to_le_bytes());
    }
    count * 4
}

#[cfg(windows)]
fn run_windows_session<P: AudioBlockProcessor>(
    shared: &SharedEngineControl,
    processor: &mut P,
    requested_output_id: Option<&str>,
    generation: u64,
) -> SessionExit {
    use std::time::{Duration, Instant};
    use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

    const BUFFER_DURATION_HNS: i64 = 400_000; // 40 ms shared-mode buffer

    let enumerator = match DeviceEnumerator::new() {
        Ok(enumerator) => enumerator,
        Err(error) => return SessionExit::Reconnect(format!("enumerator: {error}")),
    };

    let default_render_id = enumerator
        .get_default_device(Direction::Render)
        .ok()
        .and_then(|d| d.get_id().ok());

    let collection = match enumerator.get_device_collection(Direction::Render) {
        Ok(collection) => collection,
        Err(error) => return SessionExit::Reconnect(format!("device collection: {error}")),
    };

    let count = match collection.get_nbr_devices() {
        Ok(count) => count,
        Err(error) => return SessionExit::Reconnect(format!("device count: {error}")),
    };

    let mut capture_device = None;
    let mut capture_id = String::new();
    let mut capture_name = String::new();
    let mut requested_output = None;
    let mut default_physical_output = None;
    let mut first_physical_output = None;

    for index in 0..count {
        let Ok(device) = collection.get_device_at_index(index) else {
            continue;
        };
        let (Ok(id), Ok(name)) = (device.get_id(), device.get_friendlyname()) else {
            continue;
        };
        if crate::is_fxsound_virtual_endpoint(&name) {
            if capture_device.is_none() {
                capture_id = id;
                capture_name = name;
                capture_device = Some(device);
            }
            continue;
        }
        if requested_output_id == Some(id.as_str()) {
            requested_output = Some((id.clone(), name.clone(), device));
        } else if default_render_id.as_deref() == Some(id.as_str()) {
            default_physical_output = Some((id.clone(), name.clone(), device));
        } else if first_physical_output.is_none() {
            first_physical_output = Some((id, name, device));
        }
    }

    let Some(capture_dev) = capture_device else {
        return SessionExit::VirtualDriverMissing;
    };

    let Some((output_id, output_name, output_dev)) = requested_output
        .or(default_physical_output)
        .or(first_physical_output)
    else {
        return SessionExit::OutputMissing;
    };

    let capture_is_default = default_render_id.as_deref() == Some(capture_id.as_str());

    // Activate & initialize loopback capture on the FxSound virtual render endpoint.
    let mut capture_client = match capture_dev.get_iaudioclient() {
        Ok(client) => client,
        Err(error) => return SessionExit::Reconnect(format!("capture activate: {error}")),
    };
    let capture_mix = match capture_client.get_mixformat() {
        Ok(fmt) => fmt,
        Err(error) => return SessionExit::Reconnect(format!("capture mix format: {error}")),
    };
    let cap_rate = capture_mix.get_samplespersec();
    let cap_channels = usize::from(capture_mix.get_nchannels());
    let cap_bits = capture_mix.get_bitspersample();
    let cap_is_float = matches!(capture_mix.get_subformat(), Ok(SampleType::Float));
    let cap_block_align = usize::from(capture_mix.get_blockalign().max(1) as u16);

    if cap_rate == 0 || cap_channels == 0 || cap_channels > 8 {
        return SessionExit::Reconnect("unsupported capture channel layout".to_owned());
    }

    if let Err(error) = capture_client.initialize_client(
        &capture_mix,
        Direction::Capture,
        StreamMode::PollingShared {
            autoconvert: false,
            buffer_duration_hns: BUFFER_DURATION_HNS,
        },
        None,
    ) {
        return SessionExit::Reconnect(format!("capture init: {error}"));
    }

    let cap_buffer_frames = match capture_client.get_buffer_size() {
        Ok(frames) => frames as usize,
        Err(error) => return SessionExit::Reconnect(format!("capture buffer size: {error}")),
    };
    let capture_reader = match capture_client.get_audiocaptureclient() {
        Ok(reader) => reader,
        Err(error) => return SessionExit::Reconnect(format!("capture service: {error}")),
    };

    // Activate & initialize shared-mode float32 render on the chosen physical endpoint.
    let mut render_client = match output_dev.get_iaudioclient() {
        Ok(client) => client,
        Err(error) => return SessionExit::Reconnect(format!("render activate: {error}")),
    };
    let render_mix = match render_client.get_mixformat() {
        Ok(fmt) => fmt,
        Err(error) => return SessionExit::Reconnect(format!("render mix format: {error}")),
    };
    let out_rate = render_mix.get_samplespersec();
    let out_channels = usize::from(render_mix.get_nchannels());
    if out_rate == 0 || out_channels == 0 || out_channels > 8 {
        return SessionExit::Reconnect("unsupported render channel layout".to_owned());
    }

    let render_is_float = matches!(render_mix.get_subformat(), Ok(SampleType::Float))
        && render_mix.get_bitspersample() == 32;
    let init_result = if render_is_float {
        render_client.initialize_client(
            &render_mix,
            Direction::Render,
            StreamMode::PollingShared {
                autoconvert: false,
                buffer_duration_hns: BUFFER_DURATION_HNS,
            },
            None,
        )
    } else {
        let desired_render_fmt = WaveFormat::new(
            32,
            32,
            SampleType::Float,
            out_rate as usize,
            out_channels,
            None,
        );
        render_client.initialize_client(
            &desired_render_fmt,
            Direction::Render,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: BUFFER_DURATION_HNS,
            },
            None,
        )
    };
    if let Err(error) = init_result {
        return SessionExit::Reconnect(format!("render init: {error}"));
    }

    let render_buffer_frames = match render_client.get_buffer_size() {
        Ok(frames) => frames as usize,
        Err(error) => return SessionExit::Reconnect(format!("render buffer size: {error}")),
    };
    let render_writer = match render_client.get_audiorenderclient() {
        Ok(writer) => writer,
        Err(error) => return SessionExit::Reconnect(format!("render service: {error}")),
    };

    if let Err(error) = processor.set_format(cap_rate, out_channels as u16) {
        return SessionExit::Reconnect(format!("DSP format: {error}"));
    }

    // Preallocate all working buffers before starting streams (zero alloc in loop).
    let max_cap_frames = cap_buffer_frames.max(4_096);
    let max_out_frames = render_buffer_frames
        .max(((max_cap_frames as u64 * u64::from(out_rate)) / u64::from(cap_rate)) as usize + 64)
        .max(4_096);
    let mut cap_raw_bytes = vec![0_u8; max_cap_frames * cap_block_align];
    let mut cap_f32 = vec![0.0_f32; max_cap_frames * cap_channels];
    let mut dsp_f32 = vec![0.0_f32; max_cap_frames * out_channels];
    let mut out_f32 = vec![0.0_f32; max_out_frames * out_channels];
    let mut out_bytes = vec![0_u8; max_out_frames * out_channels * 4];
    let mut resampler = LinearResampler::new(cap_rate, out_rate, out_channels);

    if let Err(error) = capture_client.start_stream() {
        return SessionExit::Reconnect(format!("capture start: {error}"));
    }
    if let Err(error) = render_client.start_stream() {
        let _ = capture_client.stop_stream();
        return SessionExit::Reconnect(format!("render start: {error}"));
    }

    shared.update_snapshot(|s| {
        s.state = EngineState::Running;
        s.capture_device_name = capture_name;
        s.capture_is_default = capture_is_default;
        s.output_device_id = output_id;
        s.output_device_name = output_name;
        s.capture_sample_rate_hz = cap_rate;
        s.capture_channels = cap_channels as u16;
        s.output_sample_rate_hz = out_rate;
        s.output_channels = out_channels as u16;
        s.peak_level = 0.0;
    });

    let mut local_peak = 0.0_f32;
    let mut local_underruns = 0_u64;
    let mut local_dropped = 0_u64;
    let mut last_telemetry = Instant::now();

    let exit = loop {
        if shared.stop.is_stop_requested() {
            break SessionExit::Stopped;
        }
        if shared.restart_generation.load(Ordering::Acquire) != generation {
            break SessionExit::RestartRequested;
        }

        let next_frames = match capture_reader.get_next_packet_size() {
            Ok(Some(frames)) => frames as usize,
            Ok(None) => 0,
            Err(error) => break SessionExit::Reconnect(format!("next packet: {error}")),
        };

        if next_frames == 0 {
            if last_telemetry.elapsed() >= Duration::from_millis(60) {
                local_peak *= 0.65;
                let peak = local_peak;
                shared.update_snapshot(|s| {
                    s.peak_level = peak;
                    s.underruns = local_underruns;
                    s.dropped_frames = local_dropped;
                });
                last_telemetry = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }

        // Drain up to a bounded number of queued capture packets without sleeping.
        let mut total_cap_frames = 0_usize;
        while total_cap_frames < max_cap_frames {
            let packet = match capture_reader.get_next_packet_size() {
                Ok(Some(frames)) => frames as usize,
                Ok(None) => break,
                Err(error) => {
                    let _ = capture_client.stop_stream();
                    let _ = render_client.stop_stream();
                    return SessionExit::Reconnect(format!("next packet: {error}"));
                }
            };
            if packet == 0 {
                break;
            }
            if total_cap_frames + packet > max_cap_frames {
                break;
            }
            let raw_offset = total_cap_frames * cap_block_align;
            let raw_end = raw_offset + packet * cap_block_align;
            match capture_reader.read_from_device(&mut cap_raw_bytes[raw_offset..raw_end]) {
                Ok((read_frames, _info)) => {
                    total_cap_frames += read_frames as usize;
                }
                Err(error) => {
                    let _ = capture_client.stop_stream();
                    let _ = render_client.stop_stream();
                    return SessionExit::Reconnect(format!("capture read: {error}"));
                }
            }
        }

        if total_cap_frames == 0 {
            continue;
        }

        let decoded_frames = decode_samples_to_f32(
            &cap_raw_bytes[..total_cap_frames * cap_block_align],
            total_cap_frames,
            cap_channels,
            cap_bits,
            cap_is_float,
            &mut cap_f32[..total_cap_frames * cap_channels],
        );
        if decoded_frames == 0 {
            continue;
        }

        let converted_frames = convert_channels_f32(
            &cap_f32[..decoded_frames * cap_channels],
            cap_channels,
            &mut dsp_f32[..decoded_frames * out_channels],
            out_channels,
            decoded_frames,
        );

        let dsp_samples = converted_frames * out_channels;
        if let Err(error) =
            processor.process_in_place(&mut dsp_f32[..dsp_samples], converted_frames)
        {
            break SessionExit::Reconnect(format!("DSP process: {error}"));
        }

        let out_frames = resampler.process(&dsp_f32[..dsp_samples], converted_frames, &mut out_f32);
        if out_frames == 0 {
            continue;
        }

        let out_samples = out_frames * out_channels;
        let mut block_peak = 0.0_f32;
        for &sample in &out_f32[..out_samples] {
            let abs = sample.abs();
            if abs > block_peak {
                block_peak = abs;
            }
        }
        local_peak = block_peak.min(1.0).max(local_peak * 0.75);

        let available = match render_client.get_available_space_in_frames() {
            Ok(frames) => frames as usize,
            Err(error) => break SessionExit::Reconnect(format!("render padding: {error}")),
        };
        if available == render_buffer_frames && local_peak > 0.001 {
            local_underruns += 1;
        }
        let frames_to_write = out_frames.min(available);
        if frames_to_write < out_frames {
            local_dropped += (out_frames - frames_to_write) as u64;
        }

        if frames_to_write > 0 {
            let byte_count =
                encode_f32_to_bytes(&out_f32[..frames_to_write * out_channels], &mut out_bytes);
            if let Err(error) = render_writer.write_to_device(&out_bytes[..byte_count], None) {
                break SessionExit::Reconnect(format!("render write: {error}"));
            }
        }

        if last_telemetry.elapsed() >= Duration::from_millis(60) {
            let peak = local_peak;
            shared.update_snapshot(|s| {
                s.peak_level = peak;
                s.underruns = local_underruns;
                s.dropped_frames = local_dropped;
            });
            last_telemetry = Instant::now();
        }
    };

    let _ = capture_client.stop_stream();
    let _ = render_client.stop_stream();
    exit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_stereo_to_mono_and_quad() {
        let stereo = [0.2_f32, 0.6, -0.4, 0.0];
        let mut mono = [0.0_f32; 2];
        assert_eq!(convert_channels_f32(&stereo, 2, &mut mono, 1, 2), 2);
        assert!((mono[0] - 0.4).abs() < 1e-6);
        assert!((mono[1] + 0.2).abs() < 1e-6);

        let mut quad = [0.0_f32; 8];
        assert_eq!(convert_channels_f32(&stereo, 2, &mut quad, 4, 2), 2);
        assert_eq!(&quad[..4], &[0.2, 0.6, 0.2, 0.6]);
        assert_eq!(&quad[4..8], &[-0.4, 0.0, -0.4, 0.0]);
    }

    #[test]
    fn linear_resampler_bypasses_matching_rates_and_scales_mismatched_rates() {
        let input = [0.0_f32, 0.0, 0.5, -0.5, 1.0, -1.0, 0.5, -0.5];
        let mut out = [0.0_f32; 8];
        let mut same = LinearResampler::new(48_000, 48_000, 2);
        assert_eq!(same.process(&input, 4, &mut out), 4);
        assert_eq!(out, input);

        let mut up = LinearResampler::new(48_000, 96_000, 2);
        let mut up_out = [0.0_f32; 32];
        let written = up.process(&input, 4, &mut up_out);
        assert!(written >= 6);
        assert!(up_out[..written * 2].iter().all(|v| v.is_finite()));
    }
}
