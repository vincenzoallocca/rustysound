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
- [ ] Driver protocol is documented from source before integration.
- [ ] Audio callback has bounded execution and no allocation/blocking.
- [ ] DSP outputs match reference vectors within a documented tolerance.
- [ ] Feature-level integration tests pass on Windows 10 and 11 x64.
- [ ] Baseline and candidate performance measurements are reproducible.
- [ ] Rollback to the existing app/driver remains possible.

## Current phase

M0 source audit is in progress; the audio crate contains only platform-independent planning, buffer ownership and stop-signal primitives. No WASAPI/driver connection or DSP bridge exists yet. The workspace is not a functioning replacement application. Do not install it or use it as the system audio path.
\n\n## RustySound diagnostics\n\nThe development build supports a non-invasive FxSound topology check:\n\n- `--route-check`: enumerate endpoints and resolve the FxSound virtual loopback endpoint plus a physical output when unambiguous.\n- `--route-check --output-id="{WASAPI endpoint ID}"`: explicitly select the physical render endpoint when multiple outputs exist.\n\nThis command does not open an audio stream, change the Windows default device, or install/modify the driver.\n