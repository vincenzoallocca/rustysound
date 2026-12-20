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

fn main() {
    let arguments: Vec<String> = std::env::args().collect();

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
            println!("Original FxSound DSP self-test passed; peak={peak:.5}");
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

    println!("{} — development build", rustysound_core::PROJECT_NAME);
    let settings = load_settings();
    println!(
        "Settings loaded: enabled={}, preset={}, preamp={:.1} dB",
        settings.effects.enabled, settings.selected_preset, settings.effects.master_gain_db
    );

    let enumeration = std::thread::spawn(print_audio_devices);
    match enumeration.join() {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("WASAPI enumeration unavailable: {error:?}"),
        Err(_) => eprintln!("WASAPI enumeration worker panicked"),
    }

    if let Err(error) = rustysound_ui::run_native_window(settings) {
        eprintln!("Could not start native UI: {error}");
    }
}
