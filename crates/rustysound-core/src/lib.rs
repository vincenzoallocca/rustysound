//! Shared, platform-independent application state and configuration types.

pub const PROJECT_NAME: &str = "RustySound";

/// User-facing effect configuration. This is deliberately separate from the
/// real-time processing representation so UI/config changes never allocate
/// inside an audio callback.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_effect_settings_are_neutral() {
        let settings = EffectSettings::default();
        assert!(settings.enabled);
        assert_eq!(settings.master_gain_db, 0.0);
    }
}
