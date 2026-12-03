//! Behavior tests for the rule that finds the machine backups.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![allow(
    clippy::unwrap_used,
    reason = "every unwrap in this file is an assertion, not an unhandled error"
)]

use std::fs;
use std::path::{Path, PathBuf};

use claude_transcript::{backups, backups_dir, Backup};

/// A home directory that no other test uses.
fn new_home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// Makes the backup directory `name` with a `projects` directory, and gives
/// the path of `projects`.
fn plant(home: &Path, name: &str) -> PathBuf {
    let projects = backups_dir(home).join(name).join("projects");
    fs::create_dir_all(&projects).unwrap();
    projects
}

fn labels(home: &Path) -> Vec<String> {
    backups(home)
        .unwrap()
        .into_iter()
        .map(|backup| backup.label)
        .collect()
}

/// Sets the mode of a directory, and sets it back to 0755 on drop. A failed
/// assertion thus leaves a directory that `TempDir` can remove.
#[cfg(unix)]
struct Sealed(PathBuf);

#[cfg(unix)]
impl Sealed {
    /// Removes each permission of `dir`. Gives `None` when the process can read
    /// `dir` all the same, because it has root privileges.
    fn new(dir: &Path) -> Option<Self> {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o000)).unwrap();
        let sealed = Self(dir.to_path_buf());
        fs::read_dir(dir).is_err().then_some(sealed)
    }
}

#[cfg(unix)]
impl Drop for Sealed {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn the_backups_directory_is_in_the_home() {
    assert_eq!(
        backups_dir(Path::new("/Users/me")),
        Path::new("/Users/me/claude-backups")
    );
}

#[test]
fn a_home_with_no_backups_directory_has_no_backups() {
    assert_eq!(backups(new_home().path()).unwrap(), []);
}

#[test]
fn each_backup_has_its_label_and_its_projects_in_label_order() {
    let home = new_home();
    let zed = plant(home.path(), "zed-mini-dot-claude");
    let alice = plant(home.path(), "alice-work-mac-dot-claude");
    let bob = plant(home.path(), "bob-mini-dot-claude");
    let expected = [
        ("alice-work-mac", alice),
        ("bob-mini", bob),
        ("zed-mini", zed),
    ]
    .map(|(label, projects)| Backup {
        label: label.to_string(),
        projects,
    });
    assert_eq!(backups(home.path()).unwrap(), expected);
}

#[test]
fn an_entry_with_another_form_of_name_is_not_a_backup() {
    let home = new_home();
    plant(home.path(), "alice-mac-dot-claude");
    for name in [
        "alice-mac",
        "alice-dot-claude",
        "-mac-dot-claude",
        "alice--dot-claude",
        "-dot-claude",
        "dot-claude",
        "alice-mac-dot-claude.old",
        "alice-mac.claude",
    ] {
        plant(home.path(), name);
    }
    assert_eq!(labels(home.path()), ["alice-mac"]);
}

#[test]
fn an_entry_with_no_projects_directory_is_not_a_backup() {
    let home = new_home();
    plant(home.path(), "alice-mac-dot-claude");
    let dir = backups_dir(home.path());
    fs::create_dir(dir.join("empty-mac-dot-claude")).unwrap();
    fs::write(dir.join("file-mac-dot-claude"), "").unwrap();
    fs::create_dir(dir.join("stray-mac-dot-claude")).unwrap();
    fs::write(dir.join("stray-mac-dot-claude/projects"), "").unwrap();
    assert_eq!(labels(home.path()), ["alice-mac"]);
}

#[test]
fn a_label_can_hold_characters_of_more_than_one_byte() {
    let home = new_home();
    plant(home.path(), "é-日本-dot-claude");
    assert_eq!(labels(home.path()), ["é-日本"]);
}

#[test]
#[cfg(unix)]
fn the_backups_directory_and_each_backup_can_be_a_symlink() {
    let home = new_home();
    let elsewhere = new_home();
    let real = elsewhere.path().join("copy");
    fs::create_dir_all(real.join("projects")).unwrap();
    let store = elsewhere.path().join("store");
    fs::create_dir(&store).unwrap();
    std::os::unix::fs::symlink(&real, store.join("alice-mac-dot-claude")).unwrap();
    std::os::unix::fs::symlink(&store, backups_dir(home.path())).unwrap();
    assert_eq!(labels(home.path()), ["alice-mac"]);
}

#[test]
#[cfg(unix)]
fn a_backup_that_cannot_be_read_stays_in_the_list() {
    let home = new_home();
    let projects = plant(home.path(), "alice-mac-dot-claude");
    let Some(_sealed) = Sealed::new(projects.parent().unwrap()) else {
        return;
    };
    assert_eq!(labels(home.path()), ["alice-mac"]);
}

#[test]
#[cfg(unix)]
fn a_backups_directory_that_cannot_be_listed_is_an_error() {
    let home = new_home();
    plant(home.path(), "alice-mac-dot-claude");
    let Some(_sealed) = Sealed::new(&backups_dir(home.path())) else {
        return;
    };
    assert_eq!(
        backups(home.path()).unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

/// A symlink to a volume that is not mounted is not the same as no backups.
#[test]
#[cfg(unix)]
fn a_backups_symlink_with_no_target_is_an_error() {
    let home = new_home();
    std::os::unix::fs::symlink(home.path().join("gone"), backups_dir(home.path())).unwrap();
    assert!(backups(home.path()).is_err());
}

#[test]
fn a_backups_path_that_is_a_file_is_an_error() {
    let home = new_home();
    fs::write(backups_dir(home.path()), "").unwrap();
    assert!(backups(home.path()).is_err());
}

/// A backup that is a symlink to a volume that is not mounted stays in the list.
#[test]
#[cfg(unix)]
fn a_backup_symlink_with_no_target_stays_in_the_list() {
    let home = new_home();
    let dir = backups_dir(home.path());
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("alice-mac-dot-claude");
    std::os::unix::fs::symlink(home.path().join("gone"), &link).unwrap();
    assert_eq!(
        backups(home.path()).unwrap(),
        [Backup {
            label: "alice-mac".to_string(),
            projects: link.join("projects"),
        }]
    );
}

/// The same holds when the backup is a directory and its `projects` is the symlink.
#[test]
#[cfg(unix)]
fn a_projects_symlink_with_no_target_stays_in_the_list() {
    let home = new_home();
    let entry = backups_dir(home.path()).join("alice-mac-dot-claude");
    fs::create_dir_all(&entry).unwrap();
    let projects = entry.join("projects");
    std::os::unix::fs::symlink(home.path().join("gone"), &projects).unwrap();
    assert_eq!(
        backups(home.path()).unwrap(),
        [Backup {
            label: "alice-mac".to_string(),
            projects,
        }]
    );
}
