fn main() {
    if std::env::args().any(|argument| argument == "--dsp-self-test") {
        let mut settings = rustysound_core::AppSettings::default();
        settings.apply_preset("Vocal");
        let mut processor =
            rustysound_dsp::DspProcessor::new(48_000, 2).expect("valid test format");
        processor
            .configure(&settings)
            .expect("valid built-in preset");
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

    if std::env::args().any(|argument| argument == "--audio-smoke-test") {
        println!("Playing a 440 Hz WASAPI test tone for 3 seconds...");
        match rustysound_audio::play_wasapi_test_tone(3) {
            Ok(()) => println!("WASAPI render smoke test completed."),
            Err(error) => eprintln!("WASAPI render smoke test failed: {error:?}"),
        }
        return;
    }

    println!("{} — development build", rustysound_core::PROJECT_NAME);

    if let Some(path) = rustysound_core::SettingsStore::default_path() {
        let store = rustysound_core::SettingsStore::new(path);
        match store.load() {
            Ok(settings) => println!(
                "Settings loaded: enabled={}, preset={}, preamp={:.1} dB",
                settings.effects.enabled, settings.selected_preset, settings.effects.master_gain_db
            ),
            Err(error) => eprintln!("Could not load settings: {error}"),
        }
    }

    // WASAPI/COM objects are thread-affine. Enumerate on a dedicated MTA
    // control thread and never on the future real-time audio worker.
    let enumeration = std::thread::spawn(rustysound_audio::enumerate_audio_devices);
    match enumeration.join() {
        Ok(Ok(devices)) => {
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
        }
        Ok(Err(error)) => eprintln!("WASAPI enumeration unavailable: {error:?}"),
        Err(_) => eprintln!("WASAPI enumeration worker panicked"),
    }

    if let Err(error) = rustysound_ui::run_native_window(settings) {
        eprintln!("Could not start native UI: {error}");
    }
}
