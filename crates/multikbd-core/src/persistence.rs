//! JSON persistence of the configuration in per-user app data.
//!
//! The configuration lives at `%APPDATA%\MultiKbd\config.json` on the
//! (Windows-only) target. Loading a missing file yields
//! [`Configuration::default`] — that is a first run, not an error —
//! while a file that exists but does not parse, or parses into an
//! invalid configuration, is reported as an error and left untouched
//! on disk. Saving validates first, writes pretty-printed JSON to a
//! sibling temporary file, and renames it over the destination, so an
//! interrupted save cannot corrupt the previous configuration.
//!
//! "Save-on-change (autosave)" is [`ConfigStore::update`]: it applies a
//! change to a candidate copy, persists it, and only then adopts it.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::Configuration;
use crate::validation::{ValidationError, validate_configuration};

/// Why loading or saving the configuration failed.
#[derive(Debug)]
pub enum PersistenceError {
    /// No per-user app-data directory could be determined.
    NoConfigDirectory,
    /// Reading or writing the file failed.
    Io {
        /// The file involved.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// The file exists but is not valid JSON (or not UTF-8).
    Corrupt {
        /// The file involved.
        path: PathBuf,
        /// The parse failure, human-readable.
        message: String,
    },
    /// The configuration is not valid and was refused (on load it came
    /// from the file; on save it was never written).
    Invalid {
        /// The file involved.
        path: PathBuf,
        /// The validation failure.
        source: ValidationError,
    },
    /// The configuration could not be serialized to JSON.
    Encode {
        /// The file involved.
        path: PathBuf,
        /// The serialization failure, human-readable.
        message: String,
    },
}

impl fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoConfigDirectory => {
                write!(f, "could not determine the per-user app data directory")
            }
            Self::Io { path, source } => {
                write!(f, "failed to access {}: {source}", path.display())
            }
            Self::Corrupt { path, message } => {
                write!(
                    f,
                    "configuration file {} is corrupt: {message}",
                    path.display()
                )
            }
            Self::Invalid { path, source } => {
                write!(f, "invalid configuration in {}: {source}", path.display())
            }
            Self::Encode { path, message } => write!(
                f,
                "could not serialize configuration for {}: {message}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for PersistenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Invalid { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The default configuration file location:
/// `%APPDATA%\MultiKbd\config.json`.
pub fn default_config_path() -> Result<PathBuf, PersistenceError> {
    let app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .ok_or(PersistenceError::NoConfigDirectory)?;
    let mut path = PathBuf::from(app_data);
    path.push("MultiKbd");
    path.push("config.json");
    Ok(path)
}

/// Load the configuration from `path`.
///
/// A missing file (including a missing parent directory) returns
/// [`Configuration::default`]. Existing-but-unparseable content is
/// [`PersistenceError::Corrupt`]; content that parses but violates
/// validation is [`PersistenceError::Invalid`]. Neither is modified.
pub fn load_from(path: &Path) -> Result<Configuration, PersistenceError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Configuration::default());
        }
        Err(source) => {
            return Err(PersistenceError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let text = String::from_utf8(bytes).map_err(|error| PersistenceError::Corrupt {
        path: path.to_path_buf(),
        message: format!("file is not valid UTF-8: {error}"),
    })?;
    let configuration: Configuration =
        serde_json::from_str(&text).map_err(|error| PersistenceError::Corrupt {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    validate_configuration(&configuration).map_err(|source| PersistenceError::Invalid {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(configuration)
}

/// Load the configuration from [`default_config_path`].
pub fn load() -> Result<Configuration, PersistenceError> {
    load_from(&default_config_path()?)
}

/// Save `configuration` to `path` atomically (temporary file + rename).
///
/// Invalid configurations are refused with
/// [`PersistenceError::Invalid`] before anything is written.
pub fn save_to(path: &Path, configuration: &Configuration) -> Result<(), PersistenceError> {
    validate_configuration(configuration).map_err(|source| PersistenceError::Invalid {
        path: path.to_path_buf(),
        source,
    })?;
    let mut text =
        serde_json::to_string_pretty(configuration).map_err(|error| PersistenceError::Encode {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    text.push('\n');

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| PersistenceError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }

    // `config.json` -> `config.json.tmp`, in the same directory so the
    // rename stays on one filesystem.
    let mut temporary = path.to_path_buf();
    temporary.set_extension("json.tmp");
    fs::write(&temporary, text).map_err(|source| PersistenceError::Io {
        path: temporary.clone(),
        source,
    })?;
    if let Err(source) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(PersistenceError::Io {
            path: path.to_path_buf(),
            source,
        });
    }
    Ok(())
}

/// Save `configuration` to [`default_config_path`].
pub fn save(configuration: &Configuration) -> Result<(), PersistenceError> {
    save_to(&default_config_path()?, configuration)
}

/// A loaded configuration bound to its file, with save-on-change.
///
/// [`ConfigStore::update`] is the autosave operation: the change is
/// applied to a candidate copy and persisted; only on success does it
/// become the stored configuration, so a failed save never leaves the
/// in-memory state ahead of the file.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
    configuration: Configuration,
}

impl ConfigStore {
    /// Load the store at `path` (missing file = default configuration).
    pub fn load_from(path: impl Into<PathBuf>) -> Result<Self, PersistenceError> {
        let path = path.into();
        let configuration = load_from(&path)?;
        Ok(Self {
            path,
            configuration,
        })
    }

    /// Load the store at [`default_config_path`].
    pub fn load() -> Result<Self, PersistenceError> {
        Self::load_from(default_config_path()?)
    }

    /// The configuration file this store persists to.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The current configuration.
    #[must_use]
    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    /// Apply `change` and autosave the result. On any failure the
    /// stored configuration (and the file) is left unchanged.
    pub fn update(
        &mut self,
        change: impl FnOnce(&mut Configuration),
    ) -> Result<(), PersistenceError> {
        let mut candidate = self.configuration.clone();
        change(&mut candidate);
        save_to(&self.path, &candidate)?;
        self.configuration = candidate;
        Ok(())
    }

    /// Persist the current configuration unchanged (e.g. to create the
    /// file on first run).
    pub fn save(&self) -> Result<(), PersistenceError> {
        save_to(&self.path, &self.configuration)
    }
}
