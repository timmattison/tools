//! The tests of the watch. Each test has folders of its own.

use std::fs;

use notify::event::{CreateKind, DataChange, Flag, ModifyKind, RemoveKind};
use notify::Event;
use tempfile::TempDir;
use tokio::time::{interval, sleep, Instant};

use super::*;

/// A started watch of the folder `plugin` of `root`.
async fn watch(root: &TempDir) -> FolderWatch {
    let mut watch = FolderWatch::new(vec![root.path().join("plugin")]);
    start(&mut watch).await;
    watch
}

/// Starts `watch` with no problem.
async fn start(watch: &mut FolderWatch) {
    assert_eq!(watch.start().await, [""; 0]);
}

/// Waits until `watch` tells of the change `what`.
async fn assert_change(watch: &mut FolderWatch, what: &str) {
    tokio::time::timeout(testwait::EVENT_BOUND, watch.changed())
        .await
        .unwrap_or_else(|_| panic!("no notice of {what}"));
}

fn write(path: &Path) {
    fs::write(path, "日本語").expect("a file");
}

#[tokio::test]
async fn the_watch_tells_of_each_change_in_the_folder_and_below_it() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    fs::create_dir_all(plugin.join("dist")).expect("the folders");
    let mut watch = watch(&root).await;
    let component = plugin.join("dist/plugin.wasm");

    write(&plugin.join("plugin.json"));
    assert_change(&mut watch, "a new manifest").await;
    write(&component);
    assert_change(&mut watch, "a new component").await;
    write(&component);
    assert_change(&mut watch, "a new text of the component").await;
    fs::remove_file(&component).expect("no component");
    assert_change(&mut watch, "no component").await;
}

/// `rm -rf dist && mkdir dist` is the usual start of a build.
#[tokio::test]
async fn the_watch_tells_of_a_folder_that_comes_and_goes() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    let mut watch = watch(&root).await;
    for round in ["first", "second"] {
        fs::create_dir(&plugin).expect("the folder");
        assert_change(&mut watch, &format!("the {round} folder")).await;
        start(&mut watch).await;
        write(&plugin.join("plugin.wasm"));
        assert_change(&mut watch, &format!("a file of the {round} folder")).await;
        start(&mut watch).await;
        fs::remove_dir_all(&plugin).expect("no folder");
        assert_change(&mut watch, &format!("the end of the {round} folder")).await;
        start(&mut watch).await;
    }
}

#[tokio::test]
async fn the_watch_waits_for_a_folder_whose_parent_does_not_exist() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("target/release/plugin");
    let mut watch = FolderWatch::new(vec![plugin.clone()]);
    start(&mut watch).await;
    fs::create_dir_all(&plugin).expect("the folders");
    assert_change(&mut watch, "the new parents").await;
    start(&mut watch).await;
    write(&plugin.join("plugin.json"));
    assert_change(&mut watch, "a new manifest").await;
}

/// `nix build` makes a new target for its link at each build.
#[cfg(unix)]
#[tokio::test]
async fn the_watch_tells_of_a_link_with_a_new_target() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().expect("a temporary folder");
    let builds = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    for build in ["old", "new"] {
        fs::create_dir(builds.path().join(build)).expect("a build");
    }
    symlink(builds.path().join("old"), &plugin).expect("a link");
    let mut watch = watch(&root).await;
    let next = root.path().join("next");
    symlink(builds.path().join("new"), &next).expect("a link");
    fs::rename(&next, &plugin).expect("the new link in its place");
    assert_change(&mut watch, "the new link").await;
    start(&mut watch).await;
    write(&builds.path().join("new/plugin.json"));
    assert_change(&mut watch, "a file of the new target").await;
}

/// A build makes a new folder for each version, and points a link above the
/// plugin at the last one.
#[cfg(unix)]
#[tokio::test]
async fn the_watch_tells_of_a_link_above_the_folder_with_a_new_target() {
    use std::os::unix::fs::symlink;

    // `current` is a link to the link `links/stage`, and `links/stage` gets the new target.
    for folder in ["links/stage/plugin", "current/plugin", "current"] {
        let root = tempfile::tempdir().expect("a temporary folder");
        for directory in ["links", "v1/plugin", "v2/plugin"] {
            fs::create_dir_all(root.path().join(directory)).expect("the folders");
        }
        let stage = root.path().join("links/stage");
        symlink("../v1", &stage).expect("a link");
        symlink("links/stage/", root.path().join("current")).expect("a link");
        let mut watch = FolderWatch::new(vec![root.path().join(folder)]);
        start(&mut watch).await;

        fs::remove_file(&stage).expect("no link");
        symlink("../v2", &stage).expect("the new link");
        assert_change(&mut watch, &format!("the new target above {folder}")).await;
        start(&mut watch).await;
        write(&root.path().join("v2/plugin/plugin.wasm"));
        assert_change(&mut watch, &format!("a file of the new target of {folder}")).await;
    }
}

/// A clean build deletes the target of a link, and makes it again later.
#[cfg(unix)]
#[tokio::test]
async fn the_watch_tells_of_a_target_of_a_link_that_a_build_makes_again() {
    use std::os::unix::fs::symlink;

    // The link is `plugin` itself, or the folder above it. The second value is
    // the path from the link to `plugin`.
    for (link, below, relative) in [("plugin", "", true), ("dist", "plugin", false)] {
        let root = tempfile::tempdir().expect("a temporary folder");
        let builds = tempfile::tempdir().expect("a temporary folder");
        let target = builds.path().join("out/dist");
        let folder = target.join(below);
        fs::create_dir_all(&folder).expect("the target");
        let text = if relative {
            // The two temporary folders are in the same directory.
            let name = builds.path().file_name().expect("a name");
            Path::new("..").join(name).join("out/dist")
        } else {
            target.clone()
        };
        symlink(text, root.path().join(link)).expect("a link");
        let mut watch = FolderWatch::new(vec![root.path().join(link).join(below)]);
        start(&mut watch).await;

        fs::remove_dir_all(&target).expect("no target");
        assert_change(&mut watch, &format!("the end of the target of {link}")).await;
        start(&mut watch).await;
        fs::create_dir_all(&folder).expect("the target again");
        assert_change(&mut watch, &format!("the new target of {link}")).await;
        start(&mut watch).await;
        write(&folder.join("plugin.wasm"));
        assert_change(&mut watch, &format!("a file of the new target of {link}")).await;
    }
}

/// A build can make a new tree, and rename it into the place of any directory
/// above the plugin. That rename gives no event inside the old directory.
#[tokio::test]
async fn the_watch_tells_of_a_new_directory_at_each_level_above_the_folder() {
    let folder = Path::new("out/plugins/hide");
    for swapped in ["out/plugins/hide", "out/plugins", "out"] {
        let root = tempfile::tempdir().expect("a temporary folder");
        let plugin = root.path().join(folder);
        fs::create_dir_all(&plugin).expect("the folders");
        let mut watch = FolderWatch::new(vec![plugin.clone()]);
        start(&mut watch).await;

        let new = root.path().join("new");
        let below = folder.strip_prefix(swapped).expect("a part of the folder");
        fs::create_dir_all(new.join(below)).expect("the new folders");
        fs::rename(root.path().join(swapped), root.path().join("old")).expect("no old tree");
        fs::rename(&new, root.path().join(swapped)).expect("the new tree in its place");
        assert_change(&mut watch, &format!("a new {swapped}")).await;
        start(&mut watch).await;
        write(&plugin.join("plugin.wasm"));
        assert_change(&mut watch, &format!("a file below the new {swapped}")).await;
    }
}

/// A link to itself is no folder, and the start of the watch ends.
#[cfg(unix)]
#[tokio::test]
async fn a_link_to_itself_does_not_stop_the_start_of_the_watch() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    symlink("plugin", &plugin).expect("a link");
    let mut watch = watch(&root).await;
    fs::remove_file(&plugin).expect("no link");
    fs::create_dir(&plugin).expect("the folder");
    assert_change(&mut watch, "the folder in place of the link").await;
}

/// A folder inside another development folder keeps the watch of both.
#[tokio::test]
async fn the_watch_of_one_folder_does_not_end_the_watch_of_another_one() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let outer = root.path().join("outer");
    let inner = outer.join("inner");
    fs::create_dir_all(outer.join("dist")).expect("the folders");
    fs::create_dir(&inner).expect("the folder");
    let mut watch = FolderWatch::new(vec![outer.clone(), inner.clone()]);
    start(&mut watch).await;
    write(&outer.join("dist/plugin.wasm"));
    assert_change(&mut watch, "the outer folder").await;
    write(&inner.join("plugin.wasm"));
    assert_change(&mut watch, "the inner folder").await;
}

/// A watcher that tells of no event. It calls the function at the start of each
/// watch, thus a test can change the files at that moment.
struct AtEachWatch<F>(F);

impl<F: FnMut(&Path) -> notify::Result<()>> Watcher for AtEachWatch<F> {
    fn new<E: notify::EventHandler>(_: E, _: notify::Config) -> notify::Result<Self> {
        unreachable!("the test makes the watcher")
    }

    fn watch(&mut self, path: &Path, _: RecursiveMode) -> notify::Result<()> {
        (self.0)(path)
    }

    fn unwatch(&mut self, _: &Path) -> notify::Result<()> {
        unreachable!("no watch ends before its watcher")
    }

    fn kind() -> notify::WatcherKind {
        notify::WatcherKind::NullWatcher
    }
}

/// A build can change the folder during the start of its watch.
#[test]
fn a_change_of_the_folder_during_the_start_is_not_lost() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    fs::create_dir(&plugin).expect("the folder");
    let (changes, seen) = tokio::sync::watch::channel(());

    let mut quiet = AtEachWatch(|_: &Path| Ok(()));
    let (recorded, watched) = watch_folder(&mut quiet, &plugin, &changes);
    watched.expect("a watch");
    assert_eq!(recorded, place(&plugin));
    assert!(!seen.has_changed().expect("a sender"), "nothing changed");

    let mut swap = AtEachWatch(|_: &Path| {
        fs::rename(&plugin, root.path().join("old")).expect("no old folder");
        fs::create_dir(&plugin).expect("the new folder");
        Ok(())
    });
    let (recorded, watched) = watch_folder(&mut swap, &plugin, &changes);
    watched.expect("a watch");
    assert_ne!(recorded, place(&plugin), "the place before the swap");

    let mut delete = AtEachWatch(|_: &Path| {
        fs::remove_dir(&plugin).expect("no folder");
        Err(notify::Error::path_not_found())
    });
    let (_, watched) = watch_folder(&mut delete, &plugin, &changes);
    watched.expect("an absent folder is no problem");
    assert!(seen.has_changed().expect("a sender"), "a deleted folder");
}

/// A watch above the folder gets events of files that are not in the folder. On
/// macOS, it gets each event below that directory.
#[test]
fn the_start_watches_only_the_folder() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let plugin = root.path().join("plugin");
    fs::create_dir(&plugin).expect("the folder");
    let (changes, _seen) = tokio::sync::watch::channel(());
    let mut watched = Vec::new();
    let mut record = AtEachWatch(|path: &Path| {
        watched.push(path.to_path_buf());
        Ok(())
    });
    watch_folder(&mut record, &plugin, &changes)
        .1
        .expect("a watch");
    assert_eq!(watched, [plugin]);
}

/// Gives the directory the mode 0700 again, also after a panic. The drop of the
/// temporary folder needs the right to read the directory.
#[cfg(target_os = "linux")]
struct Readable<'a>(&'a Path);

#[cfg(target_os = "linux")]
impl Drop for Readable<'_> {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(self.0, fs::Permissions::from_mode(0o700)).expect("the rights");
    }
}

/// The owner of a directory with the mode 0311 has the rights that another user
/// has with the mode 0711: search, but no read. Thus that user can open a folder
/// in it, but cannot watch it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_parent_that_the_user_cannot_read_does_not_stop_the_hot_reload() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().expect("a temporary folder");
    let parent = root.path().join("parent");
    let plugin = parent.join("plugin");
    fs::create_dir(&parent).expect("the parent");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o311)).expect("the rights");
    let _readable = Readable(&parent);
    if fs::read_dir(&parent).is_ok() {
        // The user root reads each directory, thus this problem cannot occur.
        return;
    }
    let mut watch = FolderWatch::new(vec![plugin.clone()]);
    start(&mut watch).await;
    fs::create_dir(&plugin).expect("the folder");
    assert_change(&mut watch, "the new folder").await;
    start(&mut watch).await;
    write(&plugin.join("plugin.wasm"));
    assert_change(&mut watch, "a file of the folder").await;
}

/// The user cannot read the folder, thus its watch fails. A build can then put a
/// different directory in its place.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_folder_whose_watch_failed_gives_a_notice_of_a_new_directory() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().expect("a temporary folder");
    let (plugin, old) = (root.path().join("plugin"), root.path().join("old"));
    fs::create_dir(&plugin).expect("the folder");
    fs::set_permissions(&plugin, fs::Permissions::from_mode(0o000)).expect("the rights");
    if fs::read_dir(&plugin).is_ok() {
        // The user root reads each directory, thus this problem cannot occur.
        return;
    }
    let mut watch = FolderWatch::new(vec![plugin.clone()]);
    assert_eq!(watch.start().await.len(), 1, "one problem");
    assert!(!watch.has_new_place().await, "the same directory");
    fs::rename(&plugin, &old).expect("no old folder");
    fs::create_dir(&plugin).expect("the new folder");
    fs::remove_dir(&old).expect("the end of the old folder");
    assert_change(&mut watch, "the new folder").await;
}

/// The load reads the files. If the watch told of a read, each load started the
/// next one.
#[test]
fn a_read_is_no_change() {
    let event = |kind| Event::new(kind);
    for kind in [
        EventKind::Access(AccessKind::Open(AccessMode::Any)),
        EventKind::Access(AccessKind::Read),
        EventKind::Access(AccessKind::Close(AccessMode::Read)),
    ] {
        assert!(!is_change(&event(kind)), "{kind:?}");
    }
    for kind in [
        EventKind::Any,
        EventKind::Create(CreateKind::File),
        EventKind::Modify(ModifyKind::Data(DataChange::Any)),
        EventKind::Remove(RemoveKind::Folder),
        EventKind::Access(AccessKind::Close(AccessMode::Write)),
    ] {
        assert!(is_change(&event(kind)), "{kind:?}");
    }
    // The system lost events, thus each file can be different.
    let lost = event(EventKind::Other).set_flag(Flag::Rescan);
    assert!(is_change(&lost));
}

/// The virtual time from the call of `settle` to its end, when a change comes
/// every 100 ms, `count` times.
async fn settle_time(count: u32) -> Duration {
    let (changes, mut seen) = tokio::sync::watch::channel(());
    tokio::spawn(async move {
        let mut clock = interval(QUIET / 2);
        clock.tick().await;
        for _ in 0..count {
            clock.tick().await;
            changes.send_replace(());
        }
        // The end of the sender is no change.
        sleep(LONGEST_SERIES * 2).await;
    });
    let start = Instant::now();
    settle(&mut seen).await;
    start.elapsed()
}

#[tokio::test(start_paused = true)]
async fn a_series_of_changes_ends_with_a_quiet_time() {
    assert_eq!(settle_time(0).await, QUIET);
    assert_eq!(settle_time(5).await, QUIET / 2 * 5 + QUIET);
}

#[tokio::test(start_paused = true)]
async fn a_folder_that_always_changes_does_not_stop_the_reload() {
    assert_eq!(settle_time(10_000).await, LONGEST_SERIES);
}

#[test]
fn a_folder_with_no_watch_gives_the_fact_and_the_next_step() {
    let error = notify::Error::new(notify::ErrorKind::MaxFilesWatch);
    let text = problem(Path::new("/build/日本語"), &error);
    for part in [
        "/build/日本語",
        "limit reached",
        "can miss a change of a file in it",
        "Then start the editor again",
    ] {
        assert!(text.contains(part), "no {part} in {text}");
    }
}
