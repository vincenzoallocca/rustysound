//! Live WASAPI loopback capture -> DSP -> render passthrough engine.
//!
//! Captures system audio from the installed FxSound virtual render endpoint via
//! shared-mode WASAPI loopback, invokes the caller-provided processor on the
//! dedicated worker thread, converts channels if needed using preallocated
//! buffers, and renders to the selected physical output endpoint.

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

/// View samples as the raw bytes WASAPI reads and writes.
#[cfg(windows)]
fn as_bytes_mut(samples: &mut [f32]) -> &mut [u8] {
    // SAFETY: any bit pattern is valid for both f32 and u8, and u8 has no alignment needs.
    unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), size_of_val(samples)) }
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

    let mut capture_is_default = default_render_id.as_deref() == Some(capture_id.as_str());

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
    if cap_rate == 0 || cap_channels == 0 || cap_channels > 8 {
        return SessionExit::Reconnect("unsupported capture channel layout".to_owned());
    }

    // Both streams use f32 at the capture rate. Windows converts only when a device
    // differs, with a better resampler than a hand-written one.
    let float_format = |channels: usize, mix: &WaveFormat| {
        let mask = Some(mix.get_dwchannelmask()).filter(|mask| *mask != 0);
        WaveFormat::new(32, 32, SampleType::Float, cap_rate as usize, channels, mask)
    };
    let capture_mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: BUFFER_DURATION_HNS,
    };
    if let Err(error) = capture_client.initialize_client(
        &float_format(cap_channels, &capture_mix),
        Direction::Capture,
        capture_mode,
        None,
    ) {
        return SessionExit::Reconnect(format!("capture init: {error}"));
    }
    let capture_event = match capture_client.set_get_eventhandle() {
        Ok(event) => event,
        Err(error) => return SessionExit::Reconnect(format!("capture event: {error}")),
    };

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

    // Capture starts with a burst that can fill its whole buffer; leave room for that
    // plus the lead-in, or the first milliseconds of every sound get dropped.
    let render_mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: BUFFER_DURATION_HNS * 2,
    };
    if let Err(error) = render_client.initialize_client(
        &float_format(out_channels, &render_mix),
        Direction::Render,
        render_mode,
        None,
    ) {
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
    let mut capture = vec![0.0_f32; cap_buffer_frames * cap_channels];
    let mut converted = if cap_channels == out_channels {
        Vec::new()
    } else {
        vec![0.0_f32; cap_buffer_frames * out_channels]
    };
    // 10 ms of silence queued ahead of new sound absorbs scheduling jitter.
    let mut lead_in = vec![0.0_f32; cap_rate as usize / 100 * out_channels];

    if let Err(error) = capture_client.start_stream() {
        return SessionExit::Reconnect(format!("capture start: {error}"));
    }
    if let Err(error) = render_client.start_stream() {
        let _ = capture_client.stop_stream();
        return SessionExit::Reconnect(format!("render start: {error}"));
    }

    // Unlike the periodic telemetry this update must not be skipped.
    let running = |s: &mut EngineSnapshot| {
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
    };
    if let Ok(mut guard) = shared.snapshot.lock() {
        running(&mut guard);
    }

    let mut peak = 0.0_f32;
    let mut underruns = 0_u64;
    let mut dropped = 0_u64;
    let mut idle = true;
    let mut last_telemetry = Instant::now();
    let mut last_default_check = last_telemetry;

    let exit = loop {
        if shared.stop.is_stop_requested() {
            break SessionExit::Stopped;
        }
        if shared.restart_generation.load(Ordering::Acquire) != generation {
            break SessionExit::RestartRequested;
        }

        if last_telemetry.elapsed() >= Duration::from_millis(40) {
            shared.update_snapshot(|s| {
                s.peak_level = peak;
                s.underruns = underruns;
                s.dropped_frames = dropped;
                s.capture_is_default = capture_is_default;
            });
            peak *= 0.8;
            last_telemetry = Instant::now();
        }

        let packet_frames = match capture_reader.get_next_packet_size() {
            Ok(frames) => frames.unwrap_or(0) as usize,
            Err(error) => break SessionExit::Reconnect(format!("next packet: {error}")),
        };
        if packet_frames == 0 {
            // Windows signals new audio; the timeout only bounds how long a stop takes.
            if capture_event.wait_for_event(100).is_err() {
                idle = true;
                peak = 0.0;
                // Nothing is playing, so a slow COM call cannot cause a glitch here.
                if last_default_check.elapsed() >= Duration::from_secs(1) {
                    last_default_check = Instant::now();
                    capture_is_default = enumerator
                        .get_default_device(Direction::Render)
                        .and_then(|device| device.get_id())
                        .is_ok_and(|id| id == capture_id);
                }
            }
            continue;
        }
        // Sound is arriving, whatever Windows calls the default.
        capture_is_default = true;
        if packet_frames > cap_buffer_frames {
            break SessionExit::Reconnect("capture packet exceeds the device buffer".to_owned());
        }

        let packet = &mut capture[..packet_frames * cap_channels];
        let frames = match capture_reader.read_from_device(as_bytes_mut(packet)) {
            Ok((frames, _)) => frames as usize,
            Err(error) => break SessionExit::Reconnect(format!("capture read: {error}")),
        };
        let block = if cap_channels == out_channels {
            &mut capture[..frames * out_channels]
        } else {
            convert_channels_f32(&capture, cap_channels, &mut converted, out_channels, frames);
            &mut converted[..frames * out_channels]
        };

        if let Err(error) = processor.process_in_place(block, frames) {
            break SessionExit::Reconnect(format!("DSP process: {error}"));
        }
        for sample in block.iter_mut() {
            // Measured before limiting, so a peak above 1.0 tells the UI about clipping.
            peak = peak.max(sample.abs());
            *sample = sample.clamp(-1.0, 1.0);
        }

        let mut available = match render_client.get_available_space_in_frames() {
            Ok(frames) => frames as usize,
            Err(error) => break SessionExit::Reconnect(format!("render padding: {error}")),
        };
        if available == render_buffer_frames {
            // An empty queue is a glitch only while sound was already playing.
            underruns += u64::from(!idle);
            if let Err(error) = render_writer.write_to_device(as_bytes_mut(&mut lead_in), None) {
                break SessionExit::Reconnect(format!("render write: {error}"));
            }
            available -= lead_in.len() / out_channels;
        }
        idle = false;

        let writable = frames.min(available);
        dropped += (frames - writable) as u64;
        if writable > 0 {
            let bytes = as_bytes_mut(&mut block[..writable * out_channels]);
            if let Err(error) = render_writer.write_to_device(bytes, None) {
                break SessionExit::Reconnect(format!("render write: {error}"));
            }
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
}
