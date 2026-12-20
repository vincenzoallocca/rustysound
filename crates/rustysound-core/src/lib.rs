//! Shared, platform-independent application state and configuration types.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PROJECT_NAME: &str = "RustySound";
pub const EQ_BANDS: usize = 10;

/// Labels matching FxSound's default 10-band graphic EQ center frequencies.
pub const EQ_BAND_LABELS: [&str; EQ_BANDS] = [
    "63 Hz", "116 Hz", "214 Hz", "397 Hz", "735 Hz", "1.4 kHz", "2.5 kHz", "4.7 kHz", "8.6 kHz",
    "16 kHz",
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
            equalizer_db: [0.0; EQ_BANDS],
            selected_preset: "Flat".to_owned(),
            output_device_id: None,
            output_device_name: None,
            auto_start: true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltInPreset {
    pub name: &'static str,
    pub preamp_db: f32,
    pub fx: FxEffectValues,
    pub equalizer_db: [f32; EQ_BANDS],
}

pub const BUILT_IN_PRESETS: [BuiltInPreset; 5] = [
    BuiltInPreset {
        name: "Flat",
        preamp_db: 0.0,
        fx: FxEffectValues::ZERO,
        equalizer_db: [0.0; EQ_BANDS],
    },
    BuiltInPreset {
        name: "Bass Boost",
        preamp_db: -2.0,
        fx: FxEffectValues {
            clarity: 2.0,
            ambience: 0.0,
            surround: 1.0,
            dynamic_boost: 3.0,
            bass_boost: 6.0,
        },
        equalizer_db: [5.0, 4.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    BuiltInPreset {
        name: "Vocal",
        preamp_db: -1.0,
        fx: FxEffectValues {
            clarity: 5.0,
            ambience: 1.0,
            surround: 0.0,
            dynamic_boost: 3.0,
            bass_boost: 0.0,
        },
        equalizer_db: [-2.0, -1.0, 0.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0],
    },
    BuiltInPreset {
        name: "Treble",
        preamp_db: -1.0,
        fx: FxEffectValues {
            clarity: 6.0,
            ambience: 2.0,
            surround: 1.0,
            dynamic_boost: 2.0,
            bass_boost: 0.0,
        },
        equalizer_db: [0.0, 0.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 4.0],
    },
    BuiltInPreset {
        name: "Rock",
        preamp_db: -2.0,
        fx: FxEffectValues {
            clarity: 4.0,
            ambience: 1.5,
            surround: 2.0,
            dynamic_boost: 4.0,
            bass_boost: 3.5,
        },
        equalizer_db: [4.0, 3.0, 1.0, -1.0, -2.0, 0.0, 2.0, 3.0, 3.0, 2.0],
    },
];

impl AppSettings {
    pub fn apply_preset(&mut self, name: &str) -> bool {
        let Some(preset) = BUILT_IN_PRESETS.iter().find(|preset| preset.name == name) else {
            return false;
        };
        self.effects.master_gain_db = preset.preamp_db;
        self.fx = preset.fx;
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
        let mut settings = Self::default();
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
                _ => {}
            }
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
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(AppSettings::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, settings: &AppSettings) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary_path = self.path.with_extension("ini.tmp");
        fs::write(&temporary_path, settings.to_ini())?;
        if self.path.exists() {
            fs::remove_file(&self.path)?;
        }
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
        assert_eq!(settings.equalizer_db[0], 5.0);
        assert!(!settings.apply_preset("not a preset"));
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
            output_device_id: Some("{0.0.0.00000000}.{abc-123}".to_owned()),
            output_device_name: Some("Speakers (Test)".to_owned()),
            auto_start: false,
            ..Default::default()
        };

        let decoded = AppSettings::from_ini(&settings.to_ini());
        assert_eq!(decoded, settings);
    }
}
