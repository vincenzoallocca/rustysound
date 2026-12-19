# RustySound — Rust Edition

## Objective

Migrate the FxSound Windows application toward a Rust-first implementation,
with **private memory/RAM usage as the primary optimization metric**. Preserve
the existing FxSound virtual audio driver and its user-visible behavior while
replacing the application and its supporting runtime incrementally.

## Confirmed repository facts

- The upstream application is a Windows desktop app built around JUCE.
- The source tree has three major components: `fxsound/` (GUI/application),
  `audiopassthru/` (device and virtual-driver integration), and `dsp/`
  (real-time DSP).
- The upstream README says the application requires the separately installed
  FxSound Audio Enhancer virtual driver.
- The repository is AGPL-3.0. The `Resources` submodule points to the
  separate `fxsound2/Resources` repository.
- The existing passthrough and DSP code are compatibility references. They
  are not being deleted or replaced in the initial migration.

## Architecture direction

| Crate | Responsibility |
|---|---|
| `rustysound-app` | Process startup, lifecycle and orchestration |
| `rustysound-core` | Platform-independent state and configuration |
| `rustysound-ui` | Native Win32 GUI, tray and window lifecycle |
| `rustysound-audio` | Device enumeration, driver protocol and audio lifecycle |
| `rustysound-dsp` | Rust DSP implementations and equivalence tests |

No Electron, WebView2, Qt, JUCE, or heavyweight GUI runtime is planned for the
new UI. Windows 10/11 x64 is the initial target.

## Migration rules

1. Keep the existing driver installed and operational; do not modify its
   separate repository as part of this migration.
2. Reverse-engineer and document the current app-to-driver contract before
   replacing `audiopassthru`.
3. Keep the audio callback real-time safe: no heap allocation, blocking locks,
   synchronous file I/O, or synchronous logging in the callback.
4. Preallocate buffers and transfer control changes through bounded,
   non-blocking mechanisms.
5. Keep the original DSP as the reference until Rust output is numerically
   equivalent over deterministic test vectors.
6. Do not remove JUCE/C++ sources until the corresponding Rust feature has
   passed functional and compatibility tests.
7. Measure before optimizing. Never claim a RAM improvement without a
   reproducible baseline and comparable post-change measurements.

## Milestones

- **M0 — Baseline and contract map:** source inventory, build instructions,
  driver protocol map, startup/process/thread inventory, RAM/CPU/audio baseline.
- **M1 — Rust foundation:** workspace, shared state, error model, logging policy,
  configuration and lifecycle contracts.
- **M2 — Native Win32 UI:** main window, tray icon, settings and accessibility.
- **M3 — Audio integration:** device discovery and driver passthrough parity.
- **M4 — DSP migration:** one effect at a time with reference-vector tests.
- **M5 — RAM and performance:** measure working set/private bytes, CPU, handles,
  threads, startup, idle and active audio; optimize only measured hotspots.
- **M6 — Packaging:** installer/update path and rollback-safe migration.

## Measurement protocol

Record at least five runs and report the median for each scenario:

- process idle/minimized to tray;
- main window open;
- audio active with neutral settings;
- audio active with all effects enabled;
- device switch and resume;
- long-running session (at least two hours).

Track Private Bytes, Working Set, Private Working Set, CPU, thread count,
handle count, startup time, audio underruns/dropouts and functional regressions.
Compare against the same upstream build, Windows version, audio device, sample
rate and buffer size.

Targets such as a 30% idle-RAM reduction are hypotheses, not promises. The
release gate is measured improvement with no audio stability regression.

## Current status

The Rust workspace and CI scaffold are present. The audio crate now has
platform-independent checked buffer sizing, a fallible owner for the three
reusable application-side float buffers, and an atomic worker-stop signal with
a cross-thread test. The source audit has traced the legacy stop-flag accesses
and buffer ownership paths.

These primitives are not yet connected to WASAPI, the FxSound driver, or the
DSP. The application entry point remains intentionally inert; there is no
usable RustySound audio path or native GUI yet. Windows CI is the validation
gate for every commit, but passing workspace checks does not imply live audio
compatibility or a RAM improvement. The original source and driver remain
untouched.
