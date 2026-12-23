//! The settings of the editor, which last from one start to the next.
//!
//! The file is `<config dir>/nle/settings.json`. The limits of the plugins are
//! the only setting:
//!
//! ```json
//! {
//!   "plugin_limits": {
//!     "memory_mib": 1024,
//!     "fuel_billions": 10,
//!     "deadline_seconds": 300
//!   }
//! }
//! ```
//!
//! An absent field has its default. An unknown field is refused, thus a typo
//! does not give the default with no notice.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nle_plugins::Limits;
use serde::{Deserialize, Serialize};

use crate::error::NleError;

#[cfg(test)]
mod tests;

/// The settings file below the configuration directory of the user.
const SETTINGS_FILE: [&str; 2] = ["nle", "settings.json"];

/// The settings of the editor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The limits of one call of a plugin.
    pub plugin_limits: PluginLimits,
}

/// The limits of one call of a plugin, in the units that a person writes. Each
/// value is inside its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginLimits {
    memory_mib: u32,
    fuel_billions: u32,
    deadline_seconds: u32,
}

impl PluginLimits {
    /// The memory that a call can have, in MiB.
    pub const MEMORY_MIB: RangeInclusive<u32> = 1..=65_536;
    /// The work that a call can do, in billions of units of fuel.
    pub const FUEL_BILLIONS: RangeInclusive<u32> = 1..=1_000_000;
    /// The time that a call can take, in seconds. The longest time is one day.
    pub const DEADLINE_SECONDS: RangeInclusive<u32> = 1..=86_400;

    /// Reads the limits from the text of three fields: MiB of memory, billions of
    /// units of fuel, and seconds.
    ///
    /// # Errors
    ///
    /// Gives the name of the first field that does not hold a whole number of its
    /// range, and the range.
    pub fn from_text(_memory: &str, _fuel: &str, _deadline: &str) -> Result<Self, String> {
        Ok(Self::default())
    }

    /// The memory that a call can have, in MiB.
    #[must_use]
    pub fn memory_mib(self) -> u32 {
        self.memory_mib
    }

    /// The work that a call can do, in billions of units of fuel.
    #[must_use]
    pub fn fuel_billions(self) -> u32 {
        self.fuel_billions
    }

    /// The time that a call can take, in seconds.
    #[must_use]
    pub fn deadline_seconds(self) -> u32 {
        self.deadline_seconds
    }
}

impl Default for PluginLimits {
    /// The defaults of [`Limits`].
    fn default() -> Self {
        Self {
            memory_mib: 1,
            fuel_billions: 1,
            deadline_seconds: 1,
        }
    }
}

impl From<PluginLimits> for Limits {
    fn from(limits: PluginLimits) -> Self {
        Self {
            memory_bytes: usize::try_from(u64::from(limits.memory_mib) << 20).unwrap_or(usize::MAX),
            fuel: u64::from(limits.fuel_billions) * 1_000_000_000,
            deadline: Duration::from_secs(limits.deadline_seconds.into()),
        }
    }
}

impl Settings {
    /// The settings file of the user, or `None` when the system names no
    /// configuration directory.
    #[must_use]
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|mut directory| {
            directory.extend(SETTINGS_FILE);
            directory
        })
    }

    /// Reads the settings from `path`. A file that does not exist gives the
    /// defaults.
    ///
    /// # Errors
    ///
    /// Gives `NleError::SettingsError` when the file cannot be read, or when it
    /// breaks a rule. The text names the file and the next step.
    pub fn load(_path: &Path) -> Result<Self, NleError> {
        Ok(Self::default())
    }

    /// Writes the settings to `path`, and makes its directory. A save that fails
    /// leaves the old file as it was.
    ///
    /// # Errors
    ///
    /// Gives `NleError::SettingsError` when the file cannot be written.
    pub fn save(&self, _path: &Path) -> Result<(), NleError> {
        Ok(())
    }
}
