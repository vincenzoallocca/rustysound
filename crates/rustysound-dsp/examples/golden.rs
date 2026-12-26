//! Render a deterministic signal through DfxDsp and write the raw f32 output,
//! so two builds of the C++ engine can be compared bit for bit.
//! Usage: cargo run --release -p rustysound-dsp --example golden -- out.f32

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::io::Write;

    let path = std::env::args().nth(1).expect("output path");
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    // One instance across all formats also covers switching channel layouts.
    let mut dsp = rustysound_dsp::OriginalDfxDsp::new().unwrap();
    for (rate, channels) in [
        (48_000, 2),
        (44_100, 2),
        (48_000, 1),
        (48_000, 8),
        (96_000, 2),
        (48_000, 6),
        (48_000, 4),
        (192_000, 2),
    ] {
        for preset in ["Default", "General", "Bass Boost"] {
            let mut settings = rustysound_core::AppSettings::default();
            assert!(settings.apply_preset(preset));
            dsp.set_signal_format_with_retry(32, channels, rate, 32, 3)
                .unwrap();
            dsp.configure_from_settings(&settings).unwrap();

            let block = rate as usize / 100;
            let mut noise = 1_u32;
            for index in 0..100 {
                let mut samples = Vec::with_capacity(block * usize::from(channels));
                for frame in 0..block {
                    let time = (index * block + frame) as f32 / rate as f32;
                    for channel in 0..channels {
                        noise ^= noise << 13;
                        noise ^= noise >> 17;
                        noise ^= noise << 5;
                        let tone = (time * 110.0 * (channel + 1) as f32 * 6.283_185_5).sin();
                        samples.push(tone * 0.25 + (noise as f32 / u32::MAX as f32 - 0.5) * 0.1);
                    }
                }
                dsp.process_in_place(&mut samples, block, false).unwrap();
                for sample in samples {
                    file.write_all(&sample.to_le_bytes()).unwrap();
                }
            }
        }
    }
}
