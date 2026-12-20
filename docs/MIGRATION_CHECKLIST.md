# Migration checklist

## Compatibility inventory

- [ ] Command-line options: power, preset, view, output, language, EQ bands, balance, filter Q, master gain, volume leveling, minimized startup, GPU override and status.
- [ ] Single-instance behavior and forwarding arguments to the running process.
- [ ] Preset load/save/autosave/import/export and validation.
- [ ] Audio power toggle and all DSP/effect controls.
- [ ] Device enumeration, preferred output, reconnect and HDMI failover.
- [ ] Tray menu, Lite/Pro views, window position and always-on-top.
- [ ] Global hotkeys and session/power notifications.
- [ ] Theme, language, notifications and tooltips.
- [ ] Crash dump, crash logging and safe restart behavior.
- [ ] UI Automation/accessibility cleanup and keyboard navigation.
- [ ] Automatic updates and startup registration.

## Rust implementation gates

- [x] Audio buffer planning and the three legacy application-buffer ownership slots have a platform-independent Rust primitive.
- [x] Audio worker stop signaling has an atomic Release/Acquire primitive and cross-thread unit test.
- [ ] Each subsystem has a documented interface and ownership model.
- [x] Driver routing topology is documented from source: capture loopback on the FxSound virtual render endpoint, DSP, then render to a distinct physical output. Rust route planner rejects ambiguous/unsafe routing.
- [ ] Audio callback has bounded execution and no allocation/blocking.
- [ ] DSP outputs match reference vectors within a documented tolerance.
- [ ] Feature-level integration tests pass on Windows 10 and 11 x64.
- [ ] Baseline and candidate performance measurements are reproducible.
- [ ] Rollback to the existing app/driver remains possible.

## Current phase

M0 source audit and the Windows DSP bridge build are in place. WASAPI endpoint enumeration, a deterministic route-planning diagnostic, buffer ownership and stop-signal primitives exist. The continuous WASAPI stream, live virtual-driver routing, DSP stream integration and full GUI remain unfinished. The workspace is not a functioning replacement application. Do not install it or use it as the system audio path.
