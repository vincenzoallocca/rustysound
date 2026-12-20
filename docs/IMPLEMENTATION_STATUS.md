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
  fractional linear resampling -> physical render passthrough engine
  (`crates/rustysound-audio/src/engine.rs`):
  - Captures from the installed `FxSound Speakers (FxSound Audio Enhancer)`
    virtual render endpoint via shared-mode loopback.
  - Routes to any user-selected non-FxSound physical render endpoint (preventing
    feedback loops).
  - Preallocates working buffers per session and uses an atomic version counter
    with `try_lock()` for lock-free steady-state parameter updates.
  - Supports live output device switching, disconnect recovery, and peak
    metering.
- Native Win32 control UI (`rustysound-ui`) using pure Win32 common controls:
  - Start/Stop Audio, Effects ON/OFF, Output Device dropdown + Refresh,
    Preset selector (`Flat`, `Bass Boost`, `Vocal`, `Treble`, `Rock`, `Custom`),
    5 FxSound effect sliders, Master Gain slider, 10-band vertical EQ sliders
    aligned to FxSound's default 10-band center frequencies, Reset EQ, live peak
    meter, status/format readout, and Sound Settings shortcut.
- Durable INI settings (`%APPDATA%\RustySound\settings.ini`) covering effects,
  5 FxSound knobs, 10-band EQ, preamp, selected preset, output device, and
  `auto_start`.
- CLI flags: `--route-check`, `--no-autostart`, `--headless`,
  `--dsp-self-test`, `--original-dsp-self-test`, and `--audio-smoke-test`.
- Verified locally with `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, and `cargo build --workspace --release`
  (~497 KB exe, ~12.96 MB Private Bytes / ~23.02 MB Working Set median with GUI
  open vs FxSound 1.2.16.0 at 15.64 MB Private Bytes / 28.21 MB Working Set).

## Not implemented yet

- System tray icon, minimize-to-tray, global hotkeys, and user-created preset
  files (`.fac` import/export).
- Live spectrum visualizer rendered from `DfxDsp::getSpectrumBandValues`.
- Windows installer/packaging and CI-published release artifacts.
- Long-duration endurance benchmarks (2+ hours) with identical continuous audio
  playback.
