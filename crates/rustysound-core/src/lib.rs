//! Shared, platform-independent application state and configuration types.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PROJECT_NAME: &str = "RustySound";
pub const EQ_BANDS: usize = 10;

/// DfxDsp's own band centers, used by settings saved before presets carried theirs.
const ENGINE_EQ_HZ: [f32; EQ_BANDS] = [
    62.5, 115.734, 214.311, 396.85, 734.867, 1360.79, 2519.84, 4666.12, 8640.48, 16000.0,
];

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FxEffectValues {
    /// Clarity / Fidelity (0.0..=10.0).
    pub clarity: f32,
    /// Ambience (0.0..=10.0).
    pub ambience: f32,
    /// Surround Sound (0.0..=10.0).
    pub surround: f32,
    /// Dynamic Boost (0.0..=10.0).
    pub dynamic_boost: f32,
    /// Hyper Bass Boost (0.0..=10.0).
    pub bass_boost: f32,
}

impl FxEffectValues {
    pub const ZERO: Self = Self {
        clarity: 0.0,
        ambience: 0.0,
        surround: 0.0,
        dynamic_boost: 0.0,
        bass_boost: 0.0,
    };

    pub fn as_array(self) -> [f32; 5] {
        [
            self.clarity,
            self.ambience,
            self.surround,
            self.dynamic_boost,
            self.bass_boost,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectSettings {
    pub enabled: bool,
    pub master_gain_db: f32,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            master_gain_db: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub effects: EffectSettings,
    pub fx: FxEffectValues,
    pub equalizer_hz: [f32; EQ_BANDS],
    pub equalizer_db: [f32; EQ_BANDS],
    pub selected_preset: String,
    pub output_device_id: Option<String>,
    pub output_device_name: Option<String>,
    pub auto_start: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            effects: EffectSettings::default(),
            fx: FxEffectValues::ZERO,
            equalizer_hz: BUILT_IN_PRESETS[BUILT_IN_PRESETS.len() - 1].equalizer_hz,
            equalizer_db: [0.0; EQ_BANDS],
            selected_preset: "Default".to_owned(),
            output_device_id: None,
            output_device_name: None,
            auto_start: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltInPreset {
    pub name: &'static str,
    pub fx: FxEffectValues,
    pub equalizer_hz: [f32; EQ_BANDS],
    pub equalizer_db: [f32; EQ_BANDS],
}

/// `effects` are the 0..=127 steps stored in the .fac files, in [`FxEffectValues`] order.
const fn preset(
    name: &'static str,
    effects: [u8; 5],
    equalizer_hz: [f32; EQ_BANDS],
    equalizer_db: [f32; EQ_BANDS],
) -> BuiltInPreset {
    const fn knob(step: u8) -> f32 {
        step as f32 / 127.0 * 10.0
    }
    BuiltInPreset {
        name,
        fx: FxEffectValues {
            clarity: knob(effects[0]),
            ambience: knob(effects[1]),
            surround: knob(effects[2]),
            dynamic_boost: knob(effects[3]),
            bass_boost: knob(effects[4]),
        },
        equalizer_hz,
        equalizer_db,
    }
}

/// FxSound's factory presets, unchanged and in the order FxSound lists them
/// (`Installer/Resources/Factsoft`). Like there, they leave the master gain alone.
#[rustfmt::skip]
pub const BUILT_IN_PRESETS: [BuiltInPreset; 13] = [
    // 1.fac
    preset(
        "General",
        [50, 0, 20, 60, 60],
        [62.5, 115.0, 250.0, 450.0, 630.0, 1250.0, 2700.0, 5300.0, 7500.0, 13000.0],
        [0.0, 0.0, 1.0, 2.0, 0.0, -1.0, 0.0, -1.0, -2.0, 0.0],
    ),
    // 10.fac
    preset(
        "Movies",
        [60, 0, 50, 85, 35],
        [62.5, 115.734, 250.0, 396.85, 734.867, 1360.79, 2519.84, 5350.0, 8640.48, 13800.0],
        [0.0, 0.0, 2.0, 0.0, 2.0, 2.0, 1.0, -1.0, 0.0, 2.0],
    ),
    // 11.fac
    preset(
        "TV",
        [50, 20, 50, 60, 45],
        [62.5, 115.734, 250.0, 396.85, 734.867, 1360.79, 2519.84, 5350.0, 8640.48, 13800.0],
        [0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, -1.0, -1.0, 2.0],
    ),
    // 12.fac
    preset(
        "Transcription",
        [100, 0, 0, 115, 75],
        [62.5, 86.0, 250.0, 293.0, 615.0, 1320.0, 3430.0, 4630.0, 6360.0, 11770.0],
        [0.0, -12.0, 7.0, 2.0, -1.0, 7.0, 0.0, 10.0, 3.0, -12.0],
    ),
    // 2.fac
    preset(
        "Music",
        [50, 35, 35, 20, 60],
        [62.5, 110.0, 250.0, 370.0, 650.0, 1200.0, 2130.0, 4550.0, 6850.0, 16000.0],
        [0.0, 2.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 2.0],
    ),
    // 3.fac
    preset(
        "Voice",
        [72, 0, 0, 95, 0],
        [62.5, 115.734, 214.311, 396.85, 734.867, 1360.79, 3430.8, 5250.0, 6300.0, 11770.0],
        [0.0, -4.0, -2.0, 2.0, 4.0, 5.0, 3.0, 3.0, 5.0, -11.0],
    ),
    // 4.fac
    preset(
        "Volume Boost",
        [32, 0, 20, 103, 35],
        [62.5, 101.0, 240.0, 396.85, 734.867, 1360.79, 2519.84, 4670.0, 11760.0, 16000.0],
        [0.0, 3.0, 2.0, 2.0, 0.0, 0.0, 1.0, 1.0, 2.0, 2.0],
    ),
    // 5.fac
    preset(
        "Gaming",
        [35, 0, 0, 85, 35],
        [62.5, 128.75, 238.311, 444.0, 805.0, 1360.79, 2519.84, 4400.12, 7930.48, 12570.0],
        [0.0, 0.0, 2.0, 2.0, 2.0, 0.0, -1.0, -1.0, 2.0, 2.0],
    ),
    // 6.fac
    preset(
        "Classic Processing",
        [60, 60, 35, 60, 70],
        [62.5, 115.734, 214.311, 396.85, 734.867, 1360.79, 2519.84, 4666.12, 8640.48, 13500.0],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    // 7.fac
    preset(
        "Light Processing",
        [25, 35, 0, 5, 20],
        [62.5, 115.734, 214.311, 396.85, 734.867, 1360.79, 2519.84, 4666.12, 8640.48, 13600.0],
        [0.0, -1.0, 1.0, 1.0, -1.0, -1.0, -2.0, -1.0, -1.0, 1.0],
    ),
    // 8.fac
    preset(
        "Bass Boost",
        [30, 35, 35, 20, 75],
        [62.5, 98.0, 158.3, 345.0, 541.867, 1170.0, 2519.84, 4666.12, 8640.48, 14650.0],
        [0.0, 3.0, 3.0, 2.0, 1.0, -1.0, -1.0, -1.0, -1.0, 0.0],
    ),
    // 9.fac
    preset(
        "Streaming Video",
        [35, 0, 35, 54, 35],
        [62.5, 115.734, 214.311, 396.85, 734.867, 1360.79, 2519.84, 5350.0, 8640.48, 13800.0],
        [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, -1.0, 0.0, 2.0],
    ),
    // Default.fac
    preset(
        "Default",
        [0, 0, 0, 0, 0],
        [62.5, 121.5, 225.0, 416.5, 770.5, 1425.0, 2645.0, 4895.0, 9060.0, 13885.0],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
];

impl AppSettings {
    pub fn apply_preset(&mut self, name: &str) -> bool {
        let Some(preset) = BUILT_IN_PRESETS.iter().find(|preset| preset.name == name) else {
            return false;
        };
        self.fx = preset.fx;
        self.equalizer_hz = preset.equalizer_hz;
        self.equalizer_db = preset.equalizer_db;
        self.selected_preset = preset.name.to_owned();
        true
    }

    /// Compact, dependency-free INI representation for durable user settings.
    pub fn to_ini(&self) -> String {
        let mut output = format!(
            "[general]\nenabled={}\nmaster_gain_db={}\nselected_preset={}\nauto_start={}\n\n[fx]\nclarity={}\nambience={}\nsurround={}\ndynamic_boost={}\nbass_boost={}\n\n[eq]\n",
            self.effects.enabled,
            self.effects.master_gain_db,
            self.selected_preset.replace(['\n', '\r', '='], ""),
            self.auto_start,
            self.fx.clarity,
            self.fx.ambience,
            self.fx.surround,
            self.fx.dynamic_boost,
            self.fx.bass_boost,
        );
        for (index, gain) in self.equalizer_db.iter().enumerate() {
            output.push_str(&format!("band{}={}\n", index + 1, gain));
        }
        for (index, frequency) in self.equalizer_hz.iter().enumerate() {
            output.push_str(&format!("freq{}={}\n", index + 1, frequency));
        }
        output.push_str("\n[audio]\n");
        if let Some(id) = &self.output_device_id {
            output.push_str(&format!(
                "output_device_id={}\n",
                id.replace(['\n', '\r'], "")
            ));
        }
        if let Some(name) = &self.output_device_name {
            output.push_str(&format!(
                "output_device_name={}\n",
                name.replace(['\n', '\r'], "")
            ));
        }
        output
    }

    pub fn from_ini(input: &str) -> Self {
        let mut settings = Self {
            equalizer_hz: ENGINE_EQ_HZ,
            ..Self::default()
        };
        let mut section = "";

        for line in input.lines().map(str::trim) {
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = &line[1..line.len() - 1];
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();

            match (section, key) {
                ("general", "enabled") => {
                    if let Ok(parsed) = value.parse::<bool>() {
                        settings.effects.enabled = parsed;
                    }
                }
                ("general", "auto_start") => {
                    if let Ok(parsed) = value.parse::<bool>() {
                        settings.auto_start = parsed;
                    }
                }
                ("general", "master_gain_db") => {
                    if let Ok(parsed) = value.parse::<f32>() {
                        if parsed.is_finite() && (-24.0..=12.0).contains(&parsed) {
                            settings.effects.master_gain_db = parsed;
                        }
                    }
                }
                ("general", "selected_preset") => {
                    if !value.is_empty() {
                        settings.selected_preset = value.to_owned();
                    }
                }
                ("fx", "clarity") => {
                    parse_effect_value(value, &mut settings.fx.clarity);
                }
                ("fx", "ambience") => {
                    parse_effect_value(value, &mut settings.fx.ambience);
                }
                ("fx", "surround") => {
                    parse_effect_value(value, &mut settings.fx.surround);
                }
                ("fx", "dynamic_boost") => {
                    parse_effect_value(value, &mut settings.fx.dynamic_boost);
                }
                ("fx", "bass_boost") => {
                    parse_effect_value(value, &mut settings.fx.bass_boost);
                }
                ("audio", "output_device_id") => {
                    if !value.is_empty() {
                        settings.output_device_id = Some(value.to_owned());
                    }
                }
                ("audio", "output_device_name") => {
                    if !value.is_empty() {
                        settings.output_device_name = Some(value.to_owned());
                    }
                }
                ("eq", _) if key.starts_with("band") => {
                    if let Ok(index) = key[4..].parse::<usize>() {
                        if (1..=EQ_BANDS).contains(&index) {
                            if let Ok(parsed) = value.parse::<f32>() {
                                if parsed.is_finite() && (-12.0..=12.0).contains(&parsed) {
                                    settings.equalizer_db[index - 1] = parsed;
                                }
                            }
                        }
                    }
                }
                ("eq", _) if key.starts_with("freq") => {
                    if let (Ok(index), Ok(parsed)) =
                        (key[4..].parse::<usize>(), value.parse::<f32>())
                    {
                        if (1..=EQ_BANDS).contains(&index) && (20.0..=20_000.0).contains(&parsed) {
                            settings.equalizer_hz[index - 1] = parsed;
                        }
                    }
                }
                _ => {}
            }
        }

        // Version 0.1 had its own presets: "Flat" is now "Default", and a mix saved
        // under a name that has other values today is kept as the user's own.
        let changed = BUILT_IN_PRESETS.iter().any(|preset| {
            preset.name == settings.selected_preset
                && (preset.fx != settings.fx || preset.equalizer_db != settings.equalizer_db)
        });
        if changed {
            settings.selected_preset = "Custom".to_owned();
        } else if settings.selected_preset == "Flat" {
            settings.apply_preset("Default");
        }
        settings
    }
}

fn parse_effect_value(value: &str, target: &mut f32) {
    if let Ok(parsed) = value.parse::<f32>() {
        if parsed.is_finite() && (0.0..=10.0).contains(&parsed) {
            *target = parsed;
        }
    }
}

#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_path() -> Option<PathBuf> {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return Some(
                PathBuf::from(app_data)
                    .join("RustySound")
                    .join("settings.ini"),
            );
        }
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("rustysound")
                .join("settings.ini")
        })
    }

    pub fn load(&self) -> io::Result<AppSettings> {
        match fs::read_to_string(&self.path) {
            Ok(contents) => Ok(AppSettings::from_ini(&contents)),
            // First start: begin with "General", like FxSound.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut settings = AppSettings::default();
                settings.apply_preset(BUILT_IN_PRESETS[0].name);
                Ok(settings)
            }
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, settings: &AppSettings) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary_path = self.path.with_extension("ini.tmp");
        fs::write(&temporary_path, settings.to_ini())?;
        // Replaces the old file in one step, so a crash never leaves no settings.
        fs::rename(temporary_path, &self.path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_effect_settings_are_neutral() {
        let settings = EffectSettings::default();
        assert!(settings.enabled);
        assert_eq!(settings.master_gain_db, 0.0);
    }

    #[test]
    fn settings_round_trip_through_ini() {
        let mut settings = AppSettings::default();
        settings.effects.enabled = false;
        settings.effects.master_gain_db = -3.0;
        settings.equalizer_db[4] = 2.5;
        settings.selected_preset = "Custom".to_owned();

        let decoded = AppSettings::from_ini(&settings.to_ini());
        assert_eq!(decoded, settings);
    }

    #[test]
    fn built_in_presets_apply_known_values() {
        let mut settings = AppSettings::default();
        assert!(settings.apply_preset("Bass Boost"));
        assert_eq!(settings.selected_preset, "Bass Boost");
        assert_eq!(settings.equalizer_db[1], 3.0);
        assert!(!settings.apply_preset("not a preset"));
        assert_eq!(AppSettings::from_ini(&settings.to_ini()), settings);
    }

    #[test]
    fn built_in_presets_match_the_original_fac_files() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Installer/Resources/Factsoft");
        let mut files = 0;
        for entry in fs::read_dir(folder).unwrap() {
            let text = fs::read_to_string(entry.unwrap().path()).unwrap();
            let values = |label: &str| -> Vec<f32> {
                text.lines()
                    .filter_map(|line| line.split_once(':'))
                    .filter(|(_, name)| name.trim().starts_with(label))
                    .map(|(value, _)| value.trim().parse().unwrap())
                    .collect()
            };
            let name = text.lines().nth(2).unwrap().trim();
            let preset = BUILT_IN_PRESETS.iter().find(|preset| preset.name == name);
            let preset = preset.unwrap_or_else(|| panic!("{name} is missing"));
            let main = values("Main");
            let effects = [0, 3, 1, 4, 5].map(|index| main[index] / 127.0 * 10.0);
            assert_eq!(preset.fx.as_array(), effects, "{name}");
            assert_eq!(values("CF"), preset.equalizer_hz, "{name}");
            assert_eq!(values("Boost/Cut"), preset.equalizer_db, "{name}");
            files += 1;
        }
        assert_eq!(files, BUILT_IN_PRESETS.len());
    }

    #[test]
    fn settings_from_version_0_1_keep_their_sound() {
        let old = AppSettings::from_ini("[general]\nselected_preset=Bass Boost\n[eq]\nband1=5\n");
        assert_eq!(old.selected_preset, "Custom");
        assert_eq!(old.equalizer_db[0], 5.0);
        assert_eq!(old.equalizer_hz, ENGINE_EQ_HZ);
        let flat = AppSettings::from_ini("[general]\nselected_preset=Flat\n");
        assert_eq!(flat, AppSettings::default());
    }

    #[test]
    fn settings_store_saves_and_loads_a_file() {
        let path = std::env::temp_dir().join(format!(
            "rustysound-settings-test-{}.ini",
            std::process::id()
        ));
        let store = SettingsStore::new(&path);
        let mut settings = AppSettings::default();
        settings.effects.master_gain_db = -2.0;
        settings.equalizer_db[3] = 4.0;
        settings.selected_preset = "Custom".to_owned();

        store.save(&settings).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded, settings);

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn parser_rejects_out_of_range_values() {
        let settings = AppSettings::from_ini(
            "[general]\nmaster_gain_db=99\n[fx]\nclarity=15\nbass_boost=4.5\n[eq]\nband1=50\nband2=2.5\n",
        );
        assert_eq!(settings.effects.master_gain_db, 0.0);
        assert_eq!(settings.fx.clarity, 0.0);
        assert_eq!(settings.fx.bass_boost, 4.5);
        assert_eq!(settings.equalizer_db[0], 0.0);
        assert_eq!(settings.equalizer_db[1], 2.5);
    }

    #[test]
    fn settings_round_trip_fx_and_audio_device() {
        let settings = AppSettings {
            fx: FxEffectValues {
                clarity: 3.5,
                ambience: 1.0,
                surround: 2.0,
                dynamic_boost: 4.5,
                bass_boost: 6.0,
            },
            selected_preset: "Custom".to_owned(),
            output_device_id: Some("{0.0.0.00000000}.{abc-123}".to_owned()),
            output_device_name: Some("Speakers (Test)".to_owned()),
            auto_start: false,
            ..Default::default()
        };

        let decoded = AppSettings::from_ini(&settings.to_ini());
        assert_eq!(decoded, settings);
    }
}
