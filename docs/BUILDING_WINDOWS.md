# Windows build and diagnostic commands

## Requirements

- Windows 10/11 x64.
- Rust stable with the MSVC target.
- Visual Studio Build Tools with the Desktop development with C++ workload,
  MSBuild and the Windows SDK.
- The Visual C++ toolset version declared by the upstream DSP project (currently v145).

The DSP crate's Windows build script invokes MSBuild on the upstream
`dsp/RustySoundDfxDsp.vcxproj`, then compiles the RustySound C ABI adapter and links the
resulting static library. The upstream `dsp/DfxDsp.vcxproj` and original FxSound driver package remain
unchanged; the RustySound-specific project builds the same upstream DSP sources
plus the utility translation units needed by its standalone static library.

## Build

Run from the repository root in a Visual Studio Developer PowerShell:

```powershell
cargo build --workspace --release
```

## Diagnostics

```powershell
# Enumerate active WASAPI endpoints and open the native settings window.
cargo run --release -p rustysound-app

# Process a synthetic stereo signal through the Rust EQ and preamp.
cargo run --release -p rustysound-app -- --dsp-self-test

# Play a low-level 440 Hz tone through the default WASAPI render endpoint.
cargo run --release -p rustysound-app -- --audio-smoke-test

# Instantiate the original FxSound DfxDsp C++ engine and process a synthetic
# stereo signal. This does not route system audio to the speakers.
cargo run --release -p rustysound-app -- --original-dsp-self-test
```

The audio smoke test is audible. The original-DSP test may show a native
initialization dialog if the upstream DSP cannot initialize. Neither command
starts a continuous system-audio processing path.

## Current limitation

The settings window can persist the effects toggle and cycle built-in presets,
and the DSP implementations can be tested independently. The application is
not yet a replacement for FxSound: it does not continuously capture the
FxSound virtual render endpoint, process its packets through DfxDsp and render
them to the selected physical output. Do not change the Windows default audio
device or uninstall the original FxSound driver in an attempt to use this
development build.
