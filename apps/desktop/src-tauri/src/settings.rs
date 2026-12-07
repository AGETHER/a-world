//! App settings persisted as `settings.json` in the OS app-data directory.
//!
//! The file holds only the user-editable part of [`RuntimeConfig`]; the data directory is
//! always the app-data directory. Secrets never go here (keys live in the OS keychain).

use std::path::{Path, PathBuf};

use aworld_runtime::{Budgets, RuntimeConfig};

use crate::dto::{BudgetsDto, CommandError, SettingsDto};

/// File name inside the app-data directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// The settings of a fresh install.
pub fn defaults() -> SettingsDto {
    to_dto(&RuntimeConfig::default())
}

/// Settings as the UI sees them.
pub fn to_dto(config: &RuntimeConfig) -> SettingsDto {
    SettingsDto {
        realm_url: config.realm_url.clone(),
        sandbox: config.sandbox,
        resume_awake_on_startup: config.resume_awake_on_startup,
        budgets: BudgetsDto {
            calls_per_hour: config.budgets.calls_per_hour,
            max_output_tokens_per_step: config.budgets.max_output_tokens_per_step,
            max_context_tokens: config.budgets.max_context_tokens,
        },
        message_retention_days: config.message_retention_days,
    }
}

/// Builds and validates the runtime config for `data_dir` from `settings`.
pub fn to_config(data_dir: &Path, settings: &SettingsDto) -> Result<RuntimeConfig, CommandError> {
    let config = RuntimeConfig {
        data_dir: data_dir.to_path_buf(),
        realm_url: settings.realm_url.trim().to_owned(),
        sandbox: settings.sandbox,
        resume_awake_on_startup: settings.resume_awake_on_startup,
        budgets: Budgets {
            calls_per_hour: settings.budgets.calls_per_hour,
            max_output_tokens_per_step: settings.budgets.max_output_tokens_per_step,
            max_context_tokens: settings.budgets.max_context_tokens,
        },
        message_retention_days: settings.message_retention_days,
        ..RuntimeConfig::default()
    };
    config
        .validate()
        .map_err(|err| CommandError::new("invalid", err.reason.clone()).on(err.field.clone()))?;
    Ok(config)
}

/// Path of the settings file in `data_dir`.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(SETTINGS_FILE)
}

/// Reads settings; a missing file means defaults. A file that cannot be read or parsed is an
/// error, so a damaged file is never silently replaced.
pub fn load(data_dir: &Path) -> Result<RuntimeConfig, CommandError> {
    let file = path(data_dir);
    let settings = match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str::<SettingsDto>(&text).map_err(|_| {
            CommandError::new("storage", "settings.json is not valid; fix or remove it")
        })?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => defaults(),
        Err(_) => return Err(CommandError::new("storage", "cannot read settings.json")),
    };
    to_config(data_dir, &settings)
}

/// Validates and writes settings atomically (temp file, then rename).
pub fn save(data_dir: &Path, settings: &SettingsDto) -> Result<RuntimeConfig, CommandError> {
    let config = to_config(data_dir, settings)?;
    let json = serde_json::to_string_pretty(&to_dto(&config))
        .map_err(|_| CommandError::new("storage", "cannot encode settings"))?;
    let file = path(data_dir);
    let tmp = file.with_extension("json.tmp");
    std::fs::create_dir_all(data_dir)
        .and_then(|()| std::fs::write(&tmp, json))
        .and_then(|()| std::fs::rename(&tmp, &file))
        .map_err(|_| CommandError::new("storage", "cannot write settings.json"))?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(format!("aworld-desktop-settings-{}", uuid::Uuid::now_v7()))
    }

    #[test]
    fn missing_file_gives_defaults_and_saved_settings_round_trip() {
        let dir = temp_dir();
        let loaded = load(&dir).unwrap();
        assert_eq!(to_dto(&loaded), defaults());
        assert_eq!(loaded.data_dir, dir);

        let mut changed = defaults();
        changed.sandbox = true;
        changed.budgets.calls_per_hour = 30;
        save(&dir, &changed).unwrap();
        assert_eq!(to_dto(&load(&dir).unwrap()), changed);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_settings_name_the_field_and_are_not_written() {
        let dir = temp_dir();
        let mut bad = defaults();
        bad.realm_url = "http://example.org".into();
        let err = save(&dir, &bad).unwrap_err();
        assert_eq!(err.code, "invalid");
        assert_eq!(err.field.as_deref(), Some("realm_url"));
        assert!(!path(&dir).exists());
    }

    #[test]
    fn damaged_file_is_an_error_not_a_reset() {
        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir), "{ not json").unwrap();
        assert_eq!(load(&dir).unwrap_err().code, "storage");
        let _ = std::fs::remove_dir_all(dir);
    }
}
