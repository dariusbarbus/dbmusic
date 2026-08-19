#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tracing::warn;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    Off,
    #[default]
    Track,
    Album,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    Track,
    Queue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub music_folders: Vec<PathBuf>,
    pub volume: f64,
    pub replaygain_mode: ReplayGainMode,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub last_track_path: Option<PathBuf>,
    pub last_position_ms: Option<u64>,
    pub window_width: i32,
    pub window_height: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            music_folders: Vec::new(),
            volume: 0.8,
            replaygain_mode: ReplayGainMode::Track,
            shuffle: false,
            repeat: RepeatMode::Off,
            last_track_path: None,
            last_position_ms: None,
            window_width: 1000,
            window_height: 700,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        match Self::config_path() {
            Ok(path) => Self::load_from_path(&path),
            Err(error) => {
                warn!("failed to resolve config path: {error}");
                Self::default()
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;
        self.save_to_path(&path)
    }

    fn config_path() -> Result<PathBuf> {
        let project_dirs = ProjectDirs::from("", "", "dbmusic")
            .context("could not resolve XDG config directory for dbmusic")?;
        Ok(project_dirs.config_dir().join("config.toml"))
    }

    fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(contents) => toml::from_str(&contents).unwrap_or_else(|error| {
                warn!("failed to parse config at {}: {error}", path.display());
                Self::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                warn!("failed to read config at {}: {error}", path.display());
                Self::default()
            }
        }
    }

    fn save_to_path(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create config directory {}", parent.display())
            })?;
        }

        let contents = toml::to_string_pretty(self).context("failed to serialize config")?;
        fs::write(path, contents)
            .with_context(|| format!("failed to write config to {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
fn config_test_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_test_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time went backwards")
            .as_nanos();
        std::env::temp_dir().join(format!("dbmusic-{label}-{nanos}"))
    }

    #[test]
    fn load_missing_config_returns_defaults() {
        let _guard = config_test_lock()
            .lock()
            .expect("config test lock poisoned");
        let temp_root = unique_test_dir("config-defaults");
        fs::create_dir_all(&temp_root).expect("failed to create temp root");

        std::env::set_var("XDG_CONFIG_HOME", &temp_root);

        let config = Config::load();
        assert_eq!(config, Config::default());

        let _ = fs::remove_dir_all(temp_root);
    }

    #[test]
    fn save_then_load_round_trips_changed_values() {
        let _guard = config_test_lock()
            .lock()
            .expect("config test lock poisoned");
        let temp_root = unique_test_dir("config-roundtrip");
        fs::create_dir_all(&temp_root).expect("failed to create temp root");

        std::env::set_var("XDG_CONFIG_HOME", &temp_root);

        let config = Config {
            music_folders: vec![
                PathBuf::from("/tmp/music"),
                PathBuf::from("/tmp/more-music"),
            ],
            volume: 0.42,
            replaygain_mode: ReplayGainMode::Album,
            shuffle: true,
            repeat: RepeatMode::Queue,
            last_track_path: Some(PathBuf::from("/tmp/music/song.flac")),
            last_position_ms: Some(41_230),
            window_width: 1440,
            window_height: 900,
        };

        config.save().expect("save should succeed");
        let loaded = Config::load();

        assert_eq!(loaded, config);

        let _ = fs::remove_dir_all(temp_root);
    }
}
