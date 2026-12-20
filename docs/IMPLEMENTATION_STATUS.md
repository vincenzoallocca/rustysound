# RustySound implementation status

This branch is an active migration, not a release build.

## Implemented and covered by deterministic code

- Rust workspace split into app, core, audio, UI and DSP crates.
- Windows-only WASAPI endpoint enumeration for render and capture endpoints.
- Deterministic FxSound route planner that separates loopback capture on the
  virtual render endpoint from output on a physical render endpoint. It rejects
  ambiguous physical outputs unless an endpoint ID is explicitly selected.
- Opt-in `--route-check` / `--output-id=<endpoint-id>` diagnostic. It does not
  open streams or change system audio routing.
- Mix-format inspection: sample rate, channel count, container bits, block
  alignment and sample subtype.
- Opt-in shared-mode WASAPI render smoke test:
  `cargo run --release -p rustysound-app -- --audio-smoke-test`.
- Preallocated capture/playback/file-playback buffer owner and checked buffer
  sizing.
- Atomic worker stop signal with cross-thread test.
- Independent Rust ten-band peaking EQ and preamp processing chain, with fixed
  per-channel filter state, application-settings/preset configuration, and no
  heap allocation in its sample processing method.
- C ABI bridge source and Windows build integration for the original upstream
  C++ DfxDsp static library. A RustySound-specific MSBuild project includes the
  required upstream utility translation units; the original FxSound project
  file and driver package are left unchanged. The wrapper preserves the original 32-bit-float
  buffer-to-short-pointer ABI adaptation and provides an opt-in DSP smoke test.
  The bridge build and runtime behaviour still require CI and machine validation.
- Native Win32 settings controls for toggling effects and cycling built-in
  presets; changes are persisted to the user's settings file.
- Settings parser/store and five starter presets.
- Initial native Win32 diagnostic window.
- Windows process sampler and repeatable benchmark protocol.

## Not implemented yet

- Continuous WASAPI capture-to-render passthrough with format conversion,
  resampling, queueing, device failover and graceful restart. The route planner
  is only a topology validation step, not a streaming engine.
- Live activation and routing through the installed FxSound virtual endpoint;
  current route detection is diagnostic only.
- Live WASAPI-to-original-DfxDsp-to-WASAPI streaming. The Rust EQ remains a
  separate starter implementation and is not numerically equivalent to FxSound.
- Full application controls, editable EQ/preamp/effect controls, settings
  dialog, system tray, notifications, hotkeys, accessibility and update workflow.
- Installer/package integration and driver-presence checks.
- Hardware-backed audio regression tests and before/after RAM/CPU results.

## Driver safety

The original driver files and installer projects are kept unchanged. The
current app only enumerates Windows endpoints and can play an opt-in test tone
through the Windows default render endpoint. It does not install, update,
replace or configure the FxSound driver.

## Validation boundary

GitHub Actions can compile and test the Rust workspace on a Windows runner.
It cannot validate the user's real endpoint topology, installed FxSound
virtual driver, Bluetooth/HDMI transitions, audible quality, or memory
consumption on the user's machine. Those require hardware testing after the
continuous passthrough and original DSP bridge are implemented.
