//! The store and the cache.
//!
//! `run` walks the Claude Code store, `<projects>/<folder>/<uuid>.jsonl`, and
//! each machine backup of `~/claude-backups`, which has the same layout. It
//! sends one `Session` event for each transcript. The own sessions do not wait
//! for the backups, because a backup can be on a slow volume. A transcript that did not
//! change since the last run comes from the cache. A transcript that did change
//! is read and extracted again.
//!
//! The cache has one file for each project folder. Two copies of chf can run at
//! the same time and can not corrupt one file, because each write goes to a
//! temporary file first and a `rename` puts it in place. A reader sees the old
//! file or the new file and never half of one.
//!
//! Each backup has its own cache directory, `<cache>/backups/<hash of label>`,
//! because two machines can hold the same project folder name.
//!
//! The cache directory has mode 0700 and each cache file has mode 0600. Claude
//! Code keeps its transcripts at mode 0600, and the cache holds their text. The
//! cache must not be more open than the transcripts.
//!
//! The name of a cache file is a hash of the folder name. A folder name can be
//! 255 bytes long. A suffix such as `.json` or a temporary-file tail can then
//! make the name too long for the file system. A hash has a fixed length.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use claude_transcript::SessionId;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::extract::extract;
use crate::session::Session;

/// The version of the cache file format.
///
/// Add 1 to this number each time the shape of `Session` or of the cache file
/// changes. A cache file with another version counts as empty.
const CACHE_VERSION: u32 = 1;

/// The count of hex digits in the name of a cache file.
const HEX_LEN: usize = 32;

/// The directory of the caches of the backups, inside the cache directory.
const BACKUPS_CACHE_DIR: &str = "backups";

/// The extension of a cache file, with its dot.
const CACHE_SUFFIX: &str = ".json";

/// The extension of a temporary cache file, with its dot.
const TMP_SUFFIX: &str = ".tmp";

/// A temporary file older than this was left by a run that died.
const TMP_MAX_AGE: Duration = Duration::from_mins(10);

/// The mode of the cache directory.
#[cfg(unix)]
const DIR_MODE: u32 = 0o700;

/// The mode of a cache file.
#[cfg(unix)]
const FILE_MODE: u32 = 0o600;

/// The counter that keeps the temporary file names of one process apart.
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// One event of an indexing run.
#[derive(Debug)]
pub enum IndexEvent {
    /// The count of session files found in all stores. Sent once, after the
    /// last listing. The own sessions can come before it. A folder that chf can
    /// not list counts 0.
    Total(usize),
    /// One indexed session. The session of a backup holds the label of the backup.
    Session(Box<Session>),
    /// A transcript that chf can not open or read, or a folder, a store, or the
    /// backups directory that it can not list. A store or a folder that chf can
    /// not list keeps its cache. A store that chf can list but not search counts
    /// as not listed. A transcript that chf can not stat keeps its cache entry.
    Unreadable {
        /// The path of the transcript, of the folder, of the store, or of the
        /// backups directory.
        path: PathBuf,
        /// The text of the io error.
        reason: String,
    },
    /// The last event of a run.
    Done,
}

/// The content of one cache file.
#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    folder: String,
    entries: Vec<CacheEntry>,
}

/// One session in a cache file, with the facts that make it a hit.
#[derive(Serialize, Deserialize)]
struct CacheEntry {
    file: String,
    size: u64,
    mtime_ns: u64,
    session: Session,
}

impl CacheEntry {
    fn key(&self) -> EntryKey {
        (self.file.clone(), self.size, self.mtime_ns)
    }
}

/// The file name, the size, and the mtime in nanoseconds.
type EntryKey = (String, u64, u64);

/// What chf learned about one session file in the store.
struct Candidate {
    id: SessionId,
    path: PathBuf,
    file: String,
    stat: Result<Stat, String>,
}

/// The size and the mtime of a file.
#[derive(Clone, Copy)]
struct Stat {
    size: u64,
    mtime: SystemTime,
}

impl Stat {
    fn mtime_ns(self) -> u64 {
        self.mtime
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
            })
    }
}

/// A project folder of the store and its session files.
struct Folder {
    name: String,
    hex: String,
    /// The session files, or `None` when chf could not list the folder.
    candidates: Option<Vec<Candidate>>,
    newest: SystemTime,
}

/// What `discover` learned about the store.
struct Store {
    folders: Vec<Folder>,
    /// Each store or folder that chf could not list, with the io error text.
    unreadable: Vec<(PathBuf, String)>,
    /// True only when chf listed the store from start to end. A missing own
    /// store counts as listed, because it holds no sessions. A missing backup
    /// does not, because its volume can be not mounted.
    complete: bool,
}

/// A store that the index walks: the own store or one backup.
struct StoreDir {
    /// The label of the backup, or `None` for the own store.
    label: Option<String>,
    /// The `projects` directory of the store.
    projects: PathBuf,
    /// The cache directory of the store, or `None` when chf can not make it.
    cache: Option<PathBuf>,
}

/// Index the own store and the machine backups synchronously. Each event goes
/// to `sink`.
///
/// `home` is the home directory. The own store is `<home>/.claude/projects`.
/// The backups are the ones that `claude_transcript::backups` gives. The run
/// walks the own store first, then each backup in label order. `cache` is the
/// cache directory.
///
/// The run lists the own store and sends its events first. It lists the backups
/// on another thread at the same time, because a backup can be on a slow volume.
/// Thus the own sessions do not wait for a backup. The own store sends one
/// `Unreadable` for each store or folder that chf can not list. Then it sends
/// one `Session` or `Unreadable` for each session file. After the last listing,
/// the run sends one `Total` for all stores. This event can come after some
/// own sessions. Then the backups send their events in the same way. `Done` is
/// the last event. A failure to write the cache is not an event. A `Session` of
/// a backup holds the label of the backup.
///
/// A session id has one session. If more than one store holds a transcript with
/// the same id, the run keeps the first one in this order: the own store, then
/// each backup in label order, and in each store the order of the listing. The
/// own ids claim first, thus the order of the events does not change the rule.
/// `crap` opens the first copy that it can stat in the same order, thus Enter
/// opens the copy that the preview shows. A transcript that chf can not stat
/// does not claim its id, and it is not dropped. `Total` does not count a
/// dropped copy.
///
/// If `claude_transcript::backups` fails, the run sends one `Unreadable` for
/// `~/claude-backups` and goes on with the own store. A backup whose `projects`
/// directory chf can not list sends one `Unreadable` for that directory, and the
/// other stores go on. A missing `projects` directory of a backup counts as a
/// directory that chf can not list.
///
/// The own cache files stay in `cache`. The cache of a backup is the directory
/// `<cache>/backups/<hash of the label>`, thus two stores with the same project
/// folder name keep two cache files. When `claude_transcript::backups` lists the
/// backups, the run removes the cache directory of each backup that is gone.
/// When it fails, the run removes nothing. The cache directories have mode 0700.
///
/// The run removes stale cache files of a store only when it listed the whole
/// store. A folder that chf did not see is not a folder that is gone. A folder
/// that chf can not list keeps its cache file as it is. A store that chf can
/// list but not search counts as not listed. A transcript that chf can not stat
/// keeps its cache entry.
pub fn run(home: &Path, cache: &Path, sink: &(dyn Fn(IndexEvent) + Sync)) {
    run_with(home, cache, &claude_transcript::backups, sink);
}

/// The function that lists the backups of a home directory.
type ListBackups<'a> =
    &'a (dyn Fn(&Path) -> std::io::Result<Vec<claude_transcript::Backup>> + Sync);

/// `run` with the function that lists the backups as a parameter.
///
/// The own store is listed first. The backups are listed on another thread at
/// the same time, and the own sessions go on while that listing runs. A plain
/// thread does the listing, because a rayon worker that waits can pick up a
/// listing that hangs, and then the own folders of that worker never arrive.
fn run_with(
    home: &Path,
    cache: &Path,
    list_backups: ListBackups<'_>,
    sink: &(dyn Fn(IndexEvent) + Sync),
) {
    let own_cache = prepare_cache_dir(cache).then(|| cache.to_path_buf());
    let mut claimed: HashSet<SessionId> = HashSet::new();
    let own = Listing::list(
        vec![StoreDir {
            label: None,
            projects: claude_transcript::projects_dir(home),
            cache: own_cache,
        }],
        Vec::new(),
        &mut claimed,
    );
    let own_total = own.total();
    let backups = std::thread::scope(|scope| {
        let handle = scope.spawn(|| {
            let (stores, unreadable) = backup_stores(home, cache, list_backups);
            let backups = Listing::list(stores, unreadable, &mut claimed);
            sink(IndexEvent::Total(own_total + backups.total()));
            backups
        });
        own.send(sink);
        handle
            .join()
            .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
    });
    backups.send(sink);
    sink(IndexEvent::Done);
}

/// The backups to walk, with their cache directories ready, and what chf could
/// not list. Remove the cache directory of each backup that is gone.
fn backup_stores(
    home: &Path,
    cache: &Path,
    list_backups: ListBackups<'_>,
) -> (Vec<StoreDir>, Vec<(PathBuf, String)>) {
    let backups = match list_backups(home) {
        Ok(backups) => backups,
        Err(error) => {
            let unreadable = vec![(claude_transcript::backups_dir(home), error.to_string())];
            return (Vec::new(), unreadable);
        }
    };
    let backups_cache = cache.join(BACKUPS_CACHE_DIR);
    let live: HashSet<String> = backups
        .iter()
        .map(|backup| folder_hex(OsStr::new(&backup.label)))
        .collect();
    remove_stale_backup_caches(&backups_cache, &live);
    let ready = !backups.is_empty() && prepare_cache_dir(&backups_cache);
    let stores = backups
        .into_iter()
        .map(|backup| {
            let cache = ready
                .then(|| backups_cache.join(folder_hex(OsStr::new(&backup.label))))
                .filter(|dir| prepare_cache_dir(dir));
            StoreDir {
                label: Some(backup.label),
                projects: backup.projects,
                cache,
            }
        })
        .collect();
    (stores, Vec::new())
}

/// What one listing found: the stores, their folders, and what chf could not
/// list. The index is the own store or the backups.
struct Listing {
    stores: Vec<StoreDir>,
    /// Each folder with the index of its store in `stores`.
    folders: Vec<(usize, Folder)>,
    unreadable: Vec<(PathBuf, String)>,
}

impl Listing {
    /// List `stores`, each on its own thread, and clean their caches.
    ///
    /// `unreadable` holds what chf could not list before this call. A transcript
    /// whose id is in `claimed` is dropped. Each other transcript that chf can
    /// stat adds its id to `claimed`.
    fn list(
        stores: Vec<StoreDir>,
        mut unreadable: Vec<(PathBuf, String)>,
        claimed: &mut HashSet<SessionId>,
    ) -> Self {
        let discovered: Vec<Store> = std::thread::scope(|scope| {
            let handles: Vec<_> = stores
                .iter()
                .map(|store_dir| scope.spawn(|| discover(store_dir)))
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
                })
                .collect()
        });
        let mut folders: Vec<(usize, Folder)> = Vec::new();
        for (index, mut store) in discovered.into_iter().enumerate() {
            if let Some(cache) = stores[index].cache.as_deref().filter(|_| store.complete) {
                let live: HashSet<&str> = store.folders.iter().map(|f| f.hex.as_str()).collect();
                clean_cache_dir(cache, &live);
            }
            unreadable.append(&mut store.unreadable);
            folders.extend(store.folders.into_iter().map(|folder| (index, folder)));
        }
        keep_first_copies(&mut folders, claimed);
        Self {
            stores,
            folders,
            unreadable,
        }
    }

    /// The count of session files, without the dropped copies.
    fn total(&self) -> usize {
        self.folders
            .iter()
            .map(|(_, folder)| folder.candidates.as_ref().map_or(0, Vec::len))
            .sum()
    }

    /// Send each `Unreadable` of the listing. Then process the folders, newest
    /// first.
    fn send(mut self, sink: &(dyn Fn(IndexEvent) + Sync)) {
        for (path, reason) in self.unreadable {
            sink(IndexEvent::Unreadable { path, reason });
        }
        self.folders
            .sort_by_key(|(_, folder)| std::cmp::Reverse(folder.newest));
        let stores = &self.stores;
        self.folders.par_iter().for_each(|(index, folder)| {
            let store = &stores[*index];
            process_folder(folder, store.cache.as_deref(), store.label.as_deref(), sink);
        });
    }
}

/// Drop each transcript whose session id is in `claimed`, and add the ids of the
/// others.
///
/// `folders` is in the order of the stores, and in the order of the listing in
/// each store. A transcript that chf could not stat does not claim its id and
/// stays, because `crap` opens the first copy that it can stat.
fn keep_first_copies(folders: &mut [(usize, Folder)], claimed: &mut HashSet<SessionId>) {
    for (_, folder) in folders {
        let Some(candidates) = &mut folder.candidates else {
            continue;
        };
        candidates
            .retain(|candidate| candidate.stat.is_err() || claimed.insert(candidate.id.clone()));
    }
}

/// Run `run` on a new thread and return the receiver of its events.
///
/// `home` and `cache` are the arguments of `run`. A send to a dropped receiver
/// is ignored, so the thread ends its work quietly.
#[must_use]
pub fn spawn(home: PathBuf, cache: PathBuf) -> std::sync::mpsc::Receiver<IndexEvent> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        run(&home, &cache, &|event| {
            let _ = sender.send(event);
        });
    });
    receiver
}

/// List each project folder and stat each session file. This function sends no
/// event. It returns what chf could not list, and whether the listing of the
/// store is complete.
///
/// An own store that does not exist has no sessions, and its listing is
/// complete. A backup that does not exist is not listed, because its volume can
/// be not mounted. Any other error of the store, or an error while chf reads or
/// stats its entries, makes the listing not complete. A store that chf can list
/// but not search counts as not listed. An entry that vanished before its stat
/// is skipped.
fn discover(store_dir: &StoreDir) -> Store {
    let projects = store_dir.projects.as_path();
    let mut store = Store {
        folders: Vec::new(),
        unreadable: Vec::new(),
        complete: true,
    };
    let entries = match fs::read_dir(projects) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && store_dir.label.is_none() => {
            return store;
        }
        Err(error) => {
            store.complete = false;
            store
                .unreadable
                .push((projects.to_path_buf(), error.to_string()));
            return store;
        }
    };
    let mut entry_error = None;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                entry_error.get_or_insert(error.to_string());
                continue;
            }
        };
        let path = entry.path();
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                entry_error.get_or_insert(error.to_string());
                continue;
            }
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let hex = folder_hex(&entry.file_name());
        let candidates = match list_candidates(&path) {
            Ok(candidates) => Some(candidates),
            Err(error) => {
                store.unreadable.push((path, error.to_string()));
                None
            }
        };
        let newest = candidates
            .iter()
            .flatten()
            .filter_map(|candidate| candidate.stat.as_ref().ok())
            .map(|stat| stat.mtime)
            .max()
            .unwrap_or(SystemTime::UNIX_EPOCH);
        store.folders.push(Folder {
            name,
            hex,
            candidates,
            newest,
        });
    }
    if let Some(reason) = entry_error {
        store.complete = false;
        store.unreadable.insert(0, (projects.to_path_buf(), reason));
    }
    store
}

/// The session files directly inside one project folder.
fn list_candidates(folder: &Path) -> std::io::Result<Vec<Candidate>> {
    candidates_from(fs::read_dir(folder)?.map(|entry| entry.map(|entry| entry.path())))
}

/// The session files among `paths`, the entries of one project folder.
/// An entry error ends the listing, so the folder counts as unreadable and
/// keeps its cache file.
fn candidates_from(
    paths: impl IntoIterator<Item = std::io::Result<PathBuf>>,
) -> std::io::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    for path in paths {
        let path = path?;
        let Some(file_name) = path.file_name() else {
            continue;
        };
        let Some(id) = SessionId::from_file_name(file_name) else {
            continue;
        };
        let stat = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => Ok(Stat {
                size: meta.len(),
                mtime: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            }),
            Ok(_) => continue,
            Err(error) => Err(error.to_string()),
        };
        let file = file_name.to_string_lossy().into_owned();
        candidates.push(Candidate {
            id,
            path,
            file,
            stat,
        });
    }
    Ok(candidates)
}

/// Send the sessions of one folder and update its cache file.
///
/// A folder that chf could not list sends nothing, and its cache file stays as
/// it is. `run` already sent the `Unreadable` event of that folder.
///
/// A transcript that chf can not stat sends `Unreadable` and no `Session`. Its
/// old cache entry stays, because a transcript that chf can not stat is not a
/// transcript that is gone.
///
/// `label` is the label of the backup that holds the folder, and each `Session`
/// event of the folder holds it. The cache file never holds it.
fn process_folder(
    folder: &Folder,
    cache: Option<&Path>,
    label: Option<&str>,
    sink: &(dyn Fn(IndexEvent) + Sync),
) {
    let Some(candidates) = &folder.candidates else {
        return;
    };
    let labeled = |event: IndexEvent| match event {
        IndexEvent::Session(mut session) => {
            session.backup = label.map(str::to_owned);
            sink(IndexEvent::Session(session));
        }
        other => sink(other),
    };
    let sink: &(dyn Fn(IndexEvent) + Sync) = &labeled;
    let old = cache
        .map(|cache| load_cache(cache, folder))
        .unwrap_or_default();
    let old_keys: HashSet<EntryKey> = old.iter().map(CacheEntry::key).collect();

    let mut kept: Vec<CacheEntry> = Vec::new();
    let mut misses: Vec<(&Candidate, Stat)> = Vec::new();
    for candidate in candidates {
        let stat =
            match &candidate.stat {
                Ok(stat) => *stat,
                Err(reason) => {
                    sink(IndexEvent::Unreadable {
                        path: candidate.path.clone(),
                        reason: reason.clone(),
                    });
                    kept.extend(old.iter().filter(|entry| entry.file == candidate.file).map(
                        |entry| CacheEntry {
                            file: entry.file.clone(),
                            size: entry.size,
                            mtime_ns: entry.mtime_ns,
                            session: entry.session.clone(),
                        },
                    ));
                    continue;
                }
            };
        let hit = old.iter().find(|entry| {
            entry.file == candidate.file
                && entry.size == stat.size
                && entry.mtime_ns == stat.mtime_ns()
        });
        if let Some(entry) = hit {
            let mut session = entry.session.clone();
            session.path.clone_from(&candidate.path);
            sink(IndexEvent::Session(Box::new(session.clone())));
            kept.push(CacheEntry {
                file: entry.file.clone(),
                size: entry.size,
                mtime_ns: entry.mtime_ns,
                session,
            });
        } else {
            misses.push((candidate, stat));
        }
    }

    let read: Vec<CacheEntry> = misses
        .par_iter()
        .filter_map(|(candidate, stat)| read_candidate(candidate, *stat, sink))
        .collect();
    kept.extend(read);

    let new_keys: HashSet<EntryKey> = kept.iter().map(CacheEntry::key).collect();
    if let Some(cache) = cache {
        if new_keys != old_keys {
            // A failure to write the cache is not an event. The next run tries again.
            let _ = write_cache(cache, folder, kept);
        }
    }
}

/// Read and extract one transcript. Send the `Session` or the `Unreadable` event.
fn read_candidate(
    candidate: &Candidate,
    stat: Stat,
    sink: &(dyn Fn(IndexEvent) + Sync),
) -> Option<CacheEntry> {
    match fs::read(&candidate.path) {
        Ok(bytes) => {
            let session = extract(
                candidate.id.clone(),
                candidate.path.clone(),
                &bytes,
                stat.mtime,
            );
            sink(IndexEvent::Session(Box::new(session.clone())));
            Some(CacheEntry {
                file: candidate.file.clone(),
                size: stat.size,
                mtime_ns: stat.mtime_ns(),
                session,
            })
        }
        Err(error) => {
            sink(IndexEvent::Unreadable {
                path: candidate.path.clone(),
                reason: error.to_string(),
            });
            None
        }
    }
}

/// The entries of the cache file of `folder`. A bad file gives no entries.
fn load_cache(cache: &Path, folder: &Folder) -> Vec<CacheEntry> {
    let Ok(text) = fs::read(cache.join(format!("{}{CACHE_SUFFIX}", folder.hex))) else {
        return Vec::new();
    };
    match serde_json::from_slice::<CacheFile>(&text) {
        Ok(file) if file.version == CACHE_VERSION && file.folder == folder.name => file.entries,
        _ => Vec::new(),
    }
}

/// Write the cache file of `folder` through a temporary file and a rename.
fn write_cache(cache: &Path, folder: &Folder, entries: Vec<CacheEntry>) -> std::io::Result<()> {
    let file = CacheFile {
        version: CACHE_VERSION,
        folder: folder.name.clone(),
        entries,
    };
    let json = serde_json::to_vec(&file).map_err(std::io::Error::other)?;
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let counter = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = cache.join(format!(
        ".{}.{}.{nanos}.{counter}{TMP_SUFFIX}",
        folder.hex,
        std::process::id()
    ));
    let result = write_new_file(&tmp, &json)
        .and_then(|()| fs::rename(&tmp, cache.join(format!("{}{CACHE_SUFFIX}", folder.hex))));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Create `path` with mode 0600 where the platform has modes, and write `bytes`.
fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(FILE_MODE);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)
}

/// Make the cache directory with mode 0700. Give `false` when that fails.
fn prepare_cache_dir(cache: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(DIR_MODE)
            .create(cache)
            .and_then(|()| fs::set_permissions(cache, fs::Permissions::from_mode(DIR_MODE)))
            .is_ok()
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(cache).is_ok()
    }
}

/// Remove the cache directory of each backup that is gone.
///
/// `backups_cache` holds one directory for each backup, named with the hash of
/// its label. A real directory with such a name that is not in `live` goes.
/// Chf touches no other entry, and it follows no symlink.
fn remove_stale_backup_caches(backups_cache: &Path, live: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(backups_cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let is_dir = fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.is_dir());
        if is_dir && is_hex_name(name) && !live.contains(name) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Remove the cache files of folders that are gone and the old temporary files.
/// Touch no other file.
fn clean_cache_dir(cache: &Path, live: &HashSet<&str>) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let remove = if let Some(hex) = cache_file_hex(name) {
            !live.contains(hex)
        } else if is_tmp_name(name) {
            meta.modified()
                .ok()
                .and_then(|mtime| now.duration_since(mtime).ok())
                .is_some_and(|age| age > TMP_MAX_AGE)
        } else {
            false
        };
        if remove {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// True for 32 lowercase hex digits.
fn is_hex_name(text: &str) -> bool {
    text.len() == HEX_LEN
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The hex part of `<32 hex>.json`, else `None`.
fn cache_file_hex(name: &str) -> Option<&str> {
    name.strip_suffix(CACHE_SUFFIX)
        .filter(|hex| is_hex_name(hex))
}

/// True for `.<32 hex>.<pid>.<nanos>.<counter>.tmp`.
fn is_tmp_name(name: &str) -> bool {
    let Some(inner) = name
        .strip_prefix('.')
        .and_then(|rest| rest.strip_suffix(TMP_SUFFIX))
    else {
        return false;
    };
    let parts: Vec<&str> = inner.split('.').collect();
    parts.len() == 4
        && is_hex_name(parts[0])
        && parts[1..]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The first 32 hex digits of the blake3 hash of a folder name.
fn folder_hex(name: &OsStr) -> String {
    #[cfg(unix)]
    let hash = {
        use std::os::unix::ffi::OsStrExt;
        blake3::hash(name.as_bytes())
    };
    #[cfg(not(unix))]
    let hash = blake3::hash(name.to_string_lossy().as_bytes());
    hash.to_hex().chars().take(HEX_LEN).collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::{candidates_from, run_with, IndexEvent};

    /// The longest that the listing of the backups waits for the own session.
    const WAIT_BOUND: Duration = Duration::from_secs(30);

    /// The own sessions arrive while the listing of the backups still runs.
    #[test]
    fn the_own_sessions_do_not_wait_for_the_backups() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let folder = home.path().join(".claude/projects/-Users-someone-project");
        std::fs::create_dir_all(&folder).unwrap();
        let line = r#"{"type":"user","timestamp":"2026-01-01T00:00:00Z","message":{"role":"user","content":"hello"}}"#;
        std::fs::write(
            folder.join("4733ee2a-1ad6-4619-a01a-11840b8e1901.jsonl"),
            format!("{line}\n"),
        )
        .unwrap();

        let (sender, receiver) = mpsc::channel::<()>();
        let receiver = Mutex::new(receiver);
        let arrived = AtomicBool::new(false);
        let list_backups = |_: &std::path::Path| {
            let got = receiver.lock().unwrap().recv_timeout(WAIT_BOUND).is_ok();
            arrived.store(got, Ordering::SeqCst);
            Ok(Vec::new())
        };
        let sink = Mutex::new(sender);
        run_with(home.path(), cache.path(), &list_backups, &|event| {
            if matches!(event, IndexEvent::Session(_)) {
                let _ = sink.lock().unwrap().send(());
            }
        });
        assert!(arrived.load(Ordering::SeqCst), "the own session came late");
    }

    /// An entry error part way through a listing ends the listing, so the
    /// folder counts as unreadable and keeps its cache file.
    #[test]
    fn an_entry_error_ends_the_listing_of_a_folder() {
        let entries = [
            Ok(PathBuf::from("/nonexistent/notes.txt")),
            Err(std::io::Error::other("readdir failed part way")),
        ];
        assert!(candidates_from(entries).is_err());
    }
}
