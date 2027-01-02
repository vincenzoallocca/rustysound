# RustySound implementation status

This branch provides a working Windows x64 build with live WASAPI loopback audio
routing through the original FxSound `DfxDsp` C++ engine and a native Win32 UI.

## Implemented and verified

- Rust workspace split into `app`, `core`, `audio`, `ui`, and `dsp` crates.
- Fixed isolated MSBuild project (`dsp/RustySoundDfxDsp.vcxproj`) with missing
  `operatingSystem.cpp` added and CRT aligned to `/MD` (`MultiThreadedDLL`) —
  zero compiler and zero linker (`LNK4098`) warnings.
- `rustysound-dsp/build.rs` discovers Visual Studio Build Tools via `vswhere`
  (`-latest` with fallback to `-all`) and links `shell32`.
- Original FxSound `DfxDsp` C ABI bridge exposing power, EQ on/off, 10-band EQ
  mode (`setNumBands`), band frequency queries, spectrum values, master gain,
  all 5 FxSound effects (`Clarity`/`Fidelity`, `Ambience`, `Surround`,
  `Dynamic Boost`, `Bass Boost`), and in-place float32 processing.
- Explicit FxSound endpoint route planning (`FxSoundRoutePlan`) and safe
  `--route-check` / `--output-id=...` diagnostic command.
- Live WASAPI loopback capture -> channel conversion -> `OriginalDfxDsp` ->
  render engine (`crates/rustysound-audio/src/engine.rs`):
  - Event-driven capture: no polling while nothing is playing.
  - Both streams run at the capture rate in f32; Windows resamples when the
    output device uses another rate.
  - Preallocates its buffers per session and uses an atomic version counter
    with `try_lock()` for parameter updates.
  - Supports live output device switching, disconnect recovery, and peak
    metering.
  - Makes FxSound Speakers the Windows default output while it runs (console and
    multimedia roles; calls keep their device) and gives the default back to the
    real output on Stop, exit and Windows shutdown. Not after a crash or a kill.
  - Follows the output picked in Windows, and goes back to the chosen one when it
    is plugged in again, by name when pairing it again gave it a new id.
  - Keeps volume and mute of FxSound Speakers and of the real output together.
- DfxDsp loads its rear, side, center and subwoofer engines (about 1.6 MB each)
  only for formats that have those channels.
- Native Win32 window (`rustysound-ui`): dark, per-monitor DPI aware, standard
  controls with custom drawing, so keyboard and screen readers work.
  - Sliders: click to jump, wheel to nudge, double-click, Ctrl+click or Delete
    to go back to neutral.
  - Reset can be undone, and "Custom" keeps the user's mix while trying presets.
  - Minimize goes to the tray; the tray menu has Open, Effects and Exit.
  - A second start brings the running window to the front.
  - Windows high contrast mode falls back to system drawing.
- The 13 original FxSound factory presets, including their band frequencies. A test
  compares them with the `.fac` files in `Installer/Resources/Factsoft`.
- The user's own presets in `%APPDATA%\RustySound\Presets`, in FxSound's `.fac`
  format: save, replace, delete. The ones made in FxSound are copied on first start;
  presets with another number of bands keep their curve on the 10 bands.
- Global shortcuts (fixed keys, can be switched off from the tray menu).
- Durable INI settings (`%APPDATA%\RustySound\settings.ini`) covering effects,
  5 FxSound knobs, 10-band EQ, preamp, selected preset, output device, and
  `auto_start`.
- CLI flags: `--tray`, `--route-check`, `--no-autostart`, `--headless`,
  `--dsp-self-test`, `--original-dsp-self-test`, and `--audio-smoke-test`.
- Verified locally with `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, and `cargo build --workspace --release`.
  Measurements are in the README.

## Not implemented yet

- Shortcuts with keys chosen by the user.
- Live spectrum visualizer rendered from `DfxDsp::getSpectrumBandValues`.
- Windows installer/packaging and CI-published release artifacts.
- Long-duration endurance benchmarks (2+ hours) with identical continuous audio
  playback.
