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
use std::{fs, io};

use nle_plugins::Limits;
use serde::{Deserialize, Serialize};

use crate::error::NleError;
use crate::json_file;

#[cfg(test)]
mod tests;

/// The settings file below the configuration directory of the user.
const SETTINGS_FILE: [&str; 2] = ["nle", "settings.json"];

/// The name of the kind of file in the messages of `json_file`.
const FILE_NOUN: &str = "settings";

/// The settings of the editor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The limits of one call of a plugin.
    pub plugin_limits: PluginLimits,
}

/// The limits of one call of a plugin, in the units that a person writes. Each
/// value is inside its range.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "LimitFields")]
pub struct PluginLimits(LimitFields);

/// The fields of [`PluginLimits`] in the file, before the check of their ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LimitFields {
    memory_mib: u32,
    fuel_billions: u32,
    deadline_seconds: u32,
}

impl Default for LimitFields {
    /// The defaults of [`Limits`].
    fn default() -> Self {
        Self {
            memory_mib: 1024,
            fuel_billions: 10,
            deadline_seconds: 300,
        }
    }
}

impl TryFrom<LimitFields> for PluginLimits {
    type Error = String;

    fn try_from(fields: LimitFields) -> Result<Self, String> {
        Ok(Self(LimitFields {
            memory_mib: MEMORY.check(fields.memory_mib)?,
            fuel_billions: WORK.check(fields.fuel_billions)?,
            deadline_seconds: TIME.check(fields.deadline_seconds)?,
        }))
    }
}

/// The rule of one limit: a whole number of `unit` inside `range`.
struct Rule {
    name: &'static str,
    unit: &'static str,
    range: RangeInclusive<u32>,
}

const MEMORY: Rule = Rule {
    name: "memory",
    unit: "MiB",
    range: PluginLimits::MEMORY_MIB,
};
const WORK: Rule = Rule {
    name: "work",
    unit: "billion units of fuel",
    range: PluginLimits::FUEL_BILLIONS,
};
const TIME: Rule = Rule {
    name: "time",
    unit: "seconds",
    range: PluginLimits::DEADLINE_SECONDS,
};

impl Rule {
    /// Gives `value` back when it is inside the range.
    fn check(&self, value: u32) -> Result<u32, String> {
        if self.range.contains(&value) {
            Ok(value)
        } else {
            Err(self.refusal())
        }
    }

    /// Reads the text of a field.
    fn read(&self, text: &str) -> Result<u32, String> {
        let value = text.trim().parse().map_err(|_| self.refusal())?;
        self.check(value)
    }

    fn refusal(&self) -> String {
        format!(
            "the {} of one call must be a whole number of {} from {} to {}",
            self.name,
            self.unit,
            self.range.start(),
            self.range.end()
        )
    }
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
    pub fn from_text(memory: &str, fuel: &str, deadline: &str) -> Result<Self, String> {
        Ok(Self(LimitFields {
            memory_mib: MEMORY.read(memory)?,
            fuel_billions: WORK.read(fuel)?,
            deadline_seconds: TIME.read(deadline)?,
        }))
    }

    /// The memory that a call can have, in MiB.
    #[must_use]
    pub fn memory_mib(self) -> u32 {
        self.0.memory_mib
    }

    /// The work that a call can do, in billions of units of fuel.
    #[must_use]
    pub fn fuel_billions(self) -> u32 {
        self.0.fuel_billions
    }

    /// The time that a call can take, in seconds.
    #[must_use]
    pub fn deadline_seconds(self) -> u32 {
        self.0.deadline_seconds
    }
}

impl From<PluginLimits> for Limits {
    fn from(limits: PluginLimits) -> Self {
        Self {
            memory_bytes: usize::try_from(u64::from(limits.memory_mib()) << 20)
                .unwrap_or(usize::MAX),
            fuel: u64::from(limits.fuel_billions()) * 1_000_000_000,
            deadline: Duration::from_secs(limits.deadline_seconds().into()),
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
    pub fn load(path: &Path) -> Result<Self, NleError> {
        let absent = |error: io::Error| error.kind() == io::ErrorKind::NotFound;
        if fs::metadata(path).is_err_and(absent) {
            return Ok(Self::default());
        }
        json_file::load(path, FILE_NOUN).map_err(|error| {
            NleError::SettingsError(format!(
                "{}. Correct the file, or delete it to get the defaults: {}",
                reason(error),
                path.display()
            ))
        })
    }

    /// Writes the settings to `path`, and makes its directory. A save that fails
    /// leaves the old file as it was.
    ///
    /// # Errors
    ///
    /// Gives `NleError::SettingsError` when the file cannot be written.
    pub fn save(&self, path: &Path) -> Result<(), NleError> {
        let failed = |reason: String| {
            NleError::SettingsError(format!(
                "{reason}. Make sure that you can write the file {}",
                path.display()
            ))
        };
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory).map_err(|error| failed(error.to_string()))?;
        }
        json_file::save(self, path, false, FILE_NOUN).map_err(|error| failed(reason(error)))
    }
}

/// The text of an error of `json_file` with no word about a recording.
fn reason(error: NleError) -> String {
    match error {
        NleError::LoadError(reason)
        | NleError::SaveError(reason)
        | NleError::InvalidFormat(reason) => reason,
        other => other.to_string(),
    }
}
