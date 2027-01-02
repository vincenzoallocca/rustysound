# RustySound

FxSound per Windows, riscritto in Rust: stesso motore audio, molta meno RAM, un solo file da meno di 600 KB.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/rustysound/confronto-dark.svg">
  <img alt="Grafico di confronto tra RustySound e FxSound 1.2.16.0: RAM e peso del file. I valori sono nella tabella qui sotto." src="docs/img/rustysound/confronto-light.svg" width="880">
</picture>

| Situazione | FxSound 1.2.16.0 | RustySound | Risparmio |
|---|---:|---:|---:|
| RAM privata, in tray | 15,74 MB | **5,80 MB** | **-63%** |
| RAM privata, finestra aperta | 18,12 MB | **5,82 MB** | **-68%** |
| RAM privata, audio in corso | 18,59 MB | **5,80 MB** | **-69%** |
| Working set, in tray | 28,42 MB | **18,78 MB** | **-34%** |
| Working set, finestra aperta | 33,40 MB | **18,69 MB** | **-44%** |
| Working set, audio in corso | 33,82 MB | **18,78 MB** | **-44%** |
| Eseguibile | 3,66 MB | **0,56 MB** | **-85%** |

> La RAM è quella della v0.2.0. La v0.3.0, ricontrollata una volta in tray, ha la stessa memoria privata (5,7 MB) e un working set più alto, 22,6 MB.
>
> RustySound usa ancora il driver audio virtuale di FxSound, quindi FxSound va installato una volta. Il confronto sul peso riguarda i due eseguibili, non l'installazione completa.

## L'app

![Finestra di RustySound con effetti, equalizzatore a 10 bande e livello di uscita](docs/img/rustysound/window.png)

- **Tutto in una finestra:** 5 effetti, equalizzatore a 10 bande, i 13 preset originali di FxSound, uscita audio e livello.
- **Slider comodi:** un clic salta al punto, la rotella regola, il doppio clic torna a zero.
- **Provare senza perdere nulla:** Reset si annulla e, finché l'app è aperta, "Custom" conserva il tuo mix mentre provi i preset.
- **I tuoi preset:** Save salva il suono di adesso con un nome. Il formato è lo stesso di FxSound (`.fac`) e al primo avvio RustySound copia quelli che avevi creato lì.
- **Windows si sistema da solo:** mentre è attivo prende il posto dell'uscita predefinita; quando lo fermi o lo chiudi, la restituisce. Se in Windows scegli altre casse, ci va anche lui. Riconosce le tue cuffie anche dopo averle riassociate. I tasti del volume funzionano come sempre.
- **Scorciatoie ovunque:** effetti, finestra, preset e uscita, anche con la finestra chiusa.
- **Ti dice cosa non va:** avvisa se Windows manda l'audio altrove o se il volume distorce, e indica come rimediare.
- **Resta in disparte:** ridotta a icona va nella tray e continua a lavorare.
- **Accessibile:** si usa da tastiera, comunica i valori agli screen reader e rispetta il contrasto elevato di Windows.

## I preset originali

Sono gli stessi 13 di FxSound, con effetti, guadagni e frequenze presi dai suoi file `.fac`: General, Movies, TV, Transcription, Music, Voice, Volume Boost, Gaming, Classic Processing, Light Processing, Bass Boost, Streaming Video e Default.

Caricati con il codice originale di FxSound o con RustySound, danno la stessa uscita bit per bit (stereo a 48 kHz).

## Avvio rapido

Il codice di RustySound è nel branch [`rust-edition`](https://github.com/vincenzoallocca/rustysound/tree/rust-edition); `main` contiene l'app FxSound originale in C++.

Servono Windows 10 o 11 a 64 bit e [FxSound installato](https://download.fxsound.com/fxsoundlatest), per il suo driver. Poi scarica l'eseguibile dall'[ultima release](https://github.com/vincenzoallocca/rustysound/releases/latest): non richiede installazione.

1. Chiudi FxSound e toglilo dall'avvio automatico: le due app non devono elaborare l'audio insieme.
2. Apri RustySound: comincia da solo, sulle casse o cuffie che stavi usando.

Se RustySound viene interrotto di colpo, per esempio da Gestione attività, Windows resta su **FxSound Speakers** e non senti nulla: riaprilo, oppure scegli la tua uscita in Windows.

Per averlo a ogni avvio, metti nella cartella `shell:startup` un collegamento a `RustySound.exe --tray`: parte nell'area di notifica, senza aprire la finestra.

### Scorciatoie

| Tasti | Cosa fa |
|---|---|
| Ctrl+Alt+F | accende o spegne gli effetti |
| Ctrl+Alt+R | apre o nasconde la finestra |
| Ctrl+Alt+Pag giù / Pag su | preset successivo o precedente |
| Ctrl+Alt+U | passa all'uscita audio successiva |

Si spengono dal menu dell'icona nell'area di notifica, che apre anche la cartella dei preset: per importarne uno copia lì il file `.fac` e premi Refresh.

Per compilarlo da te servono Rust e i Visual Studio Build Tools con C++:

```powershell
git clone -b rust-edition https://github.com/vincenzoallocca/rustysound.git
cd rustysound
cargo build --workspace --release
.\target\release\rustysound-app.exe
```

## Cosa è cambiato

| | FxSound | RustySound |
|---|---|---|
| Interfaccia | JUCE | Win32 nativa |
| Motore degli effetti | DfxDsp (C++) | lo stesso DfxDsp |
| Driver virtuale | FxSound Audio Enhancer | lo stesso driver |
| Motori surround | sempre caricati | solo se l'uscita ha quei canali |
| Equalizzatore | da 5 a 31 bande | 10 bande |
| Preset personali | sì | sì, stesso formato |
| Scorciatoie | modificabili | fisse |
| Spettro | sì | non ancora |

L'ultima ottimizzazione, rispetto alla versione Rust precedente:

| | Prima | Ora | |
|---|---:|---:|---:|
| RAM privata | 12,94 MB | **5,76 MB** | **-55%** |
| Working set | 22,91 MB | **18,69 MB** | **-18%** |
| Comparsa della finestra | 224 ms | **149 ms** | **-33%** |

Il suono non cambia: rispetto alla versione Rust precedente, l'uscita del DSP è identica bit per bit su 8 formati (da 1 a 8 canali, da 44,1 a 192 kHz) e 3 preset.

## Come sono stati misurati

- **Macchina:** Intel Core i5-8400, 8 GB di RAM, Windows 11 x64, uscita stereo a 48 kHz, 26 dicembre 2026.
- **Metodo:** 3 giri alternati tra le due app, mediana. 1 MB = 1.048.576 byte.
- **Audio in corso:** un tono di prova verso FxSound Speakers, con gli effetti attivi in entrambe le app ma con preset diversi.
- **CPU:** molto bassa in entrambe e troppo variabile per dichiarare un vincitore.
- **Versioni:** il peso è della v0.3.1. La RAM della tabella è stata misurata poco prima della v0.2.0; ricontrollata sulla v0.2.0 a finestra aperta, resta tra 5,8 e 5,9 MB.
- **Dati grezzi:** [docs/benchmarks](docs/benchmarks/2026-12-26-fxsound-vs-rustysound.csv).

## Documentazione

- [Stato del progetto](https://github.com/vincenzoallocca/rustysound/blob/rust-edition/docs/IMPLEMENTATION_STATUS.md)
- [Compilare RustySound](https://github.com/vincenzoallocca/rustysound/blob/rust-edition/docs/BUILDING_WINDOWS.md)
- [Compilare FxSound originale (C++)](docs/BUILDING_FXSOUND.md)
- [Opzioni da riga di comando di FxSound](docs/COMMAND_LINE_OPTIONS.md)
- [FxSound solo in inglese: risorse rimosse e test della RAM](docs/ENGLISH_ONLY_FOOTPRINT.md)
- [Come contribuire](CONTRIBUTING.md)

## Basato su FxSound

RustySound è un fork non ufficiale di [FxSound](https://github.com/fxsound2/fxsound-app). Per l'app originale: [sito](https://www.fxsound.com), [forum](https://forum.fxsound.com), [segnalazioni](https://github.com/fxsound2/fxsound-app/issues) e [donazioni](https://www.paypal.com/donate/?hosted_button_id=JVNQGYXCQ2GPG).

Ringraziamenti del progetto originale:

Our special thanks to Advanced Installer for supporting us with Advanced Installer Professional license to build our installer.

[![image](https://github.com/user-attachments/assets/c133fe06-619c-4c17-bce9-f1cf051c5265)](https://www.advancedinstaller.com)

This project uses the [JUCE](https://juce.com) framework, which is licensed under [AGPL v3.0](https://github.com/juce-framework/JUCE/blob/master/LICENSE.md).

Thanks to [Theremino](https://www.theremino.com) for the valuable contributions they do through major feature enhancements in FxSound.

## Licenza

[AGPL v3.0](LICENSE)
