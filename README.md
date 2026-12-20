# FxSound

FxSound is a digital audio program built for Windows PC's. The background processing, built on a high-fidelity audio engine, acts as a sort of digital soundcard for your system. This means that your signals will have the clean passthrough when FxSound is active. There are active effects for shaping and boosting your sound's volume, timbre, and equalization included on top of this clean processing, allowing you to customize and enhance your sound.

## RustySound (`rust-edition`) — Confronto con FxSound 1.2.16.0

Questa branch contiene la migrazione Windows x64 in Rust (`rustysound-app.exe`): interfaccia nativa Win32 (senza JUCE) + motore live WASAPI loopback + collegamento al DSP C++ originale `DfxDsp` di FxSound.

### Benchmark locale

Misurato sulla stessa macchina Windows x64 (3 avvii per ciascuna app, mediana, finestra aperta e motore audio attivo, confronto tra `C:\Program Files\FxSound LLC\FxSound\FxSound.exe` **v1.2.16.0** e `target\release\rustysound-app.exe`):

| Metrica | FxSound 1.2.16.0 | RustySound | Differenza |
|---|---:|---:|---:|
| **Eseguibile su disco** | 3.66 MB (3 747.5 KB) | **0.48 MB (496.5 KB)** | **−3.18 MB (−86.8%, ~7.5× più piccolo)** |
| **Cartella installata** | 91.23 MB* | ~0.5 MB (solo exe) | −90.7 MB |
| **Avvio finestra (mediana, a caldo)** | 93 ms | **79 ms** | **−14 ms (−15.1%, ~1.18× più veloce)** |
| **Avvio finestra (1° run osservato)** | 240 ms | **93 ms** | −147 ms (~2.6× più veloce) |
| **RAM — Working Set (mediana)** | 28.21 MB | **23.02 MB** | **−5.19 MB (−18.4%)** |
| **RAM — Private Bytes (mediana)** | 15.64 MB | **12.96 MB** | **−2.68 MB (−17.1%)** |
| **Thread** | 12 | **5** | **−7 (−58.3%)** |
| **Handle** | 326 | **239** | **−87 (−26.7%)** |
| **CPU idle (su 3 s, mediana)** | 0% | 0% | pari (picchi minimi 0.09–0.17%) |

*\*I 91.23 MB della cartella di FxSound includono soprattutto font multilingua (~80 MB), `fxmcp.exe` (6.4 MB), `updater.exe` (1.6 MB) e `fxdiag.exe`.*

```mermaid
xychart-beta
    title "Memoria e dimensione eseguibile (MB, più basso è meglio)"
    x-axis ["Exe Fx", "Exe Rust", "Working Set Fx", "Working Set Rust", "Private Fx", "Private Rust"]
    y-axis "MB" 0 --> 32
    bar [3.66, 0.48, 28.21, 23.02, 15.64, 12.96]
```

```mermaid
xychart-beta
    title "Avvio finestra — mediana a caldo e 1° avvio (ms, più basso è meglio)"
    x-axis ["Mediana Fx", "Mediana Rust", "1° avvio Fx", "1° avvio Rust"]
    y-axis "ms" 0 --> 260
    bar [93, 79, 240, 93]
```

```mermaid
xychart-beta
    title "Thread e Handle (più basso è meglio)"
    x-axis ["Thread Fx", "Thread Rust", "Handle Fx", "Handle Rust"]
    y-axis "Conteggio" 0 --> 350
    bar [12, 5, 326, 239]
```

> **Nota metodologica:** misure ottenute su 3 avvii brevi in idle/finestra aperta. Il grosso della RAM residua di RustySound deriva dal motore C++ originale `DfxDsp`, linkato per mantenere la stessa resa sonora di FxSound. Non sono ancora stati eseguiti test di lunga durata (2+ ore) né benchmark con riproduzione continua identica secondo il protocollo completo in [docs/RUST_EDITION_PLAN.md](docs/RUST_EDITION_PLAN.md).

### Avvio rapido (Rust Edition)

```powershell
cargo build --workspace --release
.\target\release\rustysound-app.exe
```

Opzioni utili: `--no-autostart`, `--headless`, `--dsp-self-test`, `--original-dsp-self-test`, `--audio-smoke-test`. Dettagli in [docs/IMPLEMENTATION_STATUS.md](docs/IMPLEMENTATION_STATUS.md) e [docs/BUILDING_WINDOWS.md](docs/BUILDING_WINDOWS.md).

## General Information
* Website: https://www.fxsound.com
* Installer: https://download.fxsound.com/fxsoundlatest
* Source code: https://github.com/fxsound2/fxsound-app
* Issue tracker: https://github.com/fxsound2/fxsound-app/issues
* Forum: https://forum.fxsound.com
* [Donate to FxSound](https://www.paypal.com/donate/?hosted_button_id=JVNQGYXCQ2GPG)

## Documentation

- [Command Line Options](docs/COMMAND_LINE_OPTIONS.md)
  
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
