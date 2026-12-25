//! End-to-end tests for the search of the machine backups in `~/claude-backups`,
//! driving the real binary.
//!
//! Each test builds a `root/` that holds the current user (`home`) and, as
//! siblings, the other accounts. A backup is a directory
//! `home/claude-backups/<user>-<host>-dot-claude/projects/<folder>/<id>.jsonl`.

use crate::common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::json;

/// A session id that tests plant in a backup.
const ID: &str = "11111111-2222-3333-4444-555555555555";
/// A well-formed session id that no test plants.
const MISSING_ID: &str = "99999999-8888-7777-6666-555555555555";
/// The label of the first backup. Its directory is `alice-work-mac-dot-claude`.
const ALICE: &str = "alice-work-mac";
/// The label of a backup that sorts after [`ALICE`].
const BOB: &str = "bob-lab-mac";

/// The exit code for "no session with that id".
const SESSION_NOT_FOUND_EXIT: i32 = 1;
/// The exit code for "the recorded working directory no longer exists".
const DIRECTORY_MISSING_EXIT: i32 = 3;
/// The exit code for "`--user` names no account with a projects tree".
const INVALID_USER_EXIT: i32 = 12;

// These mirror the wire contract of `crap` (see `format_here_output` and
// `format_fork_at_output` in `main.rs`).
const HERE_SENTINEL: &str = "__CRAP_HERE__";
const FORK_AT_SENTINEL: &str = "__CRAP_FORK_AT__";

/// A temp directory of its own for one test. It removes itself on drop.
fn unique_root(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("crap-bk-{tag}-"))
        .tempdir()
        .unwrap()
}

/// The `projects` directory of the backup with `label`.
fn backup_projects(root: &Path, label: &str) -> PathBuf {
    root.join("home/claude-backups")
        .join(format!("{label}-dot-claude"))
        .join("projects")
}

/// The projects tree of the own account.
fn own_projects(root: &Path) -> PathBuf {
    root.join("home/.claude/projects")
}

/// Writes a transcript that records `cwd` for `id` in `<projects>/<folder>`.
fn plant_session(projects: &Path, folder: &str, id: &str, cwd: &Path) {
    let dir = projects.join(folder);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(format!("{id}.jsonl")),
        format!("{{\"cwd\":\"{}\"}}\n", cwd.display()),
    )
    .unwrap();
}

/// Makes a directory under `root` that a session can record as its `cwd`.
fn make_cwd(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `crap <args>` with `HOME` set to `root/home`, from `root/work`.
fn run_crap(root: &Path, args: &[&str]) -> Output {
    let work = root.join("work");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(own_projects(root)).unwrap();
    common::crap_command(&root.join("home"))
        .current_dir(&work)
        .args(args)
        .output()
        .expect("crap binary should run")
}

/// The lines of stdout of a run that must have succeeded.
fn stdout_lines(out: &Output) -> Vec<String> {
    assert!(
        out.status.success(),
        "exit {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone())
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

/// Every file under `dir` with its bytes, sorted by path.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                let bytes = fs::read(&path).unwrap();
                out.push((path, bytes));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out.sort();
    out
}

/// Whether any `<id>.jsonl` exists under the own projects tree.
fn own_tree_has_session(root: &Path, id: &str) -> bool {
    snapshot(&own_projects(root))
        .iter()
        .any(|(path, _)| path.file_name().and_then(|n| n.to_str()) == Some(&format!("{id}.jsonl")))
}

/// Where the binary puts the fork log for `home` (see `dirs::data_dir`).
fn fork_log_path(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/crap/forks.jsonl")
    }
    #[cfg(not(target_os = "macos"))]
    {
        home.join(".local/share/crap/forks.jsonl")
    }
}

/// Plants [`ID`] in the backup `label` with a second, unrelated session beside
/// it, so the check for an unchanged backup covers more than one file.
fn plant_in_backup(root: &Path, label: &str, cwd: &Path) -> PathBuf {
    let projects = backup_projects(root, label);
    plant_session(&projects, "-proj", ID, cwd);
    plant_session(&projects, "-proj", "other-session", cwd);
    projects
}

/// Asserts the import in the own tree is a real file with the bytes of `source`.
fn assert_real_copy(link: &str, root: &Path, source: &Path) {
    let link = Path::new(link);
    assert!(
        link.starts_with(own_projects(root)),
        "the import must live in the own tree, got {}",
        link.display()
    );
    assert!(
        fs::symlink_metadata(link).unwrap().file_type().is_file(),
        "the import of a backup must be a real file, not a symlink"
    );
    assert_eq!(fs::read(link).unwrap(), fs::read(source).unwrap());
}

#[test]
fn plain_resume_finds_a_session_in_a_backup() {
    let tmp = unique_root("plain");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    let projects = plant_in_backup(root, ALICE, &cwd);
    let before = snapshot(&projects);

    let lines = stdout_lines(&run_crap(root, &[ID]));

    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(lines[0], FORK_AT_SENTINEL);
    assert_eq!(lines[1], ID);
    assert!(common::is_generated_fork_id(&lines[2]), "{lines:?}");
    assert_real_copy(
        &lines[3],
        root,
        &projects.join("-proj").join(format!("{ID}.jsonl")),
    );
    assert_eq!(lines[4], cwd.to_str().unwrap());
    assert_eq!(
        snapshot(&projects),
        before,
        "the backup must stay as it was"
    );
}

#[test]
fn here_finds_a_session_in_a_backup() {
    let tmp = unique_root("here");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    let projects = plant_in_backup(root, ALICE, &cwd);
    let before = snapshot(&projects);

    let lines = stdout_lines(&run_crap(root, &["--here", ID]));

    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(lines[0], HERE_SENTINEL);
    assert_eq!(lines[1], ID);
    assert!(common::is_generated_fork_id(&lines[2]), "{lines:?}");
    assert_real_copy(
        &lines[3],
        root,
        &projects.join("-proj").join(format!("{ID}.jsonl")),
    );
    assert_eq!(
        snapshot(&projects),
        before,
        "the backup must stay as it was"
    );
}

/// A transcript with one compaction: `m1`, `m2`, a boundary, a summary, `m3`.
fn compacted_transcript(cwd: &Path) -> String {
    let cwd = cwd.to_str().unwrap();
    let message = |uuid: &str, parent: Option<&str>, kind: &str| {
        json!({
            "parentUuid": parent, "isSidechain": false, "type": kind,
            "message": { "role": kind, "content": format!("text of {uuid}") },
            "uuid": uuid, "timestamp": "2026-11-01T10:00:00.000Z",
            "cwd": cwd, "sessionId": ID, "version": "2.1.318",
        })
    };
    let lines = [
        message("m1", None, "user"),
        message("m2", Some("m1"), "assistant"),
        json!({
            "parentUuid": null, "logicalParentUuid": "m2", "isSidechain": false,
            "type": "system", "subtype": "compact_boundary",
            "content": "Conversation compacted", "level": "info",
            "compactMetadata": { "trigger": "manual", "preTokens": 1000, "postTokens": 500 },
            "uuid": "b1", "timestamp": "2026-11-01T11:00:00.000Z",
            "cwd": cwd, "sessionId": ID, "version": "2.1.318",
        }),
        json!({
            "parentUuid": "b1", "isSidechain": false, "type": "user",
            "message": { "role": "user", "content": "This session is being continued" },
            "isVisibleInTranscriptOnly": true, "isCompactSummary": true,
            "uuid": "s1", "timestamp": "2026-11-01T11:00:01.000Z",
            "cwd": cwd, "sessionId": ID, "version": "2.1.318",
        }),
        message("m3", Some("s1"), "user"),
        message("m4", Some("m3"), "assistant"),
    ];
    lines.iter().map(|line| format!("{line}\n")).collect()
}

#[test]
fn expand_finds_a_session_in_a_backup() {
    let tmp = unique_root("expand");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    let projects = backup_projects(root, ALICE);
    let folder = projects.join("-proj");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join(format!("{ID}.jsonl")),
        compacted_transcript(&cwd),
    )
    .unwrap();
    let before = snapshot(&projects);

    let lines = stdout_lines(&run_crap(root, &["--expand", ID]));

    assert_eq!(lines.len(), 5, "{lines:?}");
    assert_eq!(lines[0], FORK_AT_SENTINEL);
    let import_id = &lines[1];
    assert_ne!(import_id, ID, "an expanded import has an id of its own");
    let import = Path::new(&lines[3]);
    assert!(import.starts_with(own_projects(root)), "{lines:?}");
    assert!(
        fs::symlink_metadata(import).unwrap().file_type().is_file(),
        "the expanded import must be a real file"
    );
    assert_eq!(
        import.file_name().and_then(|n| n.to_str()),
        Some(format!("{import_id}.jsonl").as_str())
    );
    assert_eq!(lines[4], cwd.to_str().unwrap());
    assert_eq!(
        snapshot(&projects),
        before,
        "the backup must stay as it was"
    );
}

#[test]
fn status_finds_a_session_in_a_backup_and_writes_nothing() {
    let tmp = unique_root("status");
    let root = tmp.path();
    let projects = backup_projects(root, ALICE);
    let folder = projects.join("-proj");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join(format!("{ID}.jsonl")),
        "{\"type\":\"assistant\",\"message\":{\"stop_reason\":\"end_turn\",\
         \"content\":[{\"type\":\"text\"}]}}\n",
    )
    .unwrap();
    let before = snapshot(&projects);

    let lines = stdout_lines(&run_crap(root, &["--status", ID]));

    assert_eq!(lines, ["waiting-for-user"]);
    assert!(!own_tree_has_session(root, ID), "status must not import");
    assert_eq!(snapshot(&projects), before);
}

#[test]
fn forks_finds_a_session_in_a_backup_and_writes_nothing() {
    let tmp = unique_root("forks");
    let root = tmp.path();
    let cwd = make_cwd(root, "proj-dir");
    let projects = plant_in_backup(root, ALICE, &cwd);
    let before = snapshot(&projects);

    let out = run_crap(root, &["--forks", ID]);

    // A miss would exit with 1. A session in a backup with no fork log is a success.
    assert!(
        out.status.success(),
        "exit {:?}, stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!own_tree_has_session(root, ID), "forks must not import");
    assert_eq!(snapshot(&projects), before);
}

#[test]
fn forks_counts_a_fork_transcript_in_a_backup_as_saved() {
    const FORK: &str = "aaaaaaaa-0000-4000-8000-00000000000a";
    let tmp = unique_root("forks-saved");
    let root = tmp.path();
    let cwd = make_cwd(root, "proj-dir");
    let projects = plant_in_backup(root, ALICE, &cwd);
    plant_session(&projects, "-proj", FORK, &cwd);
    let log = fork_log_path(&root.join("home"));
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(
        &log,
        format!(
            "{{\"time\":\"2026-10-28T01:00:00Z\",\"source_id\":\"{ID}\",\"fork_id\":\"{FORK}\",\
             \"source_user\":\"home\",\"source_dir\":\"/x\",\"fork_dir\":\"/w/b\",\
             \"kind\":\"here\"}}\n"
        ),
    )
    .unwrap();
    let before = snapshot(&projects);

    let out = run_crap(root, &["--forks", ID]);

    assert!(out.status.success(), "{out:?}");
    let text = testcolor::strip_ansi(&String::from_utf8_lossy(&out.stdout));
    assert!(
        text.contains(&format!("{FORK}  2026-10-28T01:00:00Z  saved      /w/b\n")),
        "{text}"
    );
    assert!(!text.contains("not saved"), "{text}");
    assert_eq!(snapshot(&projects), before);
}

#[test]
fn the_fork_log_names_the_backup_label_as_the_source_user() {
    let tmp = unique_root("log");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    plant_in_backup(root, ALICE, &cwd);

    stdout_lines(&run_crap(root, &["--here", ID]));

    let log = fs::read_to_string(fork_log_path(&root.join("home"))).unwrap();
    let line: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
    assert_eq!(line["source_user"], ALICE);
    assert_eq!(line["source_id"], ID);
}

#[test]
fn the_own_tree_beats_an_account_and_a_backup() {
    let tmp = unique_root("order-own");
    let root = tmp.path();
    let own_cwd = make_cwd(root, "own-cwd");
    plant_session(&own_projects(root), "-proj", ID, &own_cwd);
    plant_session(
        &root.join("other/.claude/projects"),
        "-proj",
        ID,
        &make_cwd(root, "other-cwd"),
    );
    plant_session(
        &backup_projects(root, ALICE),
        "-proj",
        ID,
        &make_cwd(root, "backup-cwd"),
    );

    let lines = stdout_lines(&run_crap(root, &[ID]));

    assert_eq!(lines, [ID, own_cwd.to_str().unwrap()]);
}

#[test]
fn an_account_beats_a_backup() {
    let tmp = unique_root("order-account");
    let root = tmp.path();
    let other_cwd = make_cwd(root, "other-cwd");
    plant_session(
        &root.join("other/.claude/projects"),
        "-proj",
        ID,
        &other_cwd,
    );
    plant_session(
        &backup_projects(root, ALICE),
        "-proj",
        ID,
        &make_cwd(root, "backup-cwd"),
    );

    let lines = stdout_lines(&run_crap(root, &[ID]));

    assert_eq!(lines[0], FORK_AT_SENTINEL);
    assert_eq!(lines[4], other_cwd.to_str().unwrap());
}

#[test]
fn the_first_label_beats_the_second() {
    let tmp = unique_root("order-label");
    let root = tmp.path();
    let alice_cwd = make_cwd(root, "alice-cwd");
    plant_session(
        &backup_projects(root, BOB),
        "-proj",
        ID,
        &make_cwd(root, "bob-cwd"),
    );
    plant_session(&backup_projects(root, ALICE), "-proj", ID, &alice_cwd);

    let lines = stdout_lines(&run_crap(root, &[ID]));

    assert_eq!(lines[0], FORK_AT_SENTINEL);
    assert_eq!(lines[4], alice_cwd.to_str().unwrap());
}

#[test]
fn user_other_and_user_self_do_not_search_the_backups() {
    let tmp = unique_root("user-flag");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    plant_in_backup(root, ALICE, &cwd);
    fs::create_dir_all(root.join("other/.claude/projects")).unwrap();

    for user in ["other", "home"] {
        let out = run_crap(root, &[ID, "--user", user]);
        assert_eq!(
            out.status.code(),
            Some(SESSION_NOT_FOUND_EXIT),
            "--user {user}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn user_ghost_lists_no_backup_label() {
    let tmp = unique_root("user-ghost");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    plant_in_backup(root, ALICE, &cwd);

    let out = run_crap(root, &[ID, "--user", "ghost"]);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(INVALID_USER_EXIT), "{stderr}");
    assert!(!stderr.contains(ALICE), "{stderr}");
    assert!(!stderr.contains("backup"), "{stderr}");
}

#[test]
fn a_backup_session_with_a_missing_directory_gives_the_here_hint() {
    let tmp = unique_root("dir-missing");
    let root = tmp.path();
    let gone = root.join("deleted-cwd");
    plant_session(&backup_projects(root, ALICE), "-proj", ID, &gone);

    let out = run_crap(root, &[ID]);

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(DIRECTORY_MISSING_EXIT), "{stderr}");
    assert!(stderr.contains(&gone.display().to_string()), "{stderr}");
    assert!(stderr.contains(&format!("crap --here {ID}")), "{stderr}");
}

#[test]
fn an_entry_with_another_form_of_name_is_not_a_backup() {
    let tmp = unique_root("odd-names");
    let root = tmp.path();
    let cwd = make_cwd(root, "recorded");
    let backups = root.join("home/claude-backups");
    for name in [
        "alice-dot-claude",
        "alice-work-mac",
        "alice-work-mac-dot-claude.bak",
    ] {
        plant_session(&backups.join(name).join("projects"), "-proj", ID, &cwd);
    }

    let out = run_crap(root, &[ID]);

    assert_eq!(
        out.status.code(),
        Some(SESSION_NOT_FOUND_EXIT),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The detail lines of a miss. A line of a message that `crap` prints under the
/// `Error:` line starts with seven spaces.
const INDENT: &str = "       ";

/// Runs a miss and returns its stderr without the ANSI codes.
fn miss_stderr(root: &Path, args: &[&str]) -> String {
    let out = run_crap(root, args);
    let stderr = testcolor::strip_ansi(&String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(SESSION_NOT_FOUND_EXIT), "{stderr}");
    stderr
}

/// Directories that are sealed with mode 0o000 until the guard drops.
#[cfg(unix)]
struct Sealed(Vec<PathBuf>);

#[cfg(unix)]
impl Sealed {
    /// Seals `dirs`. It returns `None` and restores them when this process can
    /// read through the seal, for example under root.
    fn new(dirs: &[PathBuf]) -> Option<Self> {
        let sealed = Self(dirs.to_vec());
        for dir in dirs {
            set_mode(dir, 0o000);
            if fs::metadata(dir.join("probe")).err().map(|e| e.kind())
                != Some(std::io::ErrorKind::PermissionDenied)
            {
                return None;
            }
        }
        Some(sealed)
    }
}

#[cfg(unix)]
impl Drop for Sealed {
    fn drop(&mut self) {
        for dir in &self.0 {
            set_mode(dir, 0o755);
        }
    }
}

/// Sets the permission bits of `dir`.
#[cfg(unix)]
fn set_mode(dir: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_miss_counts_accounts_and_backups_on_separate_lines() {
    let tmp = unique_root("miss-counts");
    let root = tmp.path();
    for account in ["other", "third"] {
        fs::create_dir_all(root.join(account).join(".claude/projects")).unwrap();
    }
    for label in [ALICE, BOB, "carol-box-mac"] {
        fs::create_dir_all(backup_projects(root, label)).unwrap();
    }

    let stderr = miss_stderr(root, &[MISSING_ID]);

    assert!(
        stderr.contains(&format!(
            "{INDENT}looked under {}\n{INDENT}…and 2 other accounts on this machine\n{INDENT}…and 3 backup directories\n",
            own_projects(root).display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains(ALICE), "a label must not leak: {stderr}");
}

#[test]
fn a_miss_with_one_backup_uses_the_singular() {
    let tmp = unique_root("miss-one");
    let root = tmp.path();
    fs::create_dir_all(backup_projects(root, ALICE)).unwrap();

    let stderr = miss_stderr(root, &[MISSING_ID]);

    assert!(
        stderr.contains(&format!("{INDENT}…and 1 backup directory\n")),
        "{stderr}"
    );
    assert!(!stderr.contains("other account"), "{stderr}");
}

#[test]
fn a_miss_with_no_backups_does_not_say_backup() {
    let tmp = unique_root("miss-none");
    let root = tmp.path();
    fs::create_dir_all(root.join("other/.claude/projects")).unwrap();

    let stderr = miss_stderr(root, &[MISSING_ID]);

    assert!(!stderr.contains("backup"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_miss_with_an_unreadable_backup_names_its_path_and_gives_no_sudo() {
    let tmp = unique_root("miss-sealed");
    let root = tmp.path();
    let projects = backup_projects(root, ALICE);
    fs::create_dir_all(&projects).unwrap();
    let Some(seal) = Sealed::new(std::slice::from_ref(&projects)) else {
        return;
    };

    let stderr = miss_stderr(root, &[MISSING_ID]);
    drop(seal);

    assert!(
        stderr.contains("no readable Claude session found"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "{INDENT}1 directory of your backups cannot be read and was skipped:\n{INDENT}  {}\n",
            projects.display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("sudo"), "{stderr}");
    assert!(!stderr.contains("owner-only"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_forks_miss_with_an_unreadable_backup_names_its_path_and_gives_no_sudo() {
    let tmp = unique_root("forks-miss-sealed");
    let root = tmp.path();
    let projects = backup_projects(root, ALICE);
    fs::create_dir_all(&projects).unwrap();
    let Some(seal) = Sealed::new(std::slice::from_ref(&projects)) else {
        return;
    };

    let stderr = miss_stderr(root, &["--forks", MISSING_ID]);
    drop(seal);

    assert!(
        stderr.contains(&format!(
            "{INDENT}1 directory of your backups cannot be read and was skipped:\n{INDENT}  {}\n",
            projects.display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("sudo"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_miss_with_an_unreadable_folder_in_a_backup_names_the_folder() {
    let tmp = unique_root("miss-folder");
    let root = tmp.path();
    let folder = backup_projects(root, ALICE).join("-sealed");
    fs::create_dir_all(&folder).unwrap();
    let Some(seal) = Sealed::new(std::slice::from_ref(&folder)) else {
        return;
    };

    let stderr = miss_stderr(root, &["--status", MISSING_ID]);
    drop(seal);

    assert!(
        stderr.contains(&format!("{INDENT}  {}\n", folder.display())),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_miss_with_two_unreadable_backups_uses_the_plural() {
    let tmp = unique_root("miss-two");
    let root = tmp.path();
    let dirs = [backup_projects(root, ALICE), backup_projects(root, BOB)];
    for dir in &dirs {
        fs::create_dir_all(dir).unwrap();
    }
    let Some(seal) = Sealed::new(&dirs) else {
        return;
    };

    let stderr = miss_stderr(root, &[MISSING_ID]);
    drop(seal);

    assert!(
        stderr.contains(&format!(
            "{INDENT}2 directories of your backups cannot be read and were skipped:\n{INDENT}  {}\n{INDENT}  {}\n",
            dirs[0].display(),
            dirs[1].display()
        )),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_miss_names_at_most_ten_unreadable_backup_paths() {
    let tmp = unique_root("miss-many");
    let root = tmp.path();
    let dirs: Vec<PathBuf> = (0..12)
        .map(|i| backup_projects(root, &format!("user{i:02}-host")))
        .collect();
    for dir in &dirs {
        fs::create_dir_all(dir).unwrap();
    }
    let Some(seal) = Sealed::new(&dirs) else {
        return;
    };

    let stderr = miss_stderr(root, &[MISSING_ID]);
    drop(seal);

    assert!(
        stderr.contains(&format!(
            "{INDENT}12 directories of your backups cannot be read"
        )),
        "{stderr}"
    );
    let named = stderr
        .lines()
        .filter(|line| line.starts_with(&format!("{INDENT}  {}", root.display())))
        .count();
    assert_eq!(named, 10, "{stderr}");
    assert!(
        stderr.contains(&format!("{INDENT}  …and 2 more\n")),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn the_sudo_commands_name_the_account_and_never_a_backup_label() {
    let tmp = unique_root("miss-both");
    let root = tmp.path();
    let locked = root.join("other/.claude/projects/-locked");
    fs::create_dir_all(&locked).unwrap();
    let projects = backup_projects(root, ALICE);
    fs::create_dir_all(&projects).unwrap();
    let Some(seal) = Sealed::new(&[locked, projects.clone()]) else {
        return;
    };

    let stderr = miss_stderr(root, &[MISSING_ID]);
    drop(seal);

    assert!(stderr.contains("sudo -u other find"), "{stderr}");
    assert!(stderr.contains("sudo -u other cat"), "{stderr}");
    assert!(!stderr.contains(&format!("sudo -u {ALICE}")), "{stderr}");
    assert!(
        stderr.contains("1 project dir under user 'other' is owner-only and was skipped."),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("  {}\n", projects.display())),
        "the backup path is listed without a sudo command: {stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_backups_directory_that_is_a_dangling_symlink_is_named_in_a_miss() {
    let tmp = unique_root("miss-dangling");
    let root = tmp.path();
    fs::create_dir_all(root.join("home")).unwrap();
    let link = root.join("home/claude-backups");
    std::os::unix::fs::symlink(root.join("no-such-volume"), &link).unwrap();

    let stderr = miss_stderr(root, &[MISSING_ID]);

    assert!(
        stderr.contains("no readable Claude session found"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "{INDENT}1 directory of your backups cannot be read and was skipped:\n{INDENT}  {}\n",
            link.display()
        )),
        "{stderr}"
    );
}

#[cfg(unix)]
#[test]
fn a_backup_that_is_a_dangling_symlink_is_named_in_a_miss() {
    let tmp = unique_root("miss-dangling-backup");
    let root = tmp.path();
    let dir = root.join("home/claude-backups");
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join(format!("{ALICE}-dot-claude"));
    std::os::unix::fs::symlink(root.join("no-such-volume"), &link).unwrap();

    let stderr = miss_stderr(root, &[MISSING_ID]);

    assert!(
        stderr.contains("no readable Claude session found"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "{INDENT}1 directory of your backups cannot be read and was skipped:\n{INDENT}  {}\n",
            link.join("projects").display()
        )),
        "{stderr}"
    );
}
