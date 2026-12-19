# RAM, CPU and audio validation

## Current state

The repository includes a Windows process sampler at
`tools/benchmark-process.ps1`. No valid before/after result exists yet:
RustySound does not currently run a live audio path, and the original FxSound
and RustySound have not been measured on the same machine and workload.

Do not describe a memory reduction as achieved until the comparison below has
been run against release builds on the same Windows installation.

## Process sampler

Run PowerShell from the repository root:

```powershell
.\tools\benchmark-process.ps1 -ProcessName FxSound -DurationSeconds 180 -OutputPath .\fxsound-idle.csv
.\tools\benchmark-process.ps1 -ProcessName FxSound -DurationSeconds 180 -OutputPath .\fxsound-audio.csv
.\tools\benchmark-process.ps1 -ProcessName rustysound -DurationSeconds 180 -OutputPath .\rustysound-idle.csv
.\tools\benchmark-process.ps1 -ProcessName rustysound -DurationSeconds 180 -OutputPath .\rustysound-audio.csv
```

The audio-active runs must use the same physical output device, sample rate,
channel layout, volume and playback workload. Keep other applications and
Windows power settings unchanged. The sampler records working set, private
bytes, paged memory, CPU time/percentage, thread count and handle count.

## Required scenarios

1. Cold start: launch from a stopped state and record time-to-ready.
2. Idle: window open, no playback, five independent 3-minute runs.
3. Audio active: same playback workload for five independent 3-minute runs.
4. Effects active: same audio workload with the same preset/effect configuration.
5. Device switch: switch output device repeatedly and check recovery.
6. Long run: at least 60 minutes, recording memory growth and glitches.
7. Tray/minimized: compare visible window against minimized/tray state once tray
   support is implemented.

Report median and range across the five runs. Keep raw CSV files with the
commit SHA, Windows version, audio device model/driver, sample rate, channel
count and test date.

## Audio correctness gates

- No audible dropouts, repeated blocks, channel swaps or unexpected silence.
- No crash or hang during device removal/reconnect, suspend/resume or default
  device change.
- Capture/render format, channel mask, valid bits and frame alignment are
  recorded; do not assume every endpoint is stereo float.
- Verify loopback/capture flags and silent/discontinuity/timestamp-error
  handling.
- Measure CPU and glitch rate under load, not only memory.

## Hardware-dependent tests

The GitHub Windows runner does not have the user's audio devices or the FxSound
virtual driver. CI can validate compilation and deterministic unit tests only.
Real endpoint tests must be run on a Windows machine with the target devices
and FxSound driver installed. Do not install, update or replace the driver as
part of automated tests.

## Interpretation

Working set and private bytes are different metrics. Report both. A lower
working set alone can reflect paging rather than lower private memory use.
Compare release builds and report the full distribution, not a single best
sample.

## WASAPI render smoke test

On a Windows machine, build the release binary and explicitly run:

```powershell
cargo run --release -p rustysound-app -- --audio-smoke-test
```

This opt-in diagnostic plays a low-level 440 Hz tone for three seconds through
the default shared-mode render endpoint. It checks endpoint activation,
format negotiation, event-driven buffer submission and stream shutdown. It is
not the FxSound virtual-device passthrough, does not capture microphone or
system audio, and does not apply the FxSound DSP. Do not run it where test
audio would be disruptive.
