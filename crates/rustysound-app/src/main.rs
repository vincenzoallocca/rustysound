// No console window next to the UI; command-line runs attach to their terminal instead.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn load_settings() -> rustysound_core::AppSettings {
    rustysound_core::SettingsStore::default_path()
        .map(rustysound_core::SettingsStore::new)
        .map(|store| store.load())
        .transpose()
        .unwrap_or_else(|error| {
            eprintln!("Could not load settings: {error}");
            None
        })
        .unwrap_or_default()
}

fn print_audio_devices() -> Result<(), rustysound_audio::AudioDeviceError> {
    let devices = rustysound_audio::enumerate_audio_devices()?;
    println!("WASAPI endpoints: {}", devices.len());
    for device in devices {
        let direction = match device.direction {
            rustysound_audio::AudioDeviceDirection::Render => "render",
            rustysound_audio::AudioDeviceDirection::Capture => "capture",
        };
        let default_marker = if device.is_default { " (default)" } else { "" };
        let driver_marker = if device.is_fxsound_virtual_driver {
            " (FxSound virtual driver)"
        } else {
            ""
        };
        println!(
            "  [{direction}] {}{default_marker}{driver_marker} — {} Hz, {} ch, {} bit {}, block-align {} B",
            device.name,
            device.sample_rate_hz,
            device.channels,
            device.bits_per_sample,
            device.sample_type,
            device.block_align_bytes
        );
    }
    Ok(())
}

fn check_audio_route(selected_output_id: Option<&str>) -> Result<(), String> {
    let devices = rustysound_audio::enumerate_audio_devices()
        .map_err(|error| format!("WASAPI enumeration failed: {error:?}"))?;
    let route = rustysound_audio::FxSoundRoutePlan::resolve(&devices, selected_output_id)
        .map_err(|error| format!("FxSound route cannot be resolved safely: {error:?}"))?;
    println!(
        "FxSound loopback capture endpoint: {}",
        route.loopback_capture_endpoint_id
    );
    println!(
        "Physical render endpoint: {}",
        route.physical_render_endpoint_id
    );
    println!("Route check only: no audio stream was opened or modified.");
    Ok(())
}

struct SharedDspControl {
    version: AtomicU64,
    settings: Mutex<rustysound_core::AppSettings>,
}

impl SharedDspControl {
    fn new(initial: rustysound_core::AppSettings) -> Self {
        Self {
            version: AtomicU64::new(1),
            settings: Mutex::new(initial),
        }
    }

    fn update(&self, settings: &rustysound_core::AppSettings) {
        if let Ok(mut guard) = self.settings.lock() {
            *guard = settings.clone();
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

#[cfg(windows)]
struct OriginalDfxProcessor {
    dsp: rustysound_dsp::OriginalDfxDsp,
    control: Arc<SharedDspControl>,
    applied_version: u64,
    last_settings: Option<rustysound_core::AppSettings>,
}

#[cfg(windows)]
impl OriginalDfxProcessor {
    fn new(control: Arc<SharedDspControl>) -> Result<Self, String> {
        let dsp = rustysound_dsp::OriginalDfxDsp::new()
            .map_err(|error| format!("OriginalDfxDsp::new failed: {error:?}"))?;
        Ok(Self {
            dsp,
            control,
            applied_version: 0,
            last_settings: None,
        })
    }

    fn sync_settings_if_changed(&mut self, force: bool) {
        let current_version = self.control.version.load(Ordering::Acquire);
        if !force && current_version == self.applied_version {
            return;
        }
        let Ok(guard) = self.control.settings.try_lock() else {
            return;
        };
        let next = guard.clone();
        drop(guard);

        // Apply only parameters that actually changed to minimize registry writes.
        let prev = self.last_settings.as_ref();
        if force || prev.is_none_or(|p| p.effects.enabled != next.effects.enabled) {
            self.dsp.set_power_on(next.effects.enabled);
            self.dsp.set_equalizer_on(next.effects.enabled);
        }
        if force || prev.is_none_or(|p| p.effects.master_gain_db != next.effects.master_gain_db) {
            let _ = self.dsp.set_master_gain_db(next.effects.master_gain_db);
        }
        if force || prev.is_none_or(|p| p.fx != next.fx) {
            for (effect, value) in next.fx.as_array().into_iter().enumerate() {
                let _ = self.dsp.set_effect_value(effect, value);
            }
        }
        if prev.is_none() || force {
            let _ = self.dsp.set_num_eq_bands(rustysound_core::EQ_BANDS);
        }
        for (band, frequency_hz) in next.equalizer_hz.iter().copied().enumerate() {
            if force || prev.is_none_or(|p| p.equalizer_hz[band] != frequency_hz) {
                let _ = self.dsp.set_eq_band_frequency_hz(band, frequency_hz);
            }
        }
        for (band, gain_db) in next.equalizer_db.iter().copied().enumerate() {
            if force || prev.is_none_or(|p| (p.equalizer_db[band] - gain_db).abs() > 1e-4) {
                let _ = self.dsp.set_eq_band_gain_db(band, gain_db);
            }
        }
        self.last_settings = Some(next);
        self.applied_version = current_version;
    }
}

#[cfg(windows)]
impl rustysound_audio::AudioBlockProcessor for OriginalDfxProcessor {
    fn set_format(&mut self, sample_rate_hz: u32, channels: u16) -> Result<(), String> {
        self.dsp
            .set_signal_format_with_retry(32, channels, sample_rate_hz, 32, 3)
            .map_err(|error| format!("{error:?}"))?;
        self.sync_settings_if_changed(true);
        Ok(())
    }

    fn process_in_place(&mut self, samples: &mut [f32], frames: usize) -> Result<(), String> {
        self.sync_settings_if_changed(false);
        self.dsp
            .process_in_place(samples, frames, false)
            .map_err(|error| format!("{error:?}"))
    }
}

#[cfg(not(windows))]
struct FallbackDspProcessor {
    dsp: rustysound_dsp::DspProcessor,
    control: Arc<SharedDspControl>,
    applied_version: u64,
}

#[cfg(not(windows))]
impl rustysound_audio::AudioBlockProcessor for FallbackDspProcessor {
    fn set_format(&mut self, sample_rate_hz: u32, channels: u16) -> Result<(), String> {
        self.dsp = rustysound_dsp::DspProcessor::new(sample_rate_hz, usize::from(channels))
            .map_err(|error| format!("{error:?}"))?;
        self.applied_version = 0;
        Ok(())
    }

    fn process_in_place(&mut self, samples: &mut [f32], _frames: usize) -> Result<(), String> {
        let version = self.control.version.load(Ordering::Acquire);
        if version != self.applied_version {
            if let Ok(guard) = self.control.settings.try_lock() {
                let _ = self.dsp.configure(&guard);
                self.applied_version = version;
            }
        }
        self.dsp
            .process_interleaved(samples)
            .map_err(|error| format!("{error:?}"))
    }
}

struct AppUiBackend {
    control: Arc<SharedDspControl>,
    engine: Option<rustysound_audio::AudioEngine>,
}

impl AppUiBackend {
    fn new(control: Arc<SharedDspControl>, engine: Option<rustysound_audio::AudioEngine>) -> Self {
        Self { control, engine }
    }
}

impl rustysound_ui::UiBackend for AppUiBackend {
    fn list_output_devices(&mut self) -> Vec<rustysound_ui::UiDeviceItem> {
        match rustysound_audio::enumerate_audio_devices() {
            Ok(devices) => devices
                .into_iter()
                .filter(|d| {
                    d.direction == rustysound_audio::AudioDeviceDirection::Render
                        && !d.is_fxsound_virtual_driver
                })
                .map(|d| rustysound_ui::UiDeviceItem {
                    id: d.id,
                    name: d.name,
                    is_default: d.is_default,
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn is_engine_running(&self) -> bool {
        self.engine.is_some()
    }

    fn start_engine(&mut self, settings: &rustysound_core::AppSettings) {
        if self.engine.is_some() {
            return;
        }
        let control = Arc::clone(&self.control);
        let engine = start_audio_engine(settings, true, control);
        self.engine = Some(engine);
    }

    fn stop_engine(&mut self) {
        if let Some(mut engine) = self.engine.take() {
            engine.stop();
        }
    }

    fn set_output_device(&mut self, output_device_id: Option<String>) {
        if let Some(engine) = &self.engine {
            engine.set_output_device(output_device_id);
        }
    }

    fn apply_settings(&mut self, settings: &rustysound_core::AppSettings) {
        self.control.update(settings);
    }

    fn status(&self) -> rustysound_ui::UiStatus {
        let Some(engine) = &self.engine else {
            return rustysound_ui::UiStatus {
                running: false,
                status_text: "Stopped. Press Start to enhance your sound.".to_owned(),
                detail_text: String::new(),
                routing_hint: String::new(),
                peak_level: 0.0,
                output_device_id: None,
            };
        };

        let snap = engine.snapshot();
        let (status_text, detail_text, routing_hint) = match snap.state {
            rustysound_audio::EngineState::Stopped => {
                ("Stopped".to_owned(), String::new(), String::new())
            }
            rustysound_audio::EngineState::Starting => (
                "Starting…".to_owned(),
                String::new(),
                String::new(),
            ),
            rustysound_audio::EngineState::Running => {
                let status = if snap.capture_is_default {
                    "Enhancing everything you play"
                } else {
                    "Ready, waiting for sound from Windows"
                }
                .to_owned();
                let detail = format!(
                    "Playing on {}, {} kHz, {} channels, {} dropouts",
                    snap.output_device_name,
                    f64::from(snap.output_sample_rate_hz) / 1000.0,
                    snap.output_channels,
                    snap.underruns
                );
                let hint = if snap.capture_is_default {
                    String::new()
                } else {
                    "Windows is not sending sound here. Choose FxSound Speakers as the output in Sound settings."
                        .to_owned()
                };
                (status, detail, hint)
            }
            rustysound_audio::EngineState::WaitingForVirtualDriver => (
                "FxSound audio driver not found".to_owned(),
                "Install FxSound once to add its driver. RustySound connects as soon as it appears."
                    .to_owned(),
                String::new(),
            ),
            rustysound_audio::EngineState::Reconnecting(reason) => (
                "Reconnecting to your audio device…".to_owned(),
                reason,
                String::new(),
            ),
            rustysound_audio::EngineState::Error(error) => (
                "Sound is not being enhanced".to_owned(),
                error,
                String::new(),
            ),
        };

        rustysound_ui::UiStatus {
            running: true,
            status_text,
            detail_text,
            routing_hint,
            peak_level: snap.peak_level,
            output_device_id: engine.requested_output_device(),
        }
    }
}

fn start_audio_engine(
    settings: &rustysound_core::AppSettings,
    take_default_output: bool,
    control: Arc<SharedDspControl>,
) -> rustysound_audio::AudioEngine {
    rustysound_audio::AudioEngine::start(
        settings.output_device_id.clone(),
        settings.output_device_name.clone(),
        take_default_output,
        move || {
            #[cfg(windows)]
            {
                OriginalDfxProcessor::new(control)
            }
            #[cfg(not(windows))]
            {
                let dsp = rustysound_dsp::DspProcessor::new(48_000, 2)
                    .map_err(|error| format!("{error:?}"))?;
                Ok(FallbackDspProcessor {
                    dsp,
                    control,
                    applied_version: 0,
                })
            }
        },
    )
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if arguments.len() > 1 {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: no pointers involved; it only fails when there is no parent console.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }

    if arguments.iter().any(|argument| argument == "--route-check") {
        let selected_output_id = arguments
            .iter()
            .find_map(|argument| argument.strip_prefix("--output-id="));
        if let Err(error) = check_audio_route(selected_output_id) {
            eprintln!("{error}");
            std::process::exit(2);
        }
        return;
    }

    if arguments
        .iter()
        .any(|argument| argument == "--dsp-self-test")
    {
        let settings = load_settings();
        let mut processor =
            rustysound_dsp::DspProcessor::new(48_000, 2).expect("valid test format");
        processor
            .configure(&settings)
            .expect("persisted settings are validated by the settings parser");
        let mut samples = vec![0.0_f32; 48_000 * 2];
        for (frame, pair) in samples.chunks_exact_mut(2).enumerate() {
            let phase = 2.0 * std::f32::consts::PI * 440.0 * frame as f32 / 48_000.0;
            pair[0] = phase.sin() * 0.1;
            pair[1] = pair[0];
        }
        processor
            .process_interleaved(&mut samples)
            .expect("aligned stereo samples");
        let peak = samples
            .iter()
            .fold(0.0_f32, |value, sample| value.max(sample.abs()));
        println!(
            "DSP self-test passed: preset={}, enabled={}, peak={peak:.5}",
            settings.selected_preset,
            processor.is_enabled()
        );
        return;
    }

    if arguments
        .iter()
        .any(|argument| argument == "--original-dsp-self-test")
    {
        #[cfg(windows)]
        {
            let settings = load_settings();
            let mut processor = match rustysound_dsp::OriginalDfxDsp::new() {
                Ok(processor) => processor,
                Err(error) => {
                    eprintln!("Original FxSound DSP initialization failed: {error:?}");
                    return;
                }
            };
            if let Err(error) = processor.set_signal_format_with_retry(32, 2, 48_000, 32, 3) {
                eprintln!("Original FxSound DSP format setup failed: {error:?}");
                return;
            }
            if let Err(error) = processor.configure_from_settings(&settings) {
                eprintln!("Original FxSound DSP configuration failed: {error:?}");
                return;
            }
            let mut samples = vec![0.0_f32; 48_000 * 2];
            for (frame, pair) in samples.chunks_exact_mut(2).enumerate() {
                let phase = 2.0 * std::f32::consts::PI * 440.0 * frame as f32 / 48_000.0;
                pair[0] = phase.sin() * 0.1;
                pair[1] = pair[0];
            }
            if let Err(error) = processor.process_in_place(&mut samples, 48_000, false) {
                eprintln!("Original FxSound DSP processing failed: {error:?}");
                return;
            }
            let peak = samples
                .iter()
                .fold(0.0_f32, |value, sample| value.max(sample.abs()));
            println!(
                "Original FxSound DSP self-test passed; bands={}, peak={peak:.5}",
                processor.num_eq_bands()
            );
        }
        #[cfg(not(windows))]
        eprintln!("The original FxSound DSP bridge is available only on Windows.");
        return;
    }

    if arguments
        .iter()
        .any(|argument| argument == "--audio-smoke-test")
    {
        println!("Playing a 440 Hz WASAPI test tone for 3 seconds...");
        match rustysound_audio::play_wasapi_test_tone(3) {
            Ok(()) => println!("WASAPI render smoke test completed."),
            Err(error) => eprintln!("WASAPI render smoke test failed: {error:?}"),
        }
        return;
    }

    let settings = load_settings();
    let control = Arc::new(SharedDspControl::new(settings.clone()));
    let no_autostart = arguments.iter().any(|arg| arg == "--no-autostart");
    let headless = arguments.iter().any(|arg| arg == "--headless");

    if headless {
        if let Err(error) = print_audio_devices() {
            eprintln!("WASAPI enumeration unavailable: {error:?}");
        }
        // Ctrl+C ends this mode at once, with no chance to give the Windows output back.
        let mut engine = start_audio_engine(&settings, false, control);
        println!("Running headless loopback engine (press Ctrl+C to stop)...");
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let snap = engine.snapshot();
            println!(
                "state={:?} peak={:.3} underruns={} dropped={} {} -> {}",
                snap.state,
                snap.peak_level,
                snap.underruns,
                snap.dropped_frames,
                snap.capture_device_name,
                snap.output_device_name
            );
            if matches!(snap.state, rustysound_audio::EngineState::Error(_)) {
                break;
            }
        }
        engine.stop();
        return;
    }

    // Two instances would process and play the same sound twice.
    if rustysound_ui::activate_running_window() {
        return;
    }

    let initial_engine = if settings.auto_start && !no_autostart {
        Some(start_audio_engine(&settings, true, Arc::clone(&control)))
    } else {
        None
    };

    let backend = Box::new(AppUiBackend::new(control, initial_engine));
    let in_tray = arguments.iter().any(|arg| arg == "--tray");
    if let Err(error) = rustysound_ui::run_native_window(settings, backend, in_tray) {
        eprintln!("Could not start native UI: {error}");
    }
}
