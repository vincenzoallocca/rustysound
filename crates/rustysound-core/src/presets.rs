//! The user's own presets: one `.fac` file each, the format FxSound reads and writes.

use crate::{AppSettings, FxEffectValues, Preset, BUILT_IN_PRESETS, EQ_BANDS};
use std::borrow::Cow;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const MAX_PRESET_NAME: usize = 64;

/// `%APPDATA%\RustySound\Presets`. The first time it is created, the presets the user
/// made in FxSound are copied into it; FxSound's own folder is only read.
pub fn user_presets_folder() -> Option<PathBuf> {
    let app_data = PathBuf::from(std::env::var_os("APPDATA")?);
    let folder = app_data.join("RustySound").join("Presets");
    if !folder.exists() {
        fs::create_dir_all(&folder).ok()?;
        for path in fac_files(&app_data.join("FxSound").join("Presets")) {
            if let Some(name) = path.file_name() {
                let _ = fs::copy(&path, folder.join(name));
            }
        }
    }
    Some(folder)
}

fn fac_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("fac"))
        })
        .collect()
}

/// Every readable preset in the folder, by name. Files named like a built-in are left out,
/// because presets are told apart by name.
pub fn load_user_presets(folder: &Path) -> Vec<Preset> {
    let mut presets: Vec<Preset> = fac_files(folder)
        .iter()
        .filter_map(|path| {
            let name = path.file_stem()?.to_str()?;
            let text = fs::read(path).ok()?;
            Preset::from_fac(name, &String::from_utf8_lossy(&text))
        })
        .filter(|preset| !is_reserved_preset_name(&preset.name))
        .collect();
    presets.sort_by_key(|preset| preset.name.to_lowercase());
    presets
}

pub fn save_user_preset(folder: &Path, preset: &Preset) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("{}.fac", preset.name));
    let temporary_path = folder.join(format!("{}.tmp", preset.name));
    fs::write(&temporary_path, preset.to_fac())?;
    // Replaces the old file in one step, so a crash never leaves half a preset.
    fs::rename(temporary_path, path)
}

pub fn delete_user_preset(folder: &Path, name: &str) -> io::Result<()> {
    fs::remove_file(folder.join(format!("{name}.fac")))
}

/// What FxSound does to a typed name, plus the endings Windows drops from file names.
pub fn clean_preset_name(typed: &str) -> String {
    let allowed = |c: &char| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c);
    let name: String = typed
        .trim_start()
        .chars()
        .filter(allowed)
        .take(MAX_PRESET_NAME)
        .collect();
    name.trim_matches(' ')
        .trim_end_matches(['.', ' '])
        .to_owned()
}

pub fn is_reserved_preset_name(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "custom"
        || BUILT_IN_PRESETS
            .iter()
            .any(|preset| preset.name.to_lowercase() == name)
}

impl Preset {
    pub fn from_fac(name: &str, text: &str) -> Option<Self> {
        // The first three lines are a heading, the version and the name.
        let values = |label: &str| -> Vec<f32> {
            text.lines()
                .skip(3)
                .filter_map(|line| line.split_once(':'))
                .filter(|(_, name)| name.trim().starts_with(label))
                .filter_map(|(value, _)| value.trim().parse().ok())
                .collect()
        };
        let main = values("Main ");
        if main.len() < 6 || !main.iter().all(|step| (0.0..=127.0).contains(step)) {
            return None;
        }
        // FxSound stores surround before ambience and leaves one slot unused.
        let [clarity, ambience, surround, dynamic_boost, bass_boost] =
            [0, 3, 1, 4, 5].map(|index| main[index] / 127.0 * 10.0);

        let (hz, db) = (values("CF"), values("Boost/Cut"));
        if hz.len() != db.len()
            || !hz.iter().all(|hz| (20.0..=20_000.0).contains(hz))
            || !db.iter().all(|db| (-12.0..=12.0).contains(db))
        {
            return None;
        }
        let mut equalizer_hz = AppSettings::default().equalizer_hz;
        let equalizer_db = if hz.len() == EQ_BANDS {
            equalizer_hz.copy_from_slice(&hz);
            std::array::from_fn(|band| db[band])
        } else {
            // FxSound can also work with 5, 15, 20 or 31 bands: follow the same curve.
            equalizer_hz.map(|target| gain_at(&hz, &db, target))
        };
        Some(Self {
            name: Cow::Owned(name.to_owned()),
            fx: FxEffectValues {
                clarity,
                ambience,
                surround,
                dynamic_boost,
                bass_boost,
            },
            equalizer_hz,
            equalizer_db,
        })
    }

    pub fn to_fac(&self) -> String {
        let [clarity, ambience, surround, dynamic_boost, bass_boost] = self
            .fx
            .as_array()
            .map(|value| (value / 10.0 * 127.0).round());
        let mut lines = vec![
            "CLASS1 : Effect Type".to_owned(),
            "9: Version".to_owned(),
            self.name.to_string(),
            "0: Double Params Flag".to_owned(),
            "1: Total number of elements".to_owned(),
        ];
        let main = [clarity, surround, 0.0, ambience, dynamic_boost, bass_boost];
        lines.extend((0..).zip(main).map(|(i, step)| format!("{step}: Main {i}")));
        lines.push("0: Element Number".to_owned());
        lines.extend((0..7).map(|i| format!("   0: Param {i}")));
        lines.push("7: Number of Application Dependent Integers".to_owned());
        lines.push("0: Number of Application Dependent Reals".to_owned());
        lines.push("0: Number of Application Dependent Strings".to_owned());
        // Five effects switched on, headphone mode off, music mode 2.
        let flags = [1, 1, 1, 1, 1, 0, 2];
        lines.extend(
            (0..)
                .zip(flags)
                .map(|(i, flag)| format!("{flag}: Integer[{i}]")),
        );
        lines.push(format!("{EQ_BANDS}: Number of EQ Bands"));
        lines.push("1: On/Off Flag".to_owned());
        for (band, (hz, db)) in (1..).zip(self.equalizer_hz.iter().zip(self.equalizer_db)) {
            lines.push(format!("Band {band}"));
            lines.push(format!("   {hz}: CF"));
            lines.push(format!("   {db}: Boost/Cut"));
        }
        lines.join("\r\n") + "\r\n"
    }
}

/// Gain of a curve at `target`, in a straight line between its bands on a log scale.
fn gain_at(hz: &[f32], db: &[f32], target: f32) -> f32 {
    let Some(above) = hz.iter().position(|hz| *hz >= target) else {
        return db.last().copied().unwrap_or(0.0);
    };
    if above == 0 {
        return db[0];
    }
    let (low, high) = (hz[above - 1], hz[above]);
    let share = (target / low).ln() / (high / low).ln();
    db[above - 1] + (db[above] - db[above - 1]) * share
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("rustysound-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn built_in_presets_match_the_original_fac_files() {
        let folder =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Installer/Resources/Factsoft");
        let files = fac_files(&folder);
        assert_eq!(files.len(), BUILT_IN_PRESETS.len());
        for path in files {
            let text = fs::read_to_string(path).unwrap();
            let name = text.lines().nth(2).unwrap().trim();
            let original = Preset::from_fac(name, &text).unwrap();
            assert!(BUILT_IN_PRESETS.contains(&original), "{name}");
            assert_eq!(Preset::from_fac(name, &original.to_fac()), Some(original));
        }
    }

    #[test]
    fn saves_replaces_lists_and_deletes() {
        let folder = folder("presets");
        let mut preset = BUILT_IN_PRESETS[0].clone();
        preset.name = "Città più".into();
        save_user_preset(&folder, &preset).unwrap();
        preset.equalizer_db[3] = -4.5;
        save_user_preset(&folder, &preset).unwrap();
        fs::write(folder.join("Music.fac"), preset.to_fac()).unwrap();
        fs::write(folder.join("broken.fac"), "not a preset").unwrap();
        assert_eq!(load_user_presets(&folder), [preset.clone()]);

        delete_user_preset(&folder, &preset.name).unwrap();
        assert_eq!(load_user_presets(&folder), []);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn other_band_counts_keep_their_curve() {
        let mut text = BUILT_IN_PRESETS[0].to_fac();
        text.truncate(text.find("Band 1").unwrap());
        assert_eq!(
            Preset::from_fac("a", &text).unwrap().equalizer_db,
            [0.0; 10]
        );
        for (hz, db) in [(62.5, -6), (1000.0, 0), (16_000.0, 6)] {
            text += &format!("   {hz}: CF\r\n   {db}: Boost/Cut\r\n");
        }
        let db = Preset::from_fac("a", &text).unwrap().equalizer_db;
        assert_eq!(db[0], -6.0);
        assert!(db.is_sorted() && db[9] > 5.0 && db[9] < 6.0, "{db:?}");
    }

    #[test]
    fn rejects_values_out_of_range() {
        let text = BUILT_IN_PRESETS[0].to_fac();
        for (from, to) in [
            ("50: Main 0", "500: Main 0"),
            ("   2: Boost", "   99: Boost"),
        ] {
            assert!(text.contains(from));
            assert_eq!(Preset::from_fac("a", &text.replace(from, to)), None);
        }
    }

    #[test]
    fn names_are_safe_file_names() {
        assert_eq!(clean_preset_name("  ..\\Mu:sic HD?. "), "..Music HD");
        assert_eq!(clean_preset_name(" ... "), "");
        assert_eq!(clean_preset_name(&"é".repeat(90)).chars().count(), 64);
        assert!(is_reserved_preset_name("bass boost") && is_reserved_preset_name("CUSTOM"));
        assert!(!is_reserved_preset_name("My mix"));
    }
}
