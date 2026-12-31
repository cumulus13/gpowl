//! TOML configuration. Command line flags override file values.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MIN_INTERVAL_MS: u64 = 200;
pub const MAX_INTERVAL_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum ThemeName {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AlertConfig {
    pub temperature_c: f32,
    pub memory_percent: f32,
    pub sustain_samples: u32,
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            temperature_c: 85.0,
            memory_percent: 95.0,
            sustain_samples: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebConfig {
    pub bind: String,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1".into(),
            port: 9835,
            token: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub interval_ms: u64,
    pub history: usize,
    pub theme: ThemeName,
    pub alerts: AlertConfig,
    pub web: WebConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            history: 300,
            theme: ThemeName::Dark,
            alerts: AlertConfig::default(),
            web: WebConfig::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid configuration in {path}: {source}")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("invalid configuration: {0}")]
    Invalid(String),
}

impl Config {
    /// Platform default location, e.g. `%APPDATA%\gpowl\config\config.toml`.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "gpowl").map(|d| d.config_dir().join("config.toml"))
    }

    /// Loads `explicit`, or the default file if it exists, or defaults.
    /// An explicitly named file that is missing is an error.
    pub fn load(explicit: Option<&Path>) -> Result<Self, ConfigError> {
        let path = match explicit {
            Some(p) => p.to_path_buf(),
            None => match Self::default_path().filter(|p| p.exists()) {
                Some(p) => p,
                None => return Ok(Self::default()),
            },
        };
        let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Io {
            path: path.clone(),
            source,
        })?;
        let config: Self = toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path,
            source: Box::new(source),
        })?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let fail = |m: &str| Err(ConfigError::Invalid(m.to_string()));
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&self.interval_ms) {
            return fail("interval_ms must be between 200 and 60000");
        }
        if !(2..=36_000).contains(&self.history) {
            return fail("history must be between 2 and 36000");
        }
        if !(0.0..=100.0).contains(&self.alerts.memory_percent) {
            return fail("alerts.memory_percent must be between 0 and 100");
        }
        if !self.alerts.temperature_c.is_finite() {
            return fail("alerts.temperature_c must be a number");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_round_trips() -> Result<(), Box<dyn std::error::Error>> {
        let text = toml::to_string(&Config::default())?;
        assert_eq!(toml::from_str::<Config>(&text)?, Config::default());
        Ok(())
    }

    #[test]
    fn rejects_typos_and_bad_ranges() {
        assert!(toml::from_str::<Config>("intervall_ms = 5").is_err());
        let bad = Config {
            interval_ms: 1,
            ..Config::default()
        };
        assert!(bad.validate().is_err());
    }
}
