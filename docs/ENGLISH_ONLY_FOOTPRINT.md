# English-only footprint

The English-only change removes **80.45 MB (76.72 MiB, 100%)** of raw, language-specific resources: 80,033,360 bytes of fonts from the installer payload and 416,044 bytes of embedded translations. The figures are measured from the tracked files before the change; the chart shows the uncompressed resource payload, not the final compressed installer or executable size.

```mermaid
xychart-beta
    title "Language-specific resource payload (uncompressed)"
    x-axis ["Before", "After"]
    y-axis "MB" 0 --> 85
    bar [80.45, 0]
```

Runtime RAM and CPU usage have not yet been benchmarked: this change must be built and run on Windows with the FxSound audio driver. Removed font-file sizes are not equivalent to measured RAM savings, and installer compression can change the final download-size reduction.

## RAM benchmark on Windows

Build the before and after versions with the same architecture and configuration, and run them on the same Windows machine with the FxSound driver installed. The baseline build must support the selected language; the optimized build runs in English. Use the same user profile and keep the baseline locale's font files in the baseline executable's working directory, as the older build loads them from there. The result applies to the selected baseline language; use the language you previously used, or repeat the run for other locales. Close FxSound before starting: the script refuses to benchmark if a process with either executable name is already running. It closes the instances it starts after sampling.

```powershell
.\tools\benchmark-ram.ps1 `
  -BeforeExe "C:\bench\before\FxSound.exe" `
  -AfterExe "C:\bench\after\FxSound.exe" `
  -BeforeLanguage "zh-CN"
```

The script alternates three runs per build, warms up for 30 seconds, then samples working set and private bytes once per second for 60 seconds. It reports the median across runs and writes raw measurements to `fxsound-ram-samples.csv` plus a comparison summary to `fxsound-ram-samples.summary.csv`. No RAM improvement is claimed until these measurements are collected.
