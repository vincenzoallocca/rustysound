# Baseline — pending Windows measurements

No RAM, CPU, startup, or audio-dropout measurements have been taken in this
environment. Do not infer performance from source size or language choice.

Baseline must be collected on Windows 10/11 x64 using the same machine,
driver, output device, sample rate, buffer size, and FxSound settings for both
the upstream reference and RustySound builds.

Record five or more runs and report medians for Private Bytes, Working Set,
Private Working Set, CPU, threads, handles, startup time, and audio glitches.
Scenarios are defined in [RUST_EDITION_PLAN.md](RUST_EDITION_PLAN.md).
