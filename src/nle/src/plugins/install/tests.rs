//! The tests of the folders of an install. Each test has a plugins directory of
//! its own, and no test uses the network.

use std::collections::BTreeMap;

use super::super::directory::{self, InstalledPlugins};
use super::super::fixtures::{component_of, host, install_in, manifest_of, EVENT_FORM, SPAN_FORM};
use super::*;

/// The URL of the plugin of each test.
const URL: &str = "https://example.com/grid/plugin.json";
/// The name of the plugin of `EVENT_FORM`, and of its folder after an install.
const GRID: &str = "snap-to-grid";

/// The example plugin `EVENT_FORM` at `version`, as a download from `url`.
/// `change` changes its manifest.
fn download_with(
    url: &str,
    version: &str,
    component: Vec<u8>,
    change: impl FnOnce(&mut serde_json::Value),
) -> Download {
    let mut manifest = manifest_of(EVENT_FORM);
    manifest["version"] = version.into();
    change(&mut manifest);
    let text = manifest.to_string();
    let manifest = Manifest::parse(&text).expect("a valid manifest");
    let source = PluginUrl::parse(url).expect("a URL");
    Download::new(source, text, manifest, component)
}

fn grid(version: &str) -> Download {
    download_with(URL, version, component_of(EVENT_FORM), |_| {})
}

/// A plugins directory that does not exist yet.
struct Directory {
    _home: TempDir,
    path: PathBuf,
}

impl Directory {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("a temporary folder");
        let path = home.path().join("nle").join("plugins");
        Self { _home: home, path }
    }

    fn install(&self, download: &Download) -> Result<(), InstallError> {
        install(download, &self.path, Limits::default(), || Ok(host()))
    }

    /// What the next start of the editor loads.
    fn load(&self) -> InstalledPlugins {
        directory::load(&self.path, Limits::default(), || Ok(host()))
    }

    /// The name and the version of each plugin that the next start loads. Each
    /// folder must load.
    fn loaded(&self) -> Vec<(String, String)> {
        let plugins = self.load();
        assert_eq!(plugins.failed, []);
        assert_eq!(plugins.problem, None);
        plugins
            .loaded
            .iter()
            .map(|plugin| {
                let manifest = &plugin.manifest;
                (manifest.name().to_string(), manifest.version().to_string())
            })
            .collect()
    }

    /// Each file below the directory with its content, and each empty folder.
    /// The lock file is not in the list, because an install leaves it.
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn add(folder: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
            let entries: Vec<PathBuf> = fs::read_dir(folder)
                .expect("a folder")
                .map(|entry| entry.expect("an entry").path())
                .collect();
            if entries.is_empty() {
                files.insert(folder.to_path_buf(), Vec::new());
            }
            for path in entries {
                if path.is_dir() {
                    add(&path, files);
                } else if folder_name(&path) != LOCK_FILE {
                    files.insert(path.clone(), fs::read(&path).expect("a file"));
                }
            }
        }
        let mut files = BTreeMap::new();
        if self.path.exists() {
            add(&self.path, &mut files);
        }
        files
    }

    /// The name of each file and folder in the directory, with no lock file.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.path)
            .expect("the directory")
            .map(|entry| folder_name(&entry.expect("an entry").path()))
            .filter(|name| name != LOCK_FILE)
            .collect();
        names.sort();
        names
    }
}

/// The one loaded plugin, `snap-to-grid` at `version`.
fn only_grid(version: &str) -> Vec<(String, String)> {
    vec![(GRID.to_owned(), version.to_owned())]
}

#[test]
fn an_install_writes_the_plugin_and_its_source_and_nothing_else() {
    let directory = Directory::new();
    let download = grid("1.0.0");
    directory.install(&download).expect("an install");

    assert_eq!(directory.names(), [GRID]);
    let folder = directory.path.join(GRID);
    let mut files = directory.files();
    let record = files.remove(&folder.join("source.json")).expect("a record");
    let record: serde_json::Value = serde_json::from_slice(&record).expect("JSON");
    assert_eq!(
        record,
        serde_json::json!({"url": URL, "sha256": download.sha256()})
    );
    let expected = [
        (
            folder.join("plugin.json"),
            download.manifest_text().as_bytes().to_vec(),
        ),
        (folder.join("plugin.wasm"), component_of(EVENT_FORM)),
    ];
    assert_eq!(files, BTreeMap::from(expected));
    assert_eq!(directory.loaded(), only_grid("1.0.0"));
}

#[test]
fn a_component_in_a_folder_of_the_plugin_installs() {
    let directory = Directory::new();
    let download = download_with(URL, "1.0.0", component_of(EVENT_FORM), |manifest| {
        manifest["entry"] = "./dist/日本/grid.wasm".into();
    });
    directory.install(&download).expect("an install");
    assert!(directory
        .path
        .join(GRID)
        .join("dist/日本/grid.wasm")
        .is_file());
    assert_eq!(directory.loaded(), only_grid("1.0.0"));
}

/// A person can give the folder of an installed plugin a different name. An
/// update then finds the folder by the name of the plugin.
#[test]
fn an_update_from_the_same_url_replaces_the_old_copy() {
    for renamed in [None, Some("My Grid 日本語")] {
        let directory = Directory::new();
        install_in(SPAN_FORM, &directory.path.join("dilation"));
        directory.install(&grid("1.0.0")).expect("an install");
        let mut folder = directory.path.join(GRID);
        if let Some(name) = renamed {
            fs::rename(&folder, directory.path.join(name)).expect("a new name");
            folder = directory.path.join(name);
        }
        fs::write(folder.join("old.txt"), "old").expect("a file of the old copy");

        let update = grid("2.0.0");
        check(&directory.path, update.manifest().name(), update.source()).expect("an update");
        directory.install(&update).expect("an update");
        assert_eq!(directory.names(), ["dilation", GRID]);
        assert!(!directory.path.join(GRID).join("old.txt").exists());
        let versions = directory.loaded();
        assert_eq!(versions[1..], only_grid("2.0.0"), "{versions:?}");
    }
}

/// Decision D-813-1.
#[test]
fn a_plugin_from_a_different_source_stays_and_the_error_names_it() {
    type Prepare = fn(&Directory);
    let cases: [(&str, Option<&str>, Prepare); 5] = [
        ("by-hand", None, |directory| {
            install_in(EVENT_FORM, &directory.path.join("by-hand"));
        }),
        (
            GRID,
            Some("https://example.org/grid/plugin.json"),
            |directory| {
                let other = download_with(
                    "https://example.org/grid/plugin.json",
                    "1.0.0",
                    component_of(EVENT_FORM),
                    |_| {},
                );
                directory.install(&other).expect("an install");
            },
        ),
        // The folder of the install is there, and it holds something else.
        (GRID, None, |directory| {
            install_in(SPAN_FORM, &directory.path.join(GRID));
        }),
        (GRID, None, |directory| {
            fs::create_dir_all(directory.path.join(GRID)).expect("an empty folder");
        }),
        // One of the two folders is from the same URL.
        ("copy", None, |directory| {
            directory.install(&grid("1.0.0")).expect("an install");
            install_in(EVENT_FORM, &directory.path.join("copy"));
        }),
    ];
    for (folder, url, prepare) in cases {
        let directory = Directory::new();
        prepare(&directory);
        let before = directory.files();
        let update = grid("2.0.0");
        for error in [
            check(&directory.path, update.manifest().name(), update.source()),
            directory.install(&update),
        ] {
            let error = error.expect_err(folder);
            let text = error.to_string();
            let InstallError::Occupied {
                folder: named,
                source_url,
                ..
            } = error
            else {
                panic!("{folder}: {text}");
            };
            assert_eq!(named, directory.path.join(folder));
            assert_eq!(source_url.as_deref(), url);
            assert!(text.contains(&named.display().to_string()), "{text}");
            let source = url.unwrap_or("a person put it there");
            assert!(text.contains(source), "{text}");
        }
        assert_eq!(directory.files(), before, "{folder}");
    }
}

/// Two copies of one folder do not load, and an update of one of them does not
/// help.
#[test]
fn two_copies_from_the_same_url_stay() {
    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    let copy = directory.path.join("copy");
    fs::create_dir(&copy).expect("a folder");
    for file in ["plugin.json", "plugin.wasm", "source.json"] {
        fs::copy(directory.path.join(GRID).join(file), copy.join(file)).expect("a copy");
    }
    let before = directory.files();
    let error = directory.install(&grid("2.0.0")).expect_err("two copies");
    assert!(matches!(error, InstallError::Occupied { .. }), "{error}");
    assert_eq!(directory.files(), before);
}

#[test]
fn a_plugin_with_a_different_name_does_not_stop_an_install() {
    let directory = Directory::new();
    install_in(SPAN_FORM, &directory.path.join("dilation"));
    fs::create_dir(directory.path.join("空")).expect("a folder with no manifest");
    let download = grid("1.0.0");
    check(
        &directory.path,
        download.manifest().name(),
        download.source(),
    )
    .expect("no conflict");
    directory.install(&download).expect("an install");
    assert_eq!(directory.names(), ["dilation", GRID, "空"]);
}

/// Decision D-813-2.
#[test]
fn a_plugin_that_does_not_load_installs_nothing_and_keeps_the_old_copy() {
    let broken = || download_with(URL, "2.0.0", b"not a component".to_vec(), |_| {});
    let wrong_type = || {
        download_with(URL, "2.0.0", component_of(EVENT_FORM), |manifest| {
            manifest["type"] = "analyzer".into();
        })
    };
    for (download, text) in [
        (broken(), "is not a usable WASM component"),
        (wrong_type(), "does not export the interface"),
    ] {
        for installed in [false, true] {
            let directory = Directory::new();
            if installed {
                directory.install(&grid("1.0.0")).expect("an install");
            }
            let before = directory.files();
            let error = directory.install(&download).expect_err(text);
            assert!(matches!(error, InstallError::Load(_)), "{error}");
            assert!(error.to_string().contains(text), "{error}");
            assert_eq!(directory.names(), vec![GRID; usize::from(installed)]);
            if installed {
                assert_eq!(directory.files(), before);
                assert_eq!(directory.loaded(), only_grid("1.0.0"));
            }
        }
    }
}

#[test]
fn a_host_that_does_not_start_installs_nothing() {
    let directory = Directory::new();
    let host = HostError::Runtime("no 日本語".to_owned());
    let error = install(&grid("1.0.0"), &directory.path, Limits::default(), || {
        Err(&host)
    })
    .expect_err("no host");
    assert!(error.to_string().contains(&host.to_string()), "{error}");
    assert_eq!(directory.names(), [""; 0]);
}

/// The server decides the bytes of the component. Without this rule, they take
/// the place of the manifest that the person accepted.
#[test]
fn a_component_never_replaces_the_manifest_or_the_record() {
    for name in ["plugin.json", "source.json", "./plugin.json"] {
        let directory = Directory::new();
        let download = download_with(URL, "1.0.0", b"{}".to_vec(), |manifest| {
            manifest["entry"] = name.into();
        });
        let error = directory.install(&download).expect_err(name);
        assert!(matches!(error, InstallError::Entry { .. }), "{error}");
        assert_eq!(directory.names(), [""; 0]);
    }
}

/// A file has the name that one of the two renames needs, thus that rename
/// fails. The old copy stays, the error names the file, and the step of the
/// error helps. A file in the place of a folder stops each user, also root, and
/// a recovery does not delete it.
#[test]
fn a_failed_rename_puts_the_old_copy_back() {
    let aside = format!("{OLD_PREFIX}{GRID}");
    // The new name of the installed folder, and the name of the file.
    let cases = [
        // The first rename.
        (None, aside.as_str()),
        // The second rename.
        (Some("renamed"), GRID),
    ];
    for (renamed, name) in cases {
        let directory = Directory::new();
        directory.install(&grid("1.0.0")).expect("an install");
        if let Some(renamed) = renamed {
            let folder = directory.path.join(GRID);
            fs::rename(folder, directory.path.join(renamed)).expect("a new name");
        }
        let file = directory.path.join(name);
        fs::write(&file, "a file").expect("a file");
        let before = directory.files();
        let error = directory.install(&grid("2.0.0")).expect_err(name);
        let step = format!("{}. Move or delete it", file.display());
        assert!(error.to_string().contains(&step), "{error}");
        assert!(matches!(error, InstallError::InTheWay { .. }), "{error}");
        assert_eq!(directory.files(), before, "{name}");
        assert_eq!(directory.loaded(), only_grid("1.0.0"));

        fs::remove_file(&file).expect("the step of the error");
        directory.install(&grid("2.0.0")).expect("an update");
        assert_eq!(directory.loaded(), only_grid("2.0.0"));
    }
}

#[test]
fn a_directory_that_cannot_be_written_gives_its_path() {
    let directory = Directory::new();
    let parent = directory.path.parent().expect("a parent");
    fs::write(parent, "a file").expect("a file in the place of the parent");
    let error = directory.install(&grid("1.0.0")).expect_err("no directory");
    assert!(matches!(error, InstallError::Write { .. }), "{error}");
    let path = directory.path.display().to_string();
    assert!(error.to_string().contains(&path), "{error}");
}

/// Leaves the directory as a crash leaves it during `update`, after the first
/// rename. A crash runs no drop.
fn crash_between_the_renames(directory: &Directory, update: &Download) {
    let name = update.manifest().name();
    let place = Place::find(&directory.path, name, update.source()).expect("a place");
    let new = write(update, &directory.path).expect("a new folder");
    let old = place.old.expect("an installed copy");
    let old = OldCopy::set_aside(old, &directory.path, name).expect("the first rename");
    std::mem::forget((new, old));
}

/// Leaves the directory as a crash leaves it during `update`, after the second
/// rename.
fn crash_after_the_renames(directory: &Directory, update: &Download) {
    crash_between_the_renames(directory, update);
    let names = directory.names();
    let new = names.iter().find(|name| name.starts_with(NEW_PREFIX));
    let new = directory.path.join(new.expect("a new folder"));
    fs::rename(new, directory.path.join(GRID)).expect("the second rename");
}

/// The fate of each folder: the old copy goes back into its place, and the new
/// folder goes away.
#[test]
fn after_a_crash_between_the_two_renames_the_next_start_loads_the_old_copy() {
    for renamed in [None, Some("My Grid 日本語")] {
        let directory = Directory::new();
        directory.install(&grid("1.0.0")).expect("an install");
        if let Some(name) = renamed {
            let folder = directory.path.join(GRID);
            fs::rename(folder, directory.path.join(name)).expect("a new name");
        }
        crash_between_the_renames(&directory, &grid("2.0.0"));
        let names = directory.names();
        assert!(names.iter().all(|name| name.starts_with('.')), "{names:?}");
        assert_eq!(names.len(), 2, "{names:?}");

        assert_eq!(directory.loaded(), only_grid("1.0.0"));
        assert_eq!(directory.names(), [GRID]);
        directory.install(&grid("2.0.0")).expect("an update");
        assert_eq!(directory.loaded(), only_grid("2.0.0"));
    }
}

/// The fate of the folder: the old copy goes away.
#[test]
fn after_a_crash_behind_the_two_renames_the_next_start_loads_the_new_copy() {
    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    crash_after_the_renames(&directory, &grid("2.0.0"));
    assert_eq!(directory.names(), [".nle-old-snap-to-grid", GRID]);
    assert_eq!(directory.loaded(), only_grid("2.0.0"));
    assert_eq!(directory.names(), [GRID]);
}

/// An editor can also install before it loads again.
#[test]
fn an_install_after_a_crash_does_not_need_a_start_before_it() {
    for crash in [crash_between_the_renames, crash_after_the_renames] {
        let directory = Directory::new();
        directory.install(&grid("1.0.0")).expect("an install");
        crash(&directory, &grid("2.0.0"));
        directory.install(&grid("3.0.0")).expect("an update");
        assert_eq!(directory.names(), [GRID]);
        assert_eq!(directory.loaded(), only_grid("3.0.0"));
    }
}

/// The folder of the crash holds a complete plugin, thus only its name stops the
/// load. Each other hidden folder belongs to the person.
#[test]
fn a_temporary_folder_of_a_crash_does_not_load_and_goes_away() {
    let directory = Directory::new();
    fs::create_dir_all(&directory.path).expect("the directory");
    std::mem::forget(write(&grid("1.0.0"), &directory.path).expect("a new folder"));
    for kept in [".git", ".nle", ".my-old-plugin"] {
        install_in(SPAN_FORM, &directory.path.join(kept));
    }
    fs::write(directory.path.join(".nle-new-notes"), "a file").expect("a file");
    assert_eq!(directory.names().len(), 5);

    assert_eq!(directory.loaded(), []);
    assert_eq!(
        directory.names(),
        [".git", ".my-old-plugin", ".nle", ".nle-new-notes"]
    );
}

#[test]
fn a_start_during_an_install_changes_no_folder_of_it() {
    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    let lock = Lock::take(&directory.path).expect("a lock file");
    let lock = lock.expect("a free lock");
    crash_between_the_renames(&directory, &grid("2.0.0"));
    let during = directory.files();
    assert_eq!(directory.loaded(), []);
    assert_eq!(directory.files(), during);

    drop(lock);
    assert_eq!(directory.loaded(), only_grid("1.0.0"));
}

#[test]
fn two_installs_at_the_same_time_are_refused() {
    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    let before = directory.files();
    let lock = Lock::take(&directory.path).expect("a lock file");
    let error = directory
        .install(&grid("2.0.0"))
        .expect_err("a busy directory");
    assert!(matches!(error, InstallError::Busy), "{error}");
    assert_eq!(directory.files(), before);
    drop(lock);
    directory.install(&grid("2.0.0")).expect("an update");
}

/// A directory in the place of the lock file stops the recovery for each user.
#[test]
fn a_recovery_that_fails_shows_each_folder_and_the_next_step() {
    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    crash_between_the_renames(&directory, &grid("2.0.0"));
    let lock = directory.path.join(LOCK_FILE);
    fs::remove_file(&lock).ok();
    fs::create_dir(&lock).expect("a directory");

    assert_each_rest_failed(&directory.load());
}

/// The list of the failed folders holds both rests of a crash between the two
/// renames, each with its next step.
fn assert_each_rest_failed(plugins: &InstalledPlugins) {
    let failed: Vec<(String, &str)> = plugins
        .failed
        .iter()
        .map(|failed| (folder_name(&failed.folder), failed.reason.as_str()))
        .collect();
    let [(new, new_reason), (old, old_reason)] = &failed[..] else {
        panic!("{failed:?}");
    };
    assert!(new.starts_with(NEW_PREFIX), "{new}");
    assert!(new_reason.contains("Delete the folder"), "{new_reason}");
    assert_eq!(old, ".nle-old-snap-to-grid");
    let step = "Rename the folder to `snap-to-grid`";
    assert!(old_reason.contains(step), "{old_reason}");
}

/// The recovery holds the lock, but it cannot rename or delete a folder. Each
/// rest then shows with its next step, and a later start completes the recovery.
#[cfg(unix)]
#[test]
fn a_rest_that_stays_under_the_lock_shows_with_the_next_step() {
    use std::os::unix::fs::PermissionsExt;

    let directory = Directory::new();
    directory.install(&grid("1.0.0")).expect("an install");
    crash_between_the_renames(&directory, &grid("2.0.0"));
    let names = directory.names();
    let new = names.iter().find(|name| name.starts_with(NEW_PREFIX));
    let new = directory.path.join(new.expect("a new folder"));
    let set_mode = |mode| {
        fs::set_permissions(&directory.path, fs::Permissions::from_mode(mode)).expect("a mode");
    };

    // No write: the lock file opens, but no rename and no delete of a folder works.
    set_mode(0o555);
    let probe = directory.path.join("probe");
    if File::create(&probe).is_ok() {
        set_mode(0o755);
        fs::remove_file(&probe).expect("delete the probe");
        eprintln!("skipped: the directory is writable at mode 0555 (running as root)");
        return;
    }
    let plugins = directory.load();
    set_mode(0o755);

    assert_each_rest_failed(&plugins);
    assert!(plugins.loaded.is_empty());
    // The recovery ran under the lock: it deleted the files of the new folder
    // before it failed on the folder.
    assert_eq!(fs::read_dir(&new).expect("the new folder").count(), 0);
    assert_eq!(directory.loaded(), only_grid("1.0.0"));
    assert_eq!(directory.names(), [GRID]);
}

#[test]
fn a_load_with_no_rest_of_a_crash_writes_no_lock_file() {
    let directory = Directory::new();
    install_in(EVENT_FORM, &directory.path.join("by-hand"));
    assert_eq!(directory.loaded().len(), 1);
    assert!(!directory.path.join(LOCK_FILE).exists());
}
