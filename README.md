# FxSound

FxSound is a digital audio program built for Windows PC's. The background processing, built on a high-fidelity audio engine, acts as a sort of digital soundcard for your system. This means that your signals will have the clean passthrough when FxSound is active. There are active effects for shaping and boosting your sound's volume, timbre, and equalization included on top of this clean processing, allowing you to customize and enhance your sound.

## General Information
* Website: https://www.fxsound.com
* Installer: https://download.fxsound.com/fxsoundlatest
* Source code: https://github.com/fxsound2/fxsound-app
* Issue tracker: https://github.com/fxsound2/fxsound-app/issues
* Forum: https://forum.fxsound.com
* [Donate to FxSound](https://www.paypal.com/donate/?hosted_button_id=JVNQGYXCQ2GPG)

## Documentation

- [Command Line Options](docs/COMMAND_LINE_OPTIONS.md)

## English-only footprint

The English-only change removes **80.45 MB (76.72 MiB, 100%)** of raw, language-specific resources: 80,033,360 bytes of fonts from the installer payload and 416,044 bytes of embedded translations. The figures are measured from the tracked files before the change; the chart shows the uncompressed resource payload, not the final compressed installer or executable size.

```mermaid
xychart-beta
    title "Language-specific resource payload (uncompressed)"
    x-axis ["Before", "After"]
    y-axis "MB" 0 --> 85
    bar [80.45, 0]
```

Runtime RAM and CPU usage have not yet been benchmarked: this change must be built and run on Windows with the FxSound audio driver. Removed font-file sizes are not equivalent to measured RAM savings, and installer compression can change the final download-size reduction.

### RAM benchmark on Windows

Build the before and after versions with the same architecture and configuration, and run them on the same Windows machine with the FxSound driver installed. The baseline build must support the selected language; the optimized build runs in English. Use the same user profile and keep the baseline locale's font files in the baseline executable's working directory, as the older build loads them from there. The result applies to the selected baseline language; use the language you previously used, or repeat the run for other locales. Close FxSound before starting: the script refuses to benchmark if a process with either executable name is already running. It closes the instances it starts after sampling.

```powershell
.\tools\benchmark-ram.ps1 `
  -BeforeExe "C:\bench\before\FxSound.exe" `
  -AfterExe "C:\bench\after\FxSound.exe" `
  -BeforeLanguage "zh-CN"
```

The script alternates three runs per build, warms up for 30 seconds, then samples working set and private bytes once per second for 60 seconds. It reports the median across runs and writes raw measurements to `fxsound-ram-samples.csv` plus a comparison summary to `fxsound-ram-samples.summary.csv`. No RAM improvement is claimed until these measurements are collected.

## Build Instructions
### Prerequisites
* Download and install the [latest version of FxSound](https://download.fxsound.com/fxsoundlatest)
* Install [Visual Studio 2026 (toolset v145)](https://visualstudio.microsoft.com/vs)
* Install [Windows SDK](https://developer.microsoft.com/en-us/windows/downloads/windows-sdk)
* Install [Latest JUCE framework](https://api.juce.com/api/v1/download/juce/latest/windows)

FxSound application requires FxSound Audio Enhancer virtual audio driver. So, to run FxSound application built from source, we need to install FxSound which installs the audio driver.

### Build FxSound from Visual Studio
* Open [fxsound/Project/FxSound.sln](https://github.com/fxsound2/fxsound-app/blob/main/fxsound/Project/FxSound.sln) in Visual Studio
* Build the required configuration and platform and run

### Build after exporting the project from Projucer
FxSound application has three components. 
1. FxSound GUI application which uses JUCE framework
2. Audiopassthru module which is used by the application to interact with the audio devices
3. DfxDsp module which is the DSP for processing audio

Due to the some limitations with Projucer, after exporting the Visual Studio solution from Projucer, few changes have to be made in the solution to build FxSound.
1. Since the audiopassthru and DfxDsp dependency projects cannot be added to the solution when FxSound.sln is exported, open fxsound/Project/FxSound.sln in Visual Studio and add the existing projects audiopassthru/audiopassthru.vcxproj, dsp/DfxDsp.vcxproj.
2. From FxSound_App project, add reference to audiopassthru and DfxDsp.
3. If you run FxSound from Visual Studio, to let the application to use the presets, set the Working Directory to ```$(SolutionDir)..\..\bin\$(PlatformTarget)``` in FxSound_App Project->Properties->Debugging setting.

**Note:** To build x64/x86 FxSound v1.2.16.0 or older, and to build for Windows 7 from v1.2.18.0, use [JUCE 6.1.6](https://github.com/juce-framework/JUCE/releases/tag/6.1.6).

### Build for Windows 7
From v1.2.18.0, the Windows 7 build is built from the same source code with JUCE 6.1.6, using a separate Projucer project.

1. Open ```fxsound/FxSoundWin7.jucer``` in **Projucer 6.1.6**, and set the global JUCE modules path (File->Global Paths) to the JUCE 6.1.6 ```modules``` folder.
2. Save the project (File->Save Project) to export ```fxsound/ProjectWin7/FxSound.sln```.
3. Open ```fxsound/ProjectWin7/FxSound.sln``` in Visual Studio and change the Platform Toolset of FxSound_App to v145.
4. Follow steps 1-3 in the previous section to add audiopassthru.vcxproj and DfxDsp.vcxproj to the solution, add the references from FxSound_App and set the Working Directory.

**Important:** Projucer always exports the shared ```fxsound/JuceLibraryCode``` folder, so exporting FxSoundWin7.jucer overwrites the JUCE 9 versions of ```AppConfig.h```, ```BinaryData.*``` and ```JuceHeader.h```. Before building ```fxsound/Project/FxSound.sln``` again, re-export ```fxsound/FxSound.jucer``` with the latest Projucer, and do not commit the JUCE 6 versions of the ```JuceLibraryCode``` files.

## How to contribute
We welcome anyone who wants to contribute to this project. For more details on how to contribute, follow [this contributing guideline](./CONTRIBUTING.md).

## Acknowledgements
Our special thanks to Advanced Installer for supporting us with Advanced Installer Professional license to build our installer.

[![image](https://github.com/user-attachments/assets/c133fe06-619c-4c17-bce9-f1cf051c5265)](https://www.advancedinstaller.com)

This project uses the [JUCE](https://juce.com) framework, which is licensed under [AGPL v3.0](https://github.com/juce-framework/JUCE/blob/master/LICENSE.md).

Thanks to [Theremino](https://www.theremino.com) for the valuable contributions they do through major feature enhancements in FxSound.

## License
[AGPL v3.0](https://github.com/fxsound2/fxsound-app/blob/main/LICENSE)
