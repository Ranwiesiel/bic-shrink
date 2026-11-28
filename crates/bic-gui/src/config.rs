//! GUI configuration file handling.
//!
//! The binding design (§8.4) stores `%APPDATA%\BuiltInCompress\config.toml`:
//! `[compress] policy`, `last_custom_target`, `keep_original` and
//! `[ui] show_in_folder_after`. A missing or malformed file silently falls
//! back to defaults.

// The public surface is pinned by Task 6; Task 7/8 are the first consumers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use bic_ipc::PolicyChoice;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
const APP_SUBDIR: &str = "BuiltInCompress";
#[cfg(not(windows))]
const APP_SUBDIR: &str = "built-in-compress";

/// Values the GUI actually uses. The on-disk shape is `StoredConfig`, defined
/// below, so the public struct stays a flat record for Task 7/8 to construct.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub policy: PolicyChoice,
    pub last_custom_target: String,
    pub show_in_folder_after: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            policy: PolicyChoice::Auto,
            last_custom_target: "1 MB".into(),
            show_in_folder_after: true,
        }
    }
}

/// Spec §8.4 section layout. Every field is optional on read so a partial
/// file inherits the corresponding default instead of being discarded whole.
#[derive(Serialize, Deserialize, Default)]
struct StoredConfig {
    #[serde(default)]
    compress: CompressSection,
    #[serde(default)]
    ui: UiSection,
}

#[derive(Serialize, Deserialize, Default)]
struct CompressSection {
    policy: Option<PolicyChoice>,
    last_custom_target: Option<String>,
    /// Reserved by spec §8.4 and always true in the MVP; written, not read.
    #[serde(default)]
    keep_original: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct UiSection {
    show_in_folder_after: Option<bool>,
}

/// `%APPDATA%\BuiltInCompress` on Windows, `~/.config/built-in-compress`
/// elsewhere: the directory that directly contains `config.toml`.
pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join(APP_SUBDIR);
        }
        // APPDATA is normally present; fall back to the conventional location
        // when the GUI is started from a stripped service environment.
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(profile)
                .join("AppData")
                .join("Roaming")
                .join(APP_SUBDIR);
        }
        PathBuf::from(APP_SUBDIR)
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join(APP_SUBDIR);
        }
        PathBuf::from(".config").join(APP_SUBDIR)
    }
}

/// Resolve the config path from a base directory.
///
/// The brief pins `dir/<app-subdir>/config.toml` (so `load(tempdir)` nests the
/// app directory), while `config_dir()` already names that directory. Accept
/// both: when `dir` is the app directory itself, do not append it again.
fn config_file(dir: &Path) -> PathBuf {
    if dir.file_name().and_then(|name| name.to_str()) == Some(APP_SUBDIR) {
        dir.join("config.toml")
    } else {
        dir.join(APP_SUBDIR).join("config.toml")
    }
}

impl Config {
    /// Load from `dir`, falling back to defaults on any read/parse failure.
    pub fn load(dir: &Path) -> Self {
        let defaults = Self::default();
        let Ok(text) = std::fs::read_to_string(config_file(dir)) else {
            return defaults;
        };
        let Ok(stored) = toml::from_str::<StoredConfig>(&text) else {
            return defaults;
        };
        Self {
            policy: stored.compress.policy.unwrap_or(defaults.policy),
            last_custom_target: stored
                .compress
                .last_custom_target
                .unwrap_or(defaults.last_custom_target),
            show_in_folder_after: stored
                .ui
                .show_in_folder_after
                .unwrap_or(defaults.show_in_folder_after),
        }
    }

    /// Create the directory if needed and write the spec §8.4 layout.
    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        let path = config_file(dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let stored = StoredConfig {
            compress: CompressSection {
                policy: Some(self.policy.clone()),
                last_custom_target: Some(self.last_custom_target.clone()),
                keep_original: true,
            },
            ui: UiSection {
                show_in_folder_after: Some(self.show_in_folder_after),
            },
        };
        std::fs::write(path, toml::to_string_pretty(&stored)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn config_roundtrips_and_defaults() {
        let dir = tempdir().unwrap();
        let config = Config::load(dir.path());
        assert_eq!(config.policy, PolicyChoice::Auto);
        assert_eq!(config.last_custom_target, "1 MB");
        assert!(config.show_in_folder_after);

        let changed = Config {
            policy: PolicyChoice::Photo,
            last_custom_target: "2 MB".into(),
            show_in_folder_after: false,
        };
        changed.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()), changed);

        // Garbage config.toml falls back to defaults without a panic/dialog.
        let bad_dir = tempdir().unwrap();
        let path = config_file(bad_dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"@@@ this is not toml @@@").unwrap();
        assert_eq!(Config::load(bad_dir.path()), Config::default());
    }
}
