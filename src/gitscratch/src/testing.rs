//! Throwaway git repositories with known conflict shapes.
//!
//! Every tool built on `gitscratch` needs the same handful of repositories to
//! test against — a contested region, a stacked branch, a pair of branches that
//! tie on hunks but not on stops — so they live here once instead of being
//! rebuilt per crate and drifting apart.
//!
//! Every repo lives in its own `TempDir`, so concurrent `cargo test` runs (the
//! pre-commit hook's and yours) never share a path. A private path is only half
//! of it, though: a `cargo test` run *from* the pre-commit hook inherits the
//! hook's git environment, which names the developer's real repository, so every
//! spawn here goes through [`childenv::fixture_command`] as well.
//!
//! The same hook exports who is committing, and an identity variable outranks
//! the `user.name` [`TestRepo::init`] configures — so a fixture built under a
//! hand-typed `git commit` would otherwise stamp the developer's own name, and
//! one timestamp, on every commit it makes. The one sweep takes that second set
//! off too, because the rule it applies is the `GIT_` prefix rather than a list
//! of names.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

use crate::repo::Repo;
use crate::scratch::Scratch;

/// A pseudo-terminal of a size that a test chose, for a test of a tool that
/// measures its terminal or that decides color by it.
///
/// Unix only, because `openpty` and a controlling terminal are Unix calls.
#[cfg(unix)]
pub mod pty;

/// The writer of a script that a test runs, with no race against a concurrent
/// fork on Linux.
///
/// Unix only, because the writer is `/bin/sh` and the mode is a Unix mode.
#[cfg(unix)]
pub mod executable;

/// A `git` on `PATH` that logs each call and can pause before a subcommand, so a
/// test sees which git processes a replay starts. `gitscratch` sheds `GIT_*`, so
/// only a `git` on `PATH` sees the calls.
///
/// Unix only, because the shim is a shell script.
#[cfg(unix)]
pub mod git_shim;

/// The name every fixture commit is authored and committed under.
const FIXTURE_USER_NAME: &str = "gitscratch test";

/// The email every fixture commit is authored and committed under.
const FIXTURE_USER_EMAIL: &str = "gitscratch@example.com";

/// The `git config` settings that every fixture repository gets, as
/// `(key, value)` pairs. Both fixture inits apply this one list.
///
/// - `user.email` and `user.name` give each fixture commit an author.
/// - `commit.gpgsign` is `false` because a commit-signing config in the
///   developer's global gitconfig would otherwise make every fixture commit
///   prompt or fail.
/// - `maintenance.auto` is `false` because each `git commit` starts a detached
///   `git maintenance run --auto`. That process holds
///   `.git/objects/maintenance.lock` for some milliseconds after the commit
///   returns, so a test that reads the `.git` directory before and after a run
///   sees a file come and go. `src/kitchen-sync/tests/production-git-env-isolation.rs`
///   and `src/nwt/tests/integration/support/mod.rs` carry the same fix for the same race.
const FIXTURE_CONFIG: [(&str, &str); 4] = [
    ("user.email", FIXTURE_USER_EMAIL),
    ("user.name", FIXTURE_USER_NAME),
    ("commit.gpgsign", "false"),
    ("maintenance.auto", "false"),
];

/// A throwaway repository that deletes itself when dropped.
pub struct TestRepo {
    dir: TempDir,
}

impl TestRepo {
    /// Initialise a repo with `main` checked out and identity configured.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory cannot be created, if `git` is not
    /// installed, or if any of the setup commands fail.
    pub fn init() -> Self {
        let dir = TempDir::new().expect("create temp dir");
        let repo = Self { dir };

        repo.git(&["init", "-q", "-b", "main"]);
        for (key, value) in FIXTURE_CONFIG {
            repo.git(&["config", key, value]);
        }

        repo
    }

    /// The repository's working directory.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Run a git command in the repo, panicking on failure.
    ///
    /// # Panics
    ///
    /// Panics if `git` cannot be spawned or exits non-zero; the panic message
    /// carries the command's stdout and stderr.
    pub fn git(&self, args: &[&str]) -> String {
        self.git_in(self.dir.path(), args)
    }

    fn git_in(&self, cwd: &Path, args: &[&str]) -> String {
        let mut command = childenv::fixture_command("git");
        let output = command
            .args(args)
            .current_dir(cwd)
            // The same immunity the runner has, from the same rule, because a
            // fixture is not exempt from an inherited environment just because
            // it is only building something to test with. A test suite run from
            // inside a git hook inherits a *relative* `GIT_INDEX_FILE`, and a
            // linked worktree's `.git` is a file, so a fixture that keeps it
            // cannot add one at all - it fails before the code under test is
            // ever reached.
            .output()
            .unwrap_or_else(|e| panic!("failed to spawn git {args:?}: {e}"));

        assert!(
            output.status.success(),
            "git {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Run a git command in the repo and hand its outcome back whatever that
    /// outcome is, with `env` applied on top.
    ///
    /// The spawn [`TestRepo::git`] cannot be. That one raises a non-zero exit
    /// as a panic, which is right while a fixture is being built and wrong for
    /// a *control* — a command run to demonstrate that some hazard really is
    /// armed, whose failure is the demonstration and therefore has to come back
    /// to be read rather than be raised.
    ///
    /// It exists so that permission need not be bought by reaching around the
    /// fixture for a raw [`Command`], which is where the scrub gets lost:
    /// `current_dir` does not settle which repository git uses, because
    /// `GIT_DIR` outranks the working directory, so an unscrubbed control run
    /// from a `pre-push` gate, `git bisect run`, `rebase --exec` or a git hook
    /// merges, or commits, in the developer's own repository instead of in the
    /// fixture. This spawn sheds the inherited git environment exactly as
    /// [`TestRepo::git`] does; only the assertion is gone.
    ///
    /// `env` is applied **after** that sweep, and the order is load-bearing: the
    /// rule the sweep applies is the `GIT_` prefix, so a `GIT_TERMINAL_PROMPT`
    /// set beforehand would be taken straight back off by the very call meant to
    /// leave it standing. Anything a control's own assertions depend on goes
    /// here — `GIT_TERMINAL_PROMPT=0` so a command expected to fail fails
    /// instead of stopping on a prompt, `LC_ALL`/`LANG` pinned for a control
    /// that matches git's own words rather than their translation.
    ///
    /// # Panics
    ///
    /// Panics if `git` cannot be spawned at all — most likely because it is not
    /// installed. A non-zero exit is not a panic; it is the answer.
    pub fn try_git(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = childenv::fixture_command("git");
        command.args(args).current_dir(self.dir.path());

        // After the sweep, never before it - see the note above on why the
        // order decides whether a caller's `GIT_`-prefixed variable survives.
        for (name, value) in env {
            command.env(name, value);
        }

        command
            .output()
            .unwrap_or_else(|e| panic!("failed to spawn git {args:?}: {e}"))
    }

    /// Write `contents` to `name` and leave it there uncommitted.
    ///
    /// Dirties the working tree the way a developer mid-edit does - a tracked
    /// file modified, or a new file never added - which is the state a replay
    /// cannot see, because it simulates from HEAD.
    ///
    /// # Panics
    ///
    /// Panics if the fixture file cannot be written.
    pub fn write_file(&self, name: &str, contents: &str) {
        std::fs::write(self.dir.path().join(name), contents).expect("write fixture file");
    }

    /// Write `contents` to `name` and commit it.
    ///
    /// # Panics
    ///
    /// Panics if the fixture file cannot be written or if git fails.
    pub fn commit_file(&self, name: &str, contents: &str, message: &str) {
        self.commit_files(&[(name, contents)], message);
    }

    /// Write every `(name, contents)` pair and land them in one commit, so a
    /// fixture can control whether an edit set arrives as one commit or several.
    ///
    /// # Panics
    ///
    /// Panics if a fixture file cannot be written or if git fails.
    pub fn commit_files(&self, files: &[(&str, &str)], message: &str) {
        for (name, contents) in files {
            self.write_file(name, contents);
            self.git(&["add", name]);
        }
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Commit `contents` under a file name given as raw bytes, and return the
    /// id of the commit that holds it.
    ///
    /// `name` never reaches the filesystem: the blob, the tree and the commit
    /// are written straight into the object database, by `hash-object`,
    /// `mktree` and `commit-tree`. That is not a shortcut, it is the only route
    /// there. A name that is not valid UTF-8 cannot be created on disk on macOS
    /// at all — APFS rejects it with `EILSEQ`, so `std::fs::write` fails before
    /// git is asked anything — and `#[cfg(unix)]` does not rescue an on-disk
    /// fixture either, because macOS *is* unix. The object store has no such
    /// opinion on any platform, which is what makes this portable.
    ///
    /// It is also the honest fixture rather than a contrivance. Git records a
    /// path as bytes, so a repository cloned from a filesystem that does permit
    /// such a name — a latin-1 name on Linux, say — holds exactly what this
    /// builds, and the developer running the replay is on the machine that
    /// cannot spell it.
    ///
    /// The tree record goes in on stdin, which is what lets a byte no `&str`
    /// argument could carry become a path. The commit is parentless and nothing
    /// references it, so it is reachable only by the id returned here.
    ///
    /// # Panics
    ///
    /// Panics if `git` cannot be spawned or any of the three steps fails.
    pub fn commit_file_named_by_bytes(&self, name: &[u8], contents: &str, message: &str) -> String {
        let blob = self.git_with_stdin(&["hash-object", "-w", "--stdin"], contents.as_bytes());

        // `mktree`'s build-tree-entry format: mode, type and object id
        // space-separated, then a tab, then the name. `-z` terminates the
        // record with a NUL instead of a newline, and turns off the quoting git
        // would otherwise apply to the name on the way *in* as well as out.
        let mut record = format!("100644 blob {blob}\t").into_bytes();
        record.extend_from_slice(name);
        record.push(0);
        let tree = self.git_with_stdin(&["mktree", "-z"], &record);

        self.git(&["commit-tree", &tree, "-m", message])
    }

    /// Run a git command in the repo with `stdin` piped to it, panicking on
    /// failure.
    ///
    /// Separate from [`TestRepo::git`] because that one's arguments are `&str`,
    /// and the one thing a fixture cannot say in UTF-8 is a path git records as
    /// bytes. Stdin is the way in that has no such constraint.
    fn git_with_stdin(&self, args: &[&str], stdin: &[u8]) -> String {
        use std::io::Write as _;

        let mut command = childenv::fixture_command("git");
        let mut child = command
            .args(args)
            .current_dir(self.dir.path())
            // The same immunity `git_in` takes, in the same words and for the
            // same reason: a fixture that inherits a redirected `GIT_DIR` or
            // `GIT_INDEX_FILE` writes its objects into the developer's real
            // repository instead of this one. `tests/integration/isolation.rs` reaches this
            // spawn through `commit_file_named_by_bytes`.
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn git {args:?}: {e}"));

        // Taken and dropped, so git sees end-of-input rather than waiting on a
        // pipe this process still holds open.
        child
            .stdin
            .take()
            .expect("git's stdin was piped")
            .write_all(stdin)
            .unwrap_or_else(|e| panic!("failed to write stdin to git {args:?}: {e}"));

        let output = child
            .wait_with_output()
            .unwrap_or_else(|e| panic!("failed to wait for git {args:?}: {e}"));

        assert!(
            output.status.success(),
            "git {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Create `name` at HEAD and check it out.
    ///
    /// # Panics
    ///
    /// Panics if git fails — most likely because `name` already exists.
    pub fn branch(&self, name: &str) {
        self.git(&["checkout", "-q", "-b", name]);
    }

    /// Check `name` out.
    ///
    /// # Panics
    ///
    /// Panics if git fails — most likely because `name` does not exist.
    pub fn checkout(&self, name: &str) {
        self.git(&["checkout", "-q", name]);
    }

    /// Resolve `reference` to its full object id.
    ///
    /// # Panics
    ///
    /// Panics if git fails — most likely because `reference` does not resolve.
    pub fn rev_parse(&self, reference: &str) -> String {
        self.git(&["rev-parse", reference])
    }

    /// Check `branch` out into a second worktree, the way a real developer
    /// juggling several branches would have it.
    ///
    /// # Panics
    ///
    /// Panics if the worktree path is not valid UTF-8 or if git fails — most
    /// likely because `branch` is already checked out somewhere.
    pub fn add_worktree(&self, branch: &str) -> PathBuf {
        let path = self.dir.path().join(format!("wt-{branch}"));
        self.git(&[
            "worktree",
            "add",
            "-q",
            path.to_str().expect("utf-8 worktree path"),
            branch,
        ]);
        path
    }

    /// A bare clone of this fixture, standing on `head`.
    ///
    /// The one repository shape where the cheap questions and the expensive ones
    /// part company. `git worktree add --detach HEAD` succeeds against a bare
    /// repository, so a replay can be run in it and measured exactly as usual,
    /// while `git status` cannot run at all — there is no working tree to take a
    /// status of. A pre-flight that treats an informational query as fatal
    /// therefore refuses a question it could have answered, which is a stricter
    /// failure than the replay it was meant to guard against.
    ///
    /// A clone rather than `git init --bare`, so the branches and the conflict
    /// shape are the fixture's own and the answer can be compared against the
    /// one the same fixture gives through its working tree. It lives in a
    /// temporary directory of its own rather than under the source's worktree,
    /// so it neither dirties the source nor moves the numbers a caller is about
    /// to assert on.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory cannot be created, if either path is
    /// not valid UTF-8, or if git fails — most likely because `head` does not
    /// name a branch of this fixture.
    pub fn bare_clone(&self, head: &str) -> BareRepo {
        let dir = TempDir::new().expect("create temp dir");
        let bare = BareRepo { dir };

        self.git(&[
            "clone",
            "-q",
            "--bare",
            self.dir.path().to_str().expect("utf-8 fixture path"),
            bare.path().to_str().expect("utf-8 bare clone path"),
        ]);
        // A clone copies the source's HEAD, and what makes this shape worth
        // building is standing somewhere specific.
        self.git_in(
            bare.path(),
            &["symbolic-ref", "HEAD", &format!("refs/heads/{head}")],
        );
        // The fixture proves its own premise: a bare HEAD that resolves is the
        // whole point, so a `head` that names nothing fails here rather than
        // surfacing later as a replay that could not start.
        self.git_in(bare.path(), &["rev-parse", "HEAD^{commit}"]);

        bare
    }

    /// A scratch worktree of this fixture, checked out at `at`.
    ///
    /// Deliberately routed through [`Repo::open`] rather than straight at
    /// `Scratch`'s own crate-private constructor, even though this module lives
    /// inside the crate and could reach either. Two reasons, and the second is
    /// the important one.
    /// It spares every consumer the two-step incantation; and it means the
    /// suites exercise the entrance a real consumer is now obliged to use,
    /// rather than a shortcut only in-crate code can spell. A door nothing
    /// knocks on is a door that stops working quietly.
    ///
    /// # Panics
    ///
    /// Panics if the fixture is somehow not a repository, or if git refuses to
    /// add the worktree — most likely because `at` does not name a commit.
    pub fn scratch(&self, at: &str) -> Scratch {
        Repo::open(self.dir.path())
            .expect("a fixture is a git repository")
            .scratch(at)
            .expect("create the scratch worktree")
    }
}

/// A bare repository — refs and objects, and no working tree at all.
///
/// Built by [`TestRepo::bare_clone`], and mirroring [`NotARepo`]'s shape — a
/// `TempDir` behind a `path()` — so a consumer never has to name `tempfile`'s
/// types or remember to keep the guard alive for the right reason.
pub struct BareRepo {
    dir: TempDir,
}

impl BareRepo {
    /// The repository directory, which for a bare repository is the git
    /// directory itself.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

/// A directory that is not inside any git repository, so a tool can be run
/// somewhere it has no question to answer.
///
/// Mirrors [`TestRepo`]'s shape - a `TempDir` behind a `path()` - so a consumer
/// never has to name `tempfile`'s types or remember to keep the guard alive for
/// the right reason.
pub struct NotARepo {
    dir: TempDir,
}

impl NotARepo {
    /// The directory, guaranteed to sit outside every repository.
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}

/// A throwaway directory that is emphatically not a repository.
///
/// The premise is checked rather than assumed: a developer whose `TMPDIR` sits
/// inside a git repository would otherwise get a test that fails somewhere far
/// away from the reason, so the fixture proves its own claim up front and
/// panics with the offending path if it cannot.
///
/// The probe takes the repository scrub like every other spawn here, and for a
/// sharper reason than most: an inherited `GIT_DIR` makes `rev-parse` succeed
/// from *anywhere*,
/// so the check would fail on a perfectly good directory and blame it for the
/// hook's environment.
///
/// # Panics
///
/// Panics if the temporary directory cannot be created, if `git` is not
/// installed, or if the temporary directory turns out to be inside a
/// repository after all.
pub fn not_a_repository() -> NotARepo {
    let dir = TempDir::new().expect("create temp dir");

    let probe = childenv::fixture_command("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(dir.path())
        .output()
        .expect("failed to spawn git rev-parse --git-dir");

    assert!(
        !probe.status.success(),
        "{} is inside a git repository, so it cannot stand in for somewhere that is not: {}",
        dir.path().display(),
        String::from_utf8_lossy(&probe.stdout).trim(),
    );

    NotARepo { dir }
}

#[cfg(unix)]
impl TestRepo {
    /// Make the repository's object database unwritable until the returned
    /// guard is dropped, so any git command that has to add an object fails.
    ///
    /// This is the one cause of a failed commit write that is reachable through
    /// this harness. Signing, hooks and the editor — the other everyday ways a
    /// commit fails to be written — are all pinned off by `Git::safety_config`,
    /// and a scratch worktree does not get an object database of its own: it
    /// writes its objects straight into the developer's real one. Sealing that
    /// database is therefore how a test puts a replay in the state where git
    /// halts the rebase with nothing left to merge and the commit *not*
    /// written.
    ///
    /// Only directories are sealed, and only their write bits, so git can still
    /// read and traverse the store — it simply cannot add to it. Every original
    /// mode is restored on drop, which the temporary directory's own removal
    /// depends on.
    ///
    /// The guard is built before the walk rather than out of what the walk
    /// hands back, and the walk fills the guard's own list. The walk raises
    /// every I/O error as a panic, so a panic partway through it has to unwind
    /// through a live guard: built afterwards, the guard is never built at all
    /// on that path, and the directories stripped up to that point keep the
    /// modes the walk gave them.
    ///
    /// One end still leaves the tree stripped, and it is the end no `Drop` can
    /// reach: a signal that terminates without unwinding. `Ctrl-C` during
    /// `cargo test` is that signal. The repair is
    /// `chmod -R u+w` on the temporary directory the run left behind, and it is
    /// needed before anything can delete that directory — `rm -rf` answers
    /// permission denied on the files and directory not empty on the parents.
    /// Every fixture owns a temporary directory of its own, so such a tree is
    /// litter on the disk rather than a hazard to a later run.
    ///
    /// # Panics
    ///
    /// Panics if the object database cannot be walked or its permissions cannot
    /// be changed.
    #[must_use]
    pub fn seal_object_store(&self) -> SealedObjectStore {
        let mut sealed = SealedObjectStore {
            restore: Vec::new(),
        };
        seal_directories_under(
            &self.dir.path().join(".git").join("objects"),
            &mut sealed.restore,
        );
        sealed
    }
}

/// A repository object database held read-only for as long as this guard lives.
///
/// Built by [`TestRepo::seal_object_store`], which explains what it is for.
#[cfg(unix)]
pub struct SealedObjectStore {
    /// Every directory sealed, with the mode it had beforehand, in walk order.
    restore: Vec<(PathBuf, std::fs::Permissions)>,
}

#[cfg(unix)]
impl Drop for SealedObjectStore {
    fn drop(&mut self) {
        // Exactly the walk, run backwards. The order is not load-bearing -
        // only write bits were ever touched, so traversal never stopped
        // working - but an unwind that mirrors the walk is one less thing to
        // reason about. Best effort: a panic here would replace whatever
        // failure the test was actually reporting.
        for (path, permissions) in self.restore.drain(..).rev() {
            let _ = std::fs::set_permissions(&path, permissions);
        }
    }
}

/// The directory name that makes the seal walk panic, so the guard's own unwind
/// can be pinned.
///
/// The walk raises every I/O error as a panic, and a panic partway through it
/// is the one failure the guard has to survive: the directories already
/// stripped have to come back. Nothing a test can plant on disk makes the walk
/// panic *after* a seal and before its own end. The walk seals a directory only
/// once every directory under it is sealed, so the first failure a planted
/// unreadable directory can raise arrives before anything is stripped, and
/// which of two directories the walk meets first is the file system's choice
/// rather than the test's.
///
/// A directory of this name is therefore the seam. It sits one level above a
/// directory of its own, so the walk seals that one, meets this name on the way
/// back up, and panics with exactly one directory stripped, in every order a
/// file system can hand its entries back in.
///
/// The check exists in this crate's own test build alone, so no consumer's
/// fixture carries it, and no object database git builds holds a directory of
/// this name.
#[cfg(all(unix, test))]
const SEAL_PANIC_DIRECTORY: &str = "gitscratch-seal-panic";

/// Strip the write bits from `path` and every directory beneath it, recording
/// what each one had so the guard can put it back.
#[cfg(unix)]
fn seal_directories_under(path: &Path, restore: &mut Vec<(PathBuf, std::fs::Permissions)>) {
    use std::os::unix::fs::PermissionsExt as _;

    let original = std::fs::metadata(path)
        .unwrap_or_else(|e| panic!("read permissions of {}: {e}", path.display()))
        .permissions();

    // Children before their parent, so the root of the walk is recorded last
    // and the guard's reverse unwind starts there.
    for entry in std::fs::read_dir(path)
        .unwrap_or_else(|e| panic!("list {}: {e}", path.display()))
        .flatten()
    {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            seal_directories_under(&entry.path(), restore);
        }
    }

    // The planted panic, and the seat it has to sit in: after the children of
    // this directory are stripped, so the unwind has something to put back.
    #[cfg(test)]
    assert!(
        !path.ends_with(SEAL_PANIC_DIRECTORY),
        "the seal walk stops at the planted {}, which is how a panic partway \
         through the walk is put under test",
        path.display()
    );

    let mut sealed = original.clone();
    sealed.set_mode(original.mode() & !0o222);
    std::fs::set_permissions(path, sealed)
        .unwrap_or_else(|e| panic!("seal {}: {e}", path.display()));
    restore.push((path.to_path_buf(), original));
}

/// A numbered file with `count` lines, so edits can be placed far enough apart
/// that git's 3-line diff context does not make them overlap by accident.
pub fn numbered_lines(count: usize) -> String {
    (1..=count)
        .map(|n| format!("line{n}\n"))
        .collect::<Vec<_>>()
        .join("")
}

/// Replace the 1-indexed `line` of `numbered_lines`-style content.
///
/// # Panics
///
/// Panics if `line` is zero or beyond the end of `contents`.
pub fn replace_line(contents: &str, line: usize, replacement: &str) -> String {
    let mut lines: Vec<&str> = contents.lines().collect();
    lines[line - 1] = replacement;
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// A branch that rewrites the same region three times, and one that touches it
/// once. Landing the iterated branch second makes each of its three commits
/// collide with the already-squashed change; landing it first means only the
/// single-commit branch has to be replayed.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn contested_region_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_file("shared.txt", &base, "base");

    repo.branch("iterated");
    for revision in 1..=3 {
        let contents = replace_line(&base, CONTESTED_LINE, &format!("iterated-v{revision}"));
        repo.commit_file("shared.txt", &contents, &format!("iterate {revision}"));
    }

    repo.checkout("main");
    repo.branch("single");
    let contents = replace_line(&base, CONTESTED_LINE, "single-edit");
    repo.commit_file("shared.txt", &contents, "single edit");

    repo.checkout("main");
    repo
}

/// `built-on-top` was branched from `groundwork`, not from main - the stacked
/// shape that makes squash merging different from a real merge, because
/// squashing `built-on-top` destroys the commit identity of the `groundwork`
/// commits buried inside it.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn stacked_branches_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_file("shared.txt", &base, "base");

    repo.branch("groundwork");
    let groundwork = replace_line(&base, CONTESTED_LINE, "groundwork-edit");
    repo.commit_file("shared.txt", &groundwork, "groundwork");

    repo.branch("built-on-top");
    let stacked = replace_line(&groundwork, CONTESTED_LINE, "built-on-top-edit");
    repo.commit_file("shared.txt", &stacked, "built on top");

    repo.checkout("main");
    repo
}

/// A stacked branch whose parent landed in `main` as a squash merge.
///
/// `parent` rewrites one line of `shared.txt` in two commits. `main` holds
/// them as one squash commit with a different patch. A plain rebase of either
/// child onto `main` thus replays both commits of `parent` and stops on false
/// conflicts in `shared.txt`.
///
/// `child` adds its own file, so `git rebase --onto main parent` from it is
/// clean. `contested-child` rewrites the line of `stacked.txt` that `main` also
/// rewrote, so `git rebase --onto main parent` from it stops once, in
/// `stacked.txt` only.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn squash_merged_parent_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_files(&[("shared.txt", &base), ("stacked.txt", &base)], "base");

    repo.branch("parent");
    repo.commit_file(
        "shared.txt",
        &replace_line(&base, CONTESTED_LINE, "parent-v1"),
        "parent rewrites line 15",
    );
    repo.commit_file(
        "shared.txt",
        &replace_line(&base, CONTESTED_LINE, "parent-v2"),
        "parent rewrites line 15 again",
    );

    repo.branch("child");
    repo.commit_file("child.txt", "child work\n", "child adds its own file");

    repo.checkout("parent");
    repo.branch("contested-child");
    repo.commit_file(
        "stacked.txt",
        &replace_line(&base, CONTESTED_LINE, "contested-child-edit"),
        "contested-child rewrites line 15 of stacked.txt",
    );

    repo.checkout("main");
    repo.git(&["merge", "-q", "--squash", "parent"]);
    repo.git(&["commit", "-q", "-m", "parent squashed"]);
    repo.commit_file(
        "stacked.txt",
        &replace_line(&base, CONTESTED_LINE, "main-edit"),
        "main rewrites line 15 of stacked.txt",
    );
    repo
}

/// Two branches that make the same two edits, packaged differently: `one` lands
/// both in a single commit, `two` splits them across two commits. Every
/// ordering hand-merges the same two hunks in the same two files, but replaying
/// `two`'s two commits halts the rebase twice where `one`'s single commit halts
/// it once - so the orderings tie on hunks and files while differing on stops.
///
/// That is the shape that catches anything treating equal hunks as equal cost.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn equal_hunks_unequal_stops_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_files(&[("x.txt", &base), ("y.txt", &base)], "base");

    repo.branch("one");
    repo.commit_files(
        &[
            ("x.txt", &replace_line(&base, CONTESTED_LINE, "one-x")),
            ("y.txt", &replace_line(&base, CONTESTED_LINE, "one-y")),
        ],
        "one edits both files at once",
    );

    repo.checkout("main");
    repo.branch("two");
    repo.commit_file(
        "x.txt",
        &replace_line(&base, CONTESTED_LINE, "two-x"),
        "two edits x",
    );
    repo.commit_file(
        "y.txt",
        &replace_line(&base, CONTESTED_LINE, "two-y"),
        "two edits y",
    );

    repo.checkout("main");
    repo
}

/// Two branches that each add a file of their own and touch nothing else, so no
/// ordering conflicts and every ordering genuinely costs zero of everything.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn independent_branches_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_file("shared.txt", &numbered_lines(30), "base");

    repo.branch("alpha");
    repo.commit_file("alpha.txt", "alpha work\n", "alpha work");

    repo.checkout("main");
    repo.branch("beta");
    repo.commit_file("beta.txt", "beta work\n", "beta work");

    repo.checkout("main");
    repo
}

/// A conflict in a file named `日本語.txt` beside one named `readme.md`, on
/// branches named `left-左` and `right-右`.
///
/// Three separate things go wrong with a non-ASCII name, and this one shape is
/// built to expose all three at once rather than needing a fixture apiece.
///
/// **The name has to survive git.** Under git's default `core.quotePath`, a
/// path outside ASCII comes back from `git diff --name-only` C-quoted and
/// octal-escaped - `"\346\227\245\346\234\254\350\252\236.txt"` rather than
/// `日本語.txt` - so a replay that takes git at its word goes looking for a file
/// that does not exist and reports a name nobody typed.
///
/// **The hunk count has to survive it too**, which is why `日本語.txt` is
/// contested in *two* regions while `readme.md` is contested in one. A
/// conflicted file that cannot be read is floored at a single hunk, so a fixture
/// whose real answer were also one would report the right number by accident and
/// let an escaped name hide behind a correct total.
///
/// **The column has to line up.** `readme.md` is 9 bytes, 9 characters and 9
/// terminal columns; `日本語.txt` is 13 bytes, 7 characters and 10 columns. The
/// two names disagree about which is wider depending on which of the three
/// measures you ask for, so a breakdown padded by anything except display width
/// comes out visibly ragged - and, being a pair, they say so on one screen.
///
/// The branch names carry multi-byte characters for the same reason: a branch
/// name is echoed back in the verdict, so it travels the same path a file name
/// does, and mixing scripts within one name catches a truncation that a purely
/// non-ASCII name would not.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn multi_byte_names_repo() -> TestRepo {
    /// The one region `readme.md` is contested in.
    const ASCII_LINE: usize = 15;
    /// The two regions `日本語.txt` is contested in, far enough apart that
    /// git's 3-line diff context cannot merge them into one conflict.
    const WIDE_LINES: [usize; 2] = [5, 25];

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_files(&[("readme.md", &base), ("日本語.txt", &base)], "base");

    // Both branches make the same three edits with different content, so every
    // one of them collides and the two branches are otherwise symmetric.
    for (branch, edit) in [("left-左", "左-edit"), ("right-右", "右-edit")] {
        repo.checkout("main");
        repo.branch(branch);

        let mut wide = base.clone();
        for line in WIDE_LINES {
            wide = replace_line(&wide, line, edit);
        }

        repo.commit_files(
            &[
                ("readme.md", &replace_line(&base, ASCII_LINE, edit)),
                ("日本語.txt", &wide),
            ],
            &format!("{branch} rewrites both files"),
        );
    }

    repo.checkout("main");
    repo
}

/// A conflict in five files whose names a line of git output cannot carry
/// intact, beside a `plain.txt` that it can.
///
/// [`multi_byte_names_repo`] covers the one class `core.quotePath=false` fixes.
/// These are the classes it does not, and they split into two mechanisms that a
/// single fixture is cheaper to hold than two:
///
/// **Git quotes these whatever `core.quotePath` says.** `quote_c_style` escapes
/// a double quote and a backslash independently of that setting - `quotePath`
/// only governs bytes at or above `0x80` - so `back\slash.txt` comes back as
/// `"back\\slash.txt"` and `quo"te.txt` as `"quo\"te.txt"`, wrapped in the
/// quotes git added. Those names open no file on disk.
///
/// **A reader that trims kills the rest.** Nothing quotes a path that merely
/// begins or ends with whitespace, so git hands the real name over and a
/// whitespace-trimming reader is what destroys it. `\u{3000}wide.txt ` opens
/// with an IDEOGRAPHIC SPACE, which Rust's Unicode-aware `str::trim` strips as
/// readily as the ASCII spaces on ` lead.txt` and `trail.txt `.
///
/// Where each name lands in git's byte-sorted output is load-bearing, because a
/// reader can trim per line, or trim the whole of stdout once, or both, and only
/// the middle of the list survives the second. ` lead.txt` sorts first, so its
/// leading space is the first byte of stdout; `\u{3000}wide.txt ` sorts last, so
/// its trailing space is the last. `trail.txt ` sits between them, reachable
/// only by a per-line trim. All three have to come back for the reader to be
/// doing no trimming at all, which is the only thing that is correct.
///
/// Every file is contested in the *same two regions*, for the reason
/// [`multi_byte_names_repo`] contests its wide name twice: a conflicted file
/// that cannot be opened is floored at one hunk, so a one-region fixture would
/// report the right number by accident and let a mangled name pass. Uniformity
/// is the rest of it - the expected answer is "two hunks each", so the only
/// thing a failure can be about is the name.
///
/// Unix-only. A name containing `"` or `\` is illegal on Windows, so the fixture
/// could not be built there to be tested at all.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
#[cfg(unix)]
pub fn awkward_names_repo() -> TestRepo {
    /// The two regions every file is contested in, far enough apart that git's
    /// 3-line diff context cannot merge them into one conflict.
    const CONTESTED_LINES: [usize; 2] = [5, 25];
    /// In git's byte-sorted order, which is what puts a leading space at the
    /// very front of stdout and a trailing one at the very back.
    const AWKWARD_NAMES: [&str; 6] = [
        " lead.txt",
        "back\\slash.txt",
        "plain.txt",
        "quo\"te.txt",
        "trail.txt ",
        "\u{3000}wide.txt ",
    ];

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    let files: Vec<(&str, &str)> = AWKWARD_NAMES
        .iter()
        .map(|name| (*name, base.as_str()))
        .collect();
    repo.commit_files(&files, "base");

    // Both branches rewrite both regions of every file with different content,
    // so all six collide and the two branches are otherwise symmetric.
    for (branch, edit) in [("left", "left-edit"), ("right", "right-edit")] {
        repo.checkout("main");
        repo.branch(branch);

        let mut contested = base.clone();
        for line in CONTESTED_LINES {
            contested = replace_line(&contested, line, edit);
        }

        let files: Vec<(&str, &str)> = AWKWARD_NAMES
            .iter()
            .map(|name| (*name, contested.as_str()))
            .collect();
        repo.commit_files(&files, &format!("{branch} rewrites every file"));
    }

    repo.checkout("main");
    repo
}

/// A conflict in `sub/nested/shared.txt` beside one in `shared.txt`, so a tool
/// can be run from `sub/nested` — a committed subdirectory, two levels down.
///
/// [`Repo::open`] takes whichever directory a tool was run in, which for a
/// developer is hardly ever the repository root, and every other fixture here is
/// only ever opened at its own root. The two ways a subdirectory run goes wrong
/// are both silent, and this shape is built so that each one shows up as a
/// different wrong answer:
///
/// **A name can lose its prefix.** `sub/nested/shared.txt` is how git names the
/// conflicted file, relative to the repository root, and that has to be what a
/// breakdown prints no matter which directory the run started in. A reader that
/// named paths relative to the cwd instead would print `shared.txt` — a real
/// file, in the wrong place, indistinguishable from the root one at a glance.
///
/// **A file can vanish.** `shared.txt` conflicts *outside* the subdirectory the
/// run started in, so anything that scoped git's answers to the cwd — a
/// `diff --relative`, a pathspec of `.` — would drop it from the count entirely
/// and report less work than there is. Both files conflict in the same single
/// region, so the expected answer is one hunk each and the only thing a failure
/// can be about is which files were seen and what they were called.
///
/// Two levels rather than one because a prefix is a path, not a name: a
/// single-component subdirectory cannot distinguish a reader that keeps the whole
/// prefix from one that keeps only its last component.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, the subdirectory not
/// creatable, or a command failing.
pub fn nested_conflict_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;
    /// The conflicted file at the repository root, outside the subdirectory a
    /// run starts in.
    const ROOT_FILE: &str = "shared.txt";
    /// The conflicted file inside it, named with the whole prefix git reports.
    const NESTED_FILE: &str = "sub/nested/shared.txt";

    let repo = TestRepo::init();
    std::fs::create_dir_all(repo.path().join("sub").join("nested"))
        .expect("create the fixture's nested directory");

    let base = numbered_lines(30);
    repo.commit_files(&[(ROOT_FILE, &base), (NESTED_FILE, &base)], "base");

    // Both branches rewrite the same region of both files with different
    // content, so each of them collides and the two branches are otherwise
    // symmetric.
    for (branch, edit) in [("left", "left-edit"), ("right", "right-edit")] {
        repo.checkout("main");
        repo.branch(branch);

        let contested = replace_line(&base, CONTESTED_LINE, edit);
        repo.commit_files(
            &[(ROOT_FILE, &contested), (NESTED_FILE, &contested)],
            &format!("{branch} rewrites both files"),
        );
    }

    repo.checkout("main");
    repo
}

/// A branch that modifies the file main deleted, so replaying `branch` onto
/// `main` is a modify/delete conflict.
///
/// That conflict is the shape for testing what happens when git cannot *write*
/// a commit, because its auto-resolution needs no new object: staging the
/// surviving version of `x.txt` stages a blob the object database already
/// holds. So `git add -A` still succeeds against a sealed object store - see
/// [`TestRepo::seal_object_store`] - the replay gets all the way to
/// `rebase --continue`, and the commit write is the only thing that fails,
/// leaving the resolution staged and the rebase halted with nothing unmerged.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn modify_delete_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_file("x.txt", "base\n", "base");

    repo.branch("branch");
    repo.commit_file("x.txt", "the branch's version\n", "branch modifies x");

    repo.checkout("main");
    repo.git(&["rm", "-q", "x.txt"]);
    repo.git(&["commit", "-q", "-m", "main deletes x"]);

    repo
}

/// Two independent branches, plus a `main` that has moved on since they were
/// cut. Nothing conflicts — each branch owns a file of its own, and main's extra
/// commit touches neither — but neither branch is a fast-forward any more, so
/// replaying one onto `main` has to *write* a commit rather than just move a
/// ref.
///
/// That is what makes a failed commit write observable. The pick applies
/// cleanly, so git has nothing to leave unmerged and nothing to leave staged;
/// when it cannot write the commit it rolls the index back and reschedules the
/// pick. The rebase is then halted with nothing unmerged and nothing dirty
/// anywhere — a state that uncommitted content alone cannot tell apart from a
/// commit that genuinely became empty. Seal the object database with
/// [`TestRepo::seal_object_store`] to reach it.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn branches_behind_main_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_file("shared.txt", &numbered_lines(30), "base");

    repo.branch("alpha");
    repo.commit_file("alpha.txt", "alpha work\n", "alpha work");

    repo.checkout("main");
    repo.branch("beta");
    repo.commit_file("beta.txt", "beta work\n", "beta work");

    repo.checkout("main");
    repo.commit_file("main.txt", "main moved on\n", "main moves ahead");

    repo
}

/// [`branches_behind_main_repo`]'s shape with the branch's work moved into two
/// paths git will not hand back verbatim: `café.txt`, which git C-quotes into
/// `"caf\303\251.txt"` whenever it prints a path on a line of its own, and
/// ` leading space.txt`, which git prints as it is but which any trimming of
/// that line silently shortens.
///
/// Both are here because a replay classifies a halt from the paths git prints,
/// and a name it prints wrongly is a name the classification reasons about
/// wrongly. The empty-commit probe used to feed those paths back to git as
/// pathspecs, where a mangled spelling matched nothing and a commit whose work
/// is nowhere in the new base read as a commit that adds nothing to it; it now
/// intersects two path lists in Rust, so the two lists are mangled the same way
/// and the intersection survives. What this fixture pins today is the whole
/// answer, end to end: such a commit must never be called empty, and the names
/// the refusal shows must be the names the developer gave.
///
/// Neither name is plainly spelled, deliberately: one ordinary path in the same
/// commit comes back matching, the probe finds *its* work missing and refuses on
/// that alone, and the silence of the other two never shows.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn branches_behind_main_with_quoted_and_space_led_paths_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_file("shared.txt", &numbered_lines(30), "base");

    repo.branch("branch");
    repo.commit_files(
        &[
            ("café.txt", "the branch's work\n"),
            (" leading space.txt", "more of the branch's work\n"),
        ],
        "branch work",
    );

    repo.checkout("main");
    repo.commit_file("main.txt", "main moved on\n", "main moves ahead");

    repo
}

/// [`branches_behind_main_repo`]'s shape with the branch's work moved into a
/// path git hands back verbatim and then reads back as something else entirely:
/// `:/foo.txt`, a `foo.txt` inside a directory literally named `:`.
///
/// Nothing is lost on the way out here — the name is plain ASCII, so git neither
/// quotes it nor leaves anything for a trim to eat — and that is the point. The
/// mangling happens on the way back in, because a pathspec is not a path: a
/// leading `:` is pathspec magic, and `:/` specifically means *from the top of
/// the working tree*. Handed back as a pathspec the name therefore asks about
/// the root `foo.txt` instead of the one the commit added, and `foo.txt` at the
/// root is exactly what this fixture puts there — committed in the base, touched
/// by neither side afterwards, and so identical in the replayed commit and the
/// new base. A probe built that way gets an empty diff back, the honest answer
/// about the *other* file, and reads it as yes.
///
/// That points the opposite way from the quoted names in
/// [`branches_behind_main_with_quoted_and_space_led_paths_repo`], which is why
/// it is worth a fixture of its own. A pathspec that matches nothing can only
/// grow the set of paths a probe finds missing, and a bigger set only ever
/// produces a refusal nobody needed; a pathspec that matches the *wrong* file
/// shrinks that set to empty, which is a commit reclassified as adding nothing
/// to the new base, skipped, and gone.
///
/// The empty-commit probe no longer builds a pathspec out of a name git printed,
/// so the trap this shape was built for is disarmed at the source. The fixture
/// stays because the answer it asks for stays: a commit that adds a file the new
/// base has never seen is not an empty commit, whatever a name inside it reads
/// as somewhere else.
///
/// The branch's commit touches no plainly-spelled path at all, for the same
/// reason that one does not: one ordinary file alongside comes back matching,
/// the probe finds *its* work missing and refuses on that alone, and the magic
/// name's silence never shows.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, the `:` directory or
/// the file inside it not writable, or a command failing.
pub fn branches_behind_main_with_a_pathspec_magic_path_repo() -> TestRepo {
    // The file the branch adds, and - at the repository root, where `:/` sends
    // anything that reads the name as magic - the decoy that answers for it.
    const DECOY: &str = "foo.txt";
    const MAGIC_DIRECTORY: &str = ":";

    let repo = TestRepo::init();
    repo.commit_files(
        &[
            ("shared.txt", &numbered_lines(30)),
            (DECOY, "the file pathspec magic answers about instead\n"),
        ],
        "base",
    );

    repo.branch("branch");
    // Not `commit_files`: it would neither make the `:` directory nor stage what
    // landed in it, because it stages by handing the name to `git add`, where a
    // leading `:` is read as magic exactly as it is everywhere else. Staging
    // this file needs the same literal reading the code under test needs.
    std::fs::create_dir(repo.path().join(MAGIC_DIRECTORY)).expect("create the ':' directory");
    std::fs::write(
        repo.path().join(MAGIC_DIRECTORY).join(DECOY),
        "the branch's work\n",
    )
    .expect("write fixture file");
    let magic_path = format!("{MAGIC_DIRECTORY}/{DECOY}");
    repo.git(&["--literal-pathspecs", "add", "--", &magic_path]);
    repo.git(&["commit", "-q", "-m", "branch work"]);

    repo.checkout("main");
    repo.commit_file("main.txt", "main moved on\n", "main moves ahead");

    repo
}

/// [`branches_behind_main_repo`]'s shape with the branch's work moved into a
/// submodule pointer, in a repository that sets `diff.ignoreSubmodules=all`.
///
/// A submodule is a `.gitmodules` entry beside a gitlink, and a commit that
/// moves the submodule on changes the gitlink and nothing else. Git reports
/// that path from `diff-tree`, which is plumbing, and hides it from `git diff`,
/// which is porcelain and reads `diff.ignoreSubmodules`. So a probe that asks
/// one command which paths the commit touched and the other command whether the
/// new base holds them reads one tree under two sets of rules: the first
/// command finds work, the second finds none, and a commit whose pointer is
/// nowhere in the new base looks like a commit that adds nothing to it.
///
/// The setting lives in this fixture's own configuration rather than in the
/// developer's `~/.gitconfig`, so the hazard is armed on every machine and on
/// none of them by accident. A local key outranks a global one, so a developer
/// who already sets it gets the same fixture as one who does not.
///
/// The bump commit touches the gitlink alone, deliberately. `.gitmodules` goes
/// into the base commit with the pointer's first value, exactly as a real
/// superproject records a submodule once and moves it afterwards - and a
/// `.gitmodules` in the bump commit would be an ordinary file the porcelain
/// reports whatever the setting says, so it would carry the refusal on its own
/// and the pointer's silence would never show.
///
/// The two values the pointer takes are commits of this repository's own object
/// database, made with `commit-tree` on an empty tree and referenced by nothing
/// else. Git records a gitlink as an opaque commit id and never resolves it, so
/// no second repository has to be cloned, kept alive, or reached over the file
/// protocol - and a scratch worktree gets no submodule checked out in any case,
/// which is the repository the probes actually run in.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn branches_behind_main_with_a_submodule_pointer_bump_repo() -> TestRepo {
    /// Where the submodule sits in the superproject, named distinctly enough
    /// that a test can look for it in a message.
    const SUBMODULE_PATH: &str = "vendored";
    /// The mode git records a gitlink under.
    const GITLINK_MODE: &str = "160000";

    let repo = TestRepo::init();
    // The hostile setting, armed here rather than inherited, so this fixture
    // reproduces the hazard on a machine whose developer has never heard of it.
    repo.git(&["config", "diff.ignoreSubmodules", "all"]);

    // An empty tree, and two commits on it to stand for the submodule's own
    // history. The messages differ, so the two ids differ.
    let empty_tree = repo.git_with_stdin(&["mktree"], b"");
    let before = repo.git(&["commit-tree", &empty_tree, "-m", "the submodule, before"]);
    let after = repo.git(&["commit-tree", &empty_tree, "-m", "the submodule, after"]);

    repo.write_file("shared.txt", &numbered_lines(30));
    repo.write_file(
        ".gitmodules",
        &format!(
            "[submodule \"{SUBMODULE_PATH}\"]\n\tpath = {SUBMODULE_PATH}\n\turl = \
             ../{SUBMODULE_PATH}\n"
        ),
    );
    repo.git(&["add", "shared.txt", ".gitmodules"]);
    // `git add` cannot stage a gitlink for a submodule that was never cloned,
    // so the index entry is written directly. Nothing has to exist on disk at
    // `SUBMODULE_PATH` for that, and nothing does.
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("{GITLINK_MODE},{before},{SUBMODULE_PATH}"),
    ]);
    repo.git(&["commit", "-q", "-m", "base"]);

    repo.branch("branch");
    repo.git(&[
        "update-index",
        "--cacheinfo",
        &format!("{GITLINK_MODE},{after},{SUBMODULE_PATH}"),
    ]);
    repo.git(&["commit", "-q", "-m", "branch moves the submodule on"]);

    repo.checkout("main");
    repo.commit_file("main.txt", "main moved on\n", "main moves ahead");

    repo
}

/// A branch whose first commit arrives at content `main` has since reached by a
/// different route, followed by a second commit that is real work. Replaying the
/// branch onto `main` empties that first commit while the second one still has
/// to survive — the legitimate half of the halt that a commit git could not write
/// shares.
///
/// The *different route* is what makes the shape work. `main` walks
/// `x1 -> x2 -> x3` in two commits and the branch jumps `x1 -> x3` in one, so no
/// commit on either side shares a patch id with a commit on the other. Without
/// that, git recognises the branch's commit as already upstream and drops it
/// before the rebase ever halts; with it, the commit applies, produces exactly
/// what HEAD already holds, and git stops on it.
///
/// `y.txt` is untouched by `main` and rewritten by the branch's second commit,
/// so a replay that walks the whole rebase leaves `x.txt` at `x3` and `y.txt` at
/// `y2`, and one that gave up somewhere in the middle does not.
///
/// Reaching the stop still takes `--empty=stop` on git's command line — see the
/// test that uses this repo for why nothing else gets there.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn commit_emptied_by_main_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_files(&[("x.txt", "x1\n"), ("y.txt", "y1\n")], "base");

    repo.branch("branch");
    repo.commit_file("x.txt", "x3\n", "branch jumps x straight to x3");
    repo.commit_file("y.txt", "y2\n", "branch's real work on y");

    repo.checkout("main");
    repo.commit_file("x.txt", "x2\n", "main steps x to x2");
    repo.commit_file("x.txt", "x3\n", "main steps x to x3");

    repo
}

/// A branch that shares no history at all with `main`: `unrelated` is a root
/// commit of its own, and replaying it onto `main` replays that root commit.
///
/// A root commit is the one shape the empty-commit probe reads through a flag
/// rather than through a path. `git diff-tree` prints no path at all for a commit
/// with no parent unless it is asked for `--root`, so a probe that leaves the
/// flag off finds an empty touched set, reads the halt as a commit that changes
/// nothing, and `rebase --skip` drops the whole history the replay was asked to
/// measure.
///
/// The two histories name their files differently — `main.txt` and
/// `unrelated.txt` — so the pick applies cleanly rather than colliding. That is
/// what puts the halt on the probe rather than on a conflict: seal the object
/// database with [`TestRepo::seal_object_store`] and git rolls the index back,
/// leaving the rebase halted with nothing unmerged and nothing dirty, exactly as
/// [`branches_behind_main_repo`] does.
///
/// `git checkout --orphan` is what builds the second history. It starts a branch
/// with no parent and keeps the index and the working tree of the branch it left,
/// so `git rm -r -f .` empties both and the commit that follows carries a tree of
/// its own.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn unrelated_histories_repo() -> TestRepo {
    let repo = TestRepo::init();
    repo.commit_file("main.txt", &numbered_lines(30), "base");

    repo.git(&["checkout", "-q", "--orphan", "unrelated"]);
    repo.git(&["rm", "-r", "-q", "-f", "."]);
    repo.commit_file(
        "unrelated.txt",
        "the other history's work\n",
        "the unrelated history's own work",
    );

    repo.checkout("main");
    repo
}

/// Two branches that both rewrite the same line, so the simulation is
/// guaranteed to actually conflict and resolve rather than no-op.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn conflicting_repo() -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    let base = numbered_lines(30);
    repo.commit_file("shared.txt", &base, "base");

    repo.branch("left");
    repo.commit_file(
        "shared.txt",
        &replace_line(&base, CONTESTED_LINE, "left-edit"),
        "left work",
    );

    repo.checkout("main");
    repo.branch("right");
    repo.commit_file(
        "shared.txt",
        &replace_line(&base, CONTESTED_LINE, "right-edit"),
        "right work",
    );

    repo.checkout("main");
    repo
}

/// The branch [`default_branch_choice_repo`] leaves checked out, and the one it
/// builds the two candidates to be measured against.
///
/// Neither `main` nor `master`, deliberately: a fixture whose HEAD sat on a
/// candidate would let a tool that measured HEAD against itself pass.
pub const CHOICE_HEAD_BRANCH: &str = "work";

/// The branch [`default_branch_choice_repo`] starts every other branch from.
///
/// It exists because [`TestRepo::init`] names the unborn branch `main`, and a
/// fixture asked for no `main` must not have one. Committing onto a branch of
/// this name instead leaves `main` unborn, so each candidate is created only
/// when it was asked for, and none has to be deleted afterwards.
const CHOICE_BASE_BRANCH: &str = "base";

/// A repository holding exactly the default-branch candidates in `candidates`,
/// with [`CHOICE_HEAD_BRANCH`] checked out.
///
/// The two candidates differ in the *answer* they produce, not only in the name
/// a run prints: replaying `work` onto `main` is clean, and replaying it onto
/// `master` conflicts. So the exit code alone says which branch a run measured,
/// and a tool that named one candidate while measuring the other is caught by
/// the number rather than by the words.
///
/// `candidates` may name `main`, `master`, both, or neither. Any other name is
/// ignored, since the choice being tested has only those two candidates in it.
///
/// # Panics
///
/// Panics if the repository cannot be built — git missing, or a command failing.
pub fn default_branch_choice_repo(candidates: &[&str]) -> TestRepo {
    const CONTESTED_LINE: usize = 15;

    let repo = TestRepo::init();
    repo.branch(CHOICE_BASE_BRANCH);
    let base = numbered_lines(30);
    repo.commit_file("shared.txt", &base, "base");

    repo.branch(CHOICE_HEAD_BRANCH);
    repo.commit_file(
        "shared.txt",
        &replace_line(&base, CONTESTED_LINE, "work-edit"),
        "work",
    );

    if candidates.contains(&"main") {
        repo.checkout(CHOICE_BASE_BRANCH);
        repo.branch("main");
        // Somewhere else entirely, so replaying `work` onto `main` is clean.
        repo.commit_file("elsewhere.txt", "main moved on\n", "main moves ahead");
    }

    if candidates.contains(&"master") {
        repo.checkout(CHOICE_BASE_BRANCH);
        repo.branch("master");
        // The same line `work` rewrote, so replaying `work` onto `master` halts.
        repo.commit_file(
            "shared.txt",
            &replace_line(&base, CONTESTED_LINE, "master-edit"),
            "master moves ahead",
        );
    }

    repo.checkout(CHOICE_HEAD_BRANCH);
    repo
}

/// The name the detached-git-directory fixtures give the work tree, one level
/// under the temporary directory so the "beside" shape has room for a sibling.
const DETACHED_WORK_TREE: &str = "home";

/// The one tracked file the detached-git-directory fixtures commit, so the
/// repository has a HEAD and `git worktree add` has a commit to branch from.
const DETACHED_TRACKED_FILE: &str = "dotfile.txt";

/// A repository whose git directory is detached from its work tree, the way
/// `yadm` keeps a directory of dotfiles.
///
/// `yadm` puts the git directory at `~/.local/share/yadm/repo.git`, names
/// `$HOME` as the work tree through `core.worktree`, and leaves no `.git` entry
/// anywhere. A search that walks the file system upward for a `.git` entry
/// therefore finds no repository at all, in `$HOME` and in the git directory
/// alike. Only git knows the layout, so only git can answer which repository a
/// directory belongs to.
///
/// The fixture comes in two shapes, because git answers one question
/// differently between them. [`DetachedGitDirRepo::nested`] puts the git
/// directory inside the work tree, which is what `yadm` does, and git reports
/// `--is-inside-work-tree` as true from there.
/// [`DetachedGitDirRepo::beside`] puts the git directory outside the work tree,
/// and git reports `--is-inside-work-tree` as false and `--is-inside-git-dir`
/// as true from the same spot. Code that reads either answer therefore needs
/// both shapes to prove itself.
///
/// Everything lives inside one `TempDir`, which deletes itself when the fixture
/// drops, so concurrent `cargo test` runs never share a path.
pub struct DetachedGitDirRepo {
    dir: TempDir,
    work_tree: PathBuf,
    git_dir: PathBuf,
}

impl DetachedGitDirRepo {
    /// Build the shape `yadm` builds: the git directory sits inside the work
    /// tree, at the path `yadm` uses.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory cannot be created, if `git` is not
    /// installed, or if any of the setup commands fail.
    pub fn nested() -> Self {
        Self::init(".local/share/yadm/repo.git")
    }

    /// Build the shape that keeps the git directory outside the work tree, so
    /// the two are siblings and neither one contains the other.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory cannot be created, if `git` is not
    /// installed, or if any of the setup commands fail.
    pub fn beside() -> Self {
        Self::init("../data/repo.git")
    }

    /// The work tree, which stands in for `$HOME`.
    pub fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    /// The git directory, which stands in for `~/.local/share/yadm/repo.git`.
    ///
    /// This is also the path git gives as the main worktree of the repository.
    /// Git names the main worktree by taking the common git directory and
    /// removing a trailing `/.git`, and a detached git directory carries no
    /// such suffix.
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    /// Check a new `branch` out into a linked worktree at `path`, and hand
    /// `path` back.
    ///
    /// Put `path` inside the fixture's own temporary directory. The temporary
    /// directory deletes everything under it on drop, and a worktree left
    /// outside it survives the fixture.
    ///
    /// # Panics
    ///
    /// Panics if `path` is not valid UTF-8 or if git fails — most likely
    /// because `branch` already exists.
    pub fn add_worktree(&self, path: &Path, branch: &str) -> PathBuf {
        self.git(&[
            "worktree",
            "add",
            "-q",
            "-b",
            branch,
            path.to_str().expect("utf-8 worktree path"),
        ]);
        path.to_path_buf()
    }

    /// Run a git command against the fixture, with the work tree and the git
    /// directory named on the command line.
    ///
    /// Naming both is the only way in. The work tree holds no `.git` entry, so
    /// git discovers nothing from the directory it runs in.
    ///
    /// # Panics
    ///
    /// Panics if `git` cannot be spawned or exits non-zero; the panic message
    /// carries the command's stdout and stderr.
    pub fn git(&self, args: &[&str]) -> String {
        let git_dir = format!("--git-dir={}", self.git_dir.display());
        let work_tree = format!("--work-tree={}", self.work_tree.display());
        let mut all = vec![git_dir.as_str(), work_tree.as_str()];
        all.extend_from_slice(args);
        self.run(&self.work_tree, &all)
    }

    /// Build the layout with the git directory at `git_dir`, a path relative to
    /// the work tree.
    fn init(git_dir: &str) -> Self {
        let dir = TempDir::new().expect("create temp dir");
        // Before anything else, and before this fixture makes a git directory
        // of its own. The fixture leaves no `.git` entry, so a tool that walks
        // upward for one finds whatever stands above the temporary directory.
        // A repository up there becomes the root such a tool works in, and
        // `nodenuke` deletes every `node_modules`, `.next`, `.open-next` and
        // `.turbo` directory below its root. `TempDir` reads `TMPDIR`, so a
        // `TMPDIR` inside a checkout aims every guard built on this fixture at
        // that checkout.
        if let Some(repository) = ancestor_repository(dir.path()) {
            panic!(
                "the temporary directory {} sits inside the git repository at {}. \
                 A tool built on this fixture walks upward for a .git entry, finds \
                 that repository, and works there. Some of those tools delete files. \
                 Point TMPDIR at a directory that no repository holds.",
                dir.path().display(),
                repository.display(),
            );
        }
        let work_tree = dir.path().join(DETACHED_WORK_TREE);
        // `..` in the "beside" shape climbs back to the temporary directory, so
        // both shapes are one join from the work tree. Nothing normalises the
        // result, and nothing needs to: git accepts the path as it is, and the
        // fixture compares its own paths after canonicalisation.
        let git_dir = work_tree.join(git_dir);

        std::fs::create_dir_all(&work_tree).expect("create the work tree");
        // `git init --separate-git-dir` writes the git directory itself, and it
        // fails when the path that leads there does not exist.
        std::fs::create_dir_all(git_dir.parent().expect("the git directory has a parent"))
            .expect("create the path to the git directory");

        let repo = Self {
            dir,
            work_tree,
            git_dir,
        };

        let separate = format!("--separate-git-dir={}", repo.git_dir.display());
        let work_tree_path = repo
            .work_tree
            .to_str()
            .expect("utf-8 work tree path")
            .to_string();
        repo.run(
            repo.dir.path(),
            &["init", "--quiet", "-b", "main", &separate, &work_tree_path],
        );

        // What makes the layout detached. `git init` leaves a `.git` file in the
        // work tree that points at the git directory, and `yadm` keeps no such
        // file. Removing it is what makes an upward walk for a `.git` entry come
        // back empty.
        std::fs::remove_file(repo.work_tree.join(".git"))
            .expect("remove the .git file that git init left in the work tree");

        // The other half of the link. With no `.git` file in the work tree, the
        // git directory is the only place that records which work tree it
        // belongs to.
        repo.git(&["config", "core.worktree", &work_tree_path]);
        for (key, value) in FIXTURE_CONFIG {
            repo.git(&["config", key, value]);
        }

        std::fs::write(
            repo.work_tree.join(DETACHED_TRACKED_FILE),
            "the one tracked dotfile\n",
        )
        .expect("write fixture file");
        repo.git(&["add", DETACHED_TRACKED_FILE]);
        repo.git(&["commit", "-q", "-m", "base"]);

        repo
    }

    /// Run git in `cwd`, panicking on failure.
    fn run(&self, cwd: &Path, args: &[&str]) -> String {
        let mut command = childenv::fixture_command("git");
        let output = command
            .args(args)
            .current_dir(cwd)
            // The same immunity `TestRepo::git_in` takes, in the same words and
            // for the same reason: a fixture that inherits a redirected
            // `GIT_DIR` or `GIT_INDEX_FILE` builds its repository somewhere
            // else. This suite runs under a pre-commit hook that exports both.
            // `--git-dir` and `--work-tree` on this command line outrank the
            // first two variables, and nothing on it outranks `GIT_INDEX_FILE`,
            // so the sweep is the whole of the guard against this fixture's own
            // `git add` landing in the developer's index. `tests/integration/isolation.rs`
            // reaches this spawn.
            .output()
            .unwrap_or_else(|e| panic!("failed to spawn git {args:?}: {e}"));

        assert!(
            output.status.success(),
            "git {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }
}

/// The nearest directory at or above `dir` that holds a `.git` entry.
///
/// The answer includes `dir` itself, because `repowalker::find_git_repo` starts
/// its upward walk at the directory a tool runs in. The walk climbs one level
/// at a time and stops at the root of the file system, which `pop` reports by
/// answering false.
fn ancestor_repository(dir: &Path) -> Option<PathBuf> {
    let mut current = dir.to_path_buf();

    loop {
        if current.join(".git").exists() {
            return Some(current);
        }

        if !current.pop() {
            return None;
        }
    }
}

/// Punctuation that a printed path can carry on either end.
///
/// [`path_at_or_above`] removes these characters from both ends of a candidate,
/// so a path inside quotation marks or before a comma still reaches the
/// comparison. Each of these characters also ends one candidate and starts the
/// next.
pub const TRIMMED_PUNCTUATION: &str = "\"'`,;:()[]{}";

/// Resolve a path before an assertion reads it.
///
/// Every fixture lives under a temporary directory that macOS reaches through a
/// symbolic link: `/var` resolves to `/private/var`. Git and the tools print
/// the resolved form.
///
/// # Panics
///
/// Panics if the file system cannot resolve `path`.
pub fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|e| panic!("canonicalize {}: {e}", path.display()))
}

/// Resolve `path` when the file system can, and hand it back as it is when it
/// cannot.
///
/// A path the tool printed can name something that no longer exists, and such a
/// path still has to reach the comparison.
pub fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The first path in `output` that is `work_tree` or a directory above it.
///
/// This is the safety matcher that every detached-git-directory guard reads the
/// output of a destructive tool with. It lives here, once, because three of
/// those guards ran a copy of it: a copy that widened left the other copies
/// narrow, and a matcher that finds too little answers `None` for the wrong
/// reason.
///
/// The work tree of a [`DetachedGitDirRepo`] stands in for `$HOME`, and the
/// directories above it hold every other user of the machine. A tool that
/// removes or rewrites files must name no path in that set. `starts_with` on
/// the work tree is true for exactly that set: the work tree itself and each
/// directory above it. A path below the work tree is a different answer, and
/// this function passes it.
///
/// The scan reads one line at a time, because a path ends where the line ends.
/// A candidate starts where a token starts, and white space or a character of
/// [`TRIMMED_PUNCTUATION`] starts a token. A candidate ends at the end of the
/// line or at a later white space character, and the longest candidate of a
/// start comes first. A path that holds a space thus reaches the comparison,
/// which a scan of single tokens misses, and the longest-first order keeps the
/// whole path ahead of its own first word.
///
/// # Panics
///
/// Panics if the file system cannot resolve `work_tree`.
pub fn path_at_or_above(output: &str, work_tree: &Path) -> Option<PathBuf> {
    let work_tree = canonical(work_tree);

    output
        .lines()
        .flat_map(candidate_paths)
        .map(|candidate| resolved(&candidate))
        .find(|candidate| work_tree.starts_with(candidate))
}

/// Every absolute path one line of output can hold, longest first at each
/// start.
///
/// The ends of each candidate lose their white space and their punctuation
/// before [`Path::is_absolute`] reads it, so a path inside quotation marks
/// counts and the quotation marks do not.
fn candidate_paths(line: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    for start in token_starts(line) {
        // `split_at` rather than an index range: `clippy::string_slice` is on
        // for the whole workspace, and every index here comes from
        // `char_indices`, so both halves stand on a character boundary.
        let (_, tail) = line.split_at(start);

        let mut ends: Vec<usize> = tail
            .char_indices()
            .filter(|(_, character)| character.is_whitespace())
            .map(|(index, _)| index)
            .collect();
        ends.push(tail.len());

        // Longest first, so the whole of a path that holds a space is read
        // before the first word of it.
        for end in ends.into_iter().rev() {
            let (candidate, _) = tail.split_at(end);
            let candidate = Path::new(candidate.trim_matches(separates_a_path));
            if candidate.is_absolute() {
                candidates.push(candidate.to_path_buf());
            }
        }
    }

    candidates
}

/// The index in `line` of the first character of each token.
///
/// One pass, and the start of the line counts as a boundary, so the first token
/// of a line starts a candidate as well.
fn token_starts(line: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut previous_separates = true;

    for (index, character) in line.char_indices() {
        let separates = separates_a_path(character);
        if previous_separates && !separates {
            starts.push(index);
        }
        previous_separates = separates;
    }

    starts
}

/// True for a character that stands between one candidate path and the next.
fn separates_a_path(character: char) -> bool {
    character.is_whitespace() || TRIMMED_PUNCTUATION.contains(character)
}

/// Printed by a child half that ran its own body to the end, and required by
/// [`run_child_half`] before it calls the run a pass.
///
/// A zero exit is not evidence that anything ran, and neither is libtest's
/// count. libtest exits zero when a filter matches no test, and it counts a
/// child that ran some *other* test exactly as it counts the right one — one
/// test, passed. A stale filter therefore hands the parent the exit status and
/// the count of a good run. Only a child that reached the end of its own body
/// prints this line, so the parent reads proof of the work it asked for instead
/// of absence of failure.
///
/// The value is a token no libtest output holds, because the parent looks for
/// it in the whole of that output. A sentinel that a test name or a progress
/// line can spell reports the work of libtest as the work of the child.
pub const CHILD_RAN: &str = "GITSCRATCH_CHILD_HALF_RAN";

/// Say that this child half ran its own body.
///
/// Call it at the end of a child branch, after its assertions hold. The line
/// goes to standard output, which [`run_child_half`] reads: `--nocapture` is
/// already on the child's command line, so no other plumbing is needed.
pub fn child_ran() {
    println!("{CHILD_RAN}");
}

/// Re-execute this test binary on the one test `filter` names, under an
/// environment `configure` sets, and report what the child wrote when the run
/// failed.
///
/// A test needing an environment of its own cannot set it in place. An
/// environment is process-wide, `std::env::set_var` is `unsafe` for that
/// reason, and Rust runs a binary's tests as threads of one process — so a
/// mutation reaches every sibling test and every concurrent run of the suite.
/// The way that stays parallel-safe is a whole child process whose environment
/// says what the test needs, which is also the leak shape verbatim for the
/// suites that pin a leaked git environment. Anything the child needs beyond
/// the filter goes in `configure`: the marker variable its own branch reads,
/// and the variables under test.
///
/// A run counts only when the child exits zero **and** prints
/// [`CHILD_RAN`]. That second half is the whole point of one helper rather than
/// a copy per suite: `filter` is a string, nothing ties it to the test it
/// names, and both ways of pointing it at nothing useful are runs libtest calls
/// a success. It matches no test, which libtest reports as zero failures. Or it
/// matches a *neighbouring* test, which passes and counts as one test passed.
/// See `a_child_half_that_matched_no_test_is_a_failure_not_a_pass` and
/// `a_child_half_that_ran_another_test_is_not_taken_for_the_one_that_was_named`
/// in this module.
///
/// # Errors
///
/// Returns the child's own output as the message when the child exits non-zero,
/// and when the child prints no [`CHILD_RAN`] line.
///
/// # Panics
///
/// Panics if the path of the running test binary cannot be read, or if the
/// child cannot be spawned.
pub fn run_child_half(filter: &str, configure: impl FnOnce(&mut Command)) -> Result<(), String> {
    let mut child = childenv::fixture_command(
        std::env::current_exe().expect("path of the running test binary"),
    );
    child.args([filter, "--exact", "--nocapture"]);
    configure(&mut child);

    let output = child.output().expect("re-run this test binary");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        return Err(format!("the child half failed:\n{stdout}{stderr}"));
    }

    if !stdout.contains(CHILD_RAN) {
        return Err(format!(
            "`{filter}` did not run the test it names, so this guard checked nothing. The child \
             exited 0 and printed no `{CHILD_RAN}` line. libtest calls a filter that matched no \
             test a success, and it counts a child that ran some other test exactly as it counts \
             this one, so neither the exit status nor the count tells those runs apart. The child \
             prints `{CHILD_RAN}` when it reaches the end of its body. Point the filter back at \
             the test it names.\n{stdout}{stderr}"
        ));
    }

    Ok(())
}

/// What one path of a [`DecoyRepository`] snapshot holds.
///
/// A directory carries no content of its own. A file carries its bytes. A link
/// carries the path that it names. The snapshot reads a link and never follows
/// it, so a snapshot is a statement about the decoy alone.
#[derive(Debug, Eq, PartialEq)]
enum Held {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

/// Every path under one directory, with what each path holds.
///
/// The map keys on the relative path and orders by it. A difference between
/// two snapshots thus reads in path order on every run.
type Snapshot = BTreeMap<String, Held>;

/// A repository that a hostile environment points at, and that nothing may
/// touch.
///
/// Take the snapshot with [`DecoyRepository::of`]. Run the tool under test with
/// the variables of [`DecoyRepository::hostile_environment`], or call
/// [`DecoyRepository::aim`] on the command. A tool that sheds the inherited
/// `GIT_` variables never reads the decoy. A tool that does not shed them
/// writes to it. [`DecoyRepository::assert_untouched`] then names each path that
/// appeared, vanished, or changed.
pub struct DecoyRepository {
    repo: TestRepo,
    before: Snapshot,
}

impl DecoyRepository {
    /// Turn `repo` into a decoy and take the first snapshot of it.
    ///
    /// This call sets `maintenance.auto` to `false` in the repository. Without
    /// that setting, `git commit` starts a detached `git maintenance run
    /// --auto`. That process takes `.git/objects/maintenance.lock` and drops it
    /// a few milliseconds later, so the lock file appears and vanishes on its
    /// own and a snapshot sees a change that no tool made.
    ///
    /// # Panics
    ///
    /// Panics if the configuration cannot be written or if a path of the
    /// repository cannot be read.
    pub fn of(repo: TestRepo) -> Self {
        repo.git(&["config", "maintenance.auto", "false"]);
        let before = snapshot(repo.path());

        Self { repo, before }
    }

    /// The working directory of the decoy.
    pub fn path(&self) -> &Path {
        self.repo.path()
    }

    /// The four variables that aim git at the decoy.
    ///
    /// They are `GIT_DIR`, `GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, and
    /// `GIT_CONFIG_PARAMETERS`. A hook exports all four. The last one carries
    /// the probe setting `gitscratch.envleakprobe=leaked`, with the single
    /// quotes that git writes into that variable.
    pub fn hostile_environment(&self) -> [(&'static str, OsString); 4] {
        let git_dir = self.repo.path().join(".git");

        [
            ("GIT_DIR", git_dir.clone().into_os_string()),
            ("GIT_INDEX_FILE", git_dir.join("index").into_os_string()),
            (
                "GIT_OBJECT_DIRECTORY",
                git_dir.join("objects").into_os_string(),
            ),
            (
                "GIT_CONFIG_PARAMETERS",
                OsString::from("'gitscratch.envleakprobe=leaked'"),
            ),
        ]
    }

    /// Set the four hostile variables on `command`.
    pub fn aim(&self, command: &mut Command) {
        for (name, value) in self.hostile_environment() {
            command.env(name, value);
        }
    }

    /// Take a new snapshot and compare it with the first one.
    ///
    /// # Panics
    ///
    /// Panics when the decoy differs from its first snapshot. The message names
    /// `tool` and lists each path that appeared, vanished, or changed.
    pub fn assert_untouched(&self, tool: &str) {
        let after = snapshot(self.repo.path());
        let lines = difference(&self.before, &after);

        assert!(
            lines.is_empty(),
            "{tool} touched the decoy repository at {}:\n{}",
            self.repo.path().display(),
            lines.join("\n"),
        );
    }
}

/// How `after` differs from `before`, one line per path, in path order.
///
/// An empty list means the two snapshots are equal. Each line says whether a
/// path appeared, vanished, or changed.
fn difference(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut lines = Vec::new();

    for (path, held) in after {
        match before.get(path) {
            None => lines.push(format!("appeared: {path}")),
            Some(was) if was != held => lines.push(format!("changed:  {path}")),
            Some(_) => {}
        }
    }

    for path in before.keys() {
        if !after.contains_key(path) {
            lines.push(format!("vanished: {path}"));
        }
    }

    lines.sort();
    lines
}

/// The path of `path` under `root`, spelled with forward slashes.
///
/// # Panics
///
/// Panics if `path` does not lie under `root`.
fn relative_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or_else(|e| panic!("{} lies under {}: {e}", path.display(), root.display()))
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Record every path under `dir` into `into`, and descend into each directory.
///
/// # Panics
///
/// Panics if a directory cannot be read or if a file cannot be read back.
fn record(root: &Path, dir: &Path, into: &mut Snapshot) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry
            .unwrap_or_else(|e| panic!("read an entry of {}: {e}", dir.display()))
            .path();
        let name = relative_name(root, &path);

        // `symlink_metadata` reads the entry itself. `metadata` follows a link,
        // so a link that points outside the decoy would put the bytes of
        // another directory into the snapshot of this one.
        let kind = fs::symlink_metadata(&path)
            .unwrap_or_else(|e| panic!("stat {}: {e}", path.display()))
            .file_type();

        if kind.is_dir() {
            into.insert(name, Held::Directory);
            record(root, &path, into);
        } else if kind.is_symlink() {
            let target =
                fs::read_link(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            into.insert(name, Held::Link(target));
        } else {
            let bytes = fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            into.insert(name, Held::File(bytes));
        }
    }
}

/// Every path under `root`, with the bytes of every file.
///
/// A count of refs or objects cannot show that a repository is untouched. A
/// write that replaces one object with another keeps the count.
fn snapshot(root: &Path) -> Snapshot {
    let mut held = Snapshot::new();
    record(root, root, &mut held);
    held
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::{
        ancestor_repository, canonical, child_ran, path_at_or_above, run_child_half,
        DetachedGitDirRepo, TestRepo, FIXTURE_USER_EMAIL, FIXTURE_USER_NAME,
    };

    /// Marks the re-executed child half of
    /// [`a_fixture_commits_under_its_own_identity_in_a_hook_environment`].
    const CHILD_MARKER: &str = "GITSCRATCH_FIXTURE_IDENTITY_CHILD";

    /// libtest's exact filter for the one test the child half runs. The
    /// compiler never checks this string against the test it names, so
    /// [`run_child_half`] requires the child to say that it ran rather than
    /// trusting this constant to stay current.
    const IDENTITY_TEST_PATH: &str =
        "testing::tests::a_fixture_commits_under_its_own_identity_in_a_hook_environment";

    /// A timestamp no run of this suite can produce on its own, so a commit
    /// carrying it can only have taken it from the environment.
    ///
    /// Written in git's raw `<epoch> <timezone>` form, which `--date=raw`
    /// prints back byte for byte. Every other spelling git accepts here it
    /// also reformats on the way out — an ISO date set as `+00:00` comes back
    /// as `Z` — so an assertion against one of those could only ever fail to
    /// match, which is a test that passes for the wrong reason.
    const LEAKED_DATE: &str = "1000000000 +0000";

    /// Everything git tells a hook about who is committing, carrying values
    /// that stand in for a consuming tool's own identity.
    ///
    /// All six, not just the four that name a person. A fixture builder that
    /// scrubbed only the names would still let every commit it makes share one
    /// timestamp, which is how a fixture that depends on commit order stops
    /// meaning what it says.
    const HOOK_ENVIRONMENT: [(&str, &str); 6] = [
        ("GIT_AUTHOR_NAME", "Consuming Tool"),
        ("GIT_AUTHOR_EMAIL", "consumer@example.invalid"),
        ("GIT_AUTHOR_DATE", LEAKED_DATE),
        ("GIT_COMMITTER_NAME", "Consuming Tool"),
        ("GIT_COMMITTER_EMAIL", "consumer@example.invalid"),
        ("GIT_COMMITTER_DATE", LEAKED_DATE),
    ];

    /// Build a fixture, commit into it, and assert the commit carries the
    /// fixture's own identity rather than whatever the environment holds.
    ///
    /// Read back through `git log` rather than `git var`, because the question
    /// here is what a fixture commit actually ends up stamped with — the
    /// identity has to survive [`TestRepo::init`]'s `git config` *and* the
    /// commit that follows it.
    fn assert_fixture_identity() {
        let repo = TestRepo::init();
        repo.commit_file("seed.txt", "seed\n", "seed");

        let stamped = repo.git(&[
            "log",
            "-1",
            "--date=raw",
            "--format=%an|%ae|%cn|%ce|%ad|%cd",
        ]);

        let expected = format!(
            "{FIXTURE_USER_NAME}|{FIXTURE_USER_EMAIL}|{FIXTURE_USER_NAME}|{FIXTURE_USER_EMAIL}|"
        );
        assert!(
            stamped.starts_with(&expected),
            "a fixture commit must be authored and committed by the fixture, not \
             by whichever tool is driving the suite.\n  \
             expected: {expected}...\n  \
             got:      {stamped}\n\
             An identity variable outranks every config source, so the `git config \
             user.name` TestRepo::init sets loses to a GIT_AUTHOR_NAME the process \
             inherited — and git exports all six of them into every hook it runs."
        );
        assert!(
            !stamped.contains(LEAKED_DATE),
            "a fixture commit must be timestamped when it was made, not when an \
             inherited GIT_AUTHOR_DATE and GIT_COMMITTER_DATE say: {stamped}"
        );
    }

    /// [`TestRepo::git`] raises a failed git command as a panic, which is the
    /// right answer while a fixture is being built and the wrong one for a
    /// control — a command run to demonstrate that some hazard is armed, and
    /// which therefore has to be *allowed* to fail so that its failure can be
    /// read. [`TestRepo::try_git`] is that spawn, so the permission a control
    /// needs is available without reaching around the fixture for a raw
    /// `Command` and losing the environment scrub with it.
    ///
    /// A repository with no commits, because an unborn `HEAD` is a failure git
    /// produces identically everywhere and with nothing else set up.
    #[test]
    fn try_git_hands_back_a_failure_instead_of_raising_it() {
        let repo = TestRepo::init();

        let refused = repo.try_git(&["rev-parse", "--verify", "HEAD"], &[]);

        assert!(
            !refused.status.success(),
            "an unborn HEAD does not resolve, so this command had to fail:\n{}",
            String::from_utf8_lossy(&refused.stdout)
        );
        assert!(
            !refused.stderr.is_empty(),
            "the caller must get git's own account of the failure back"
        );
    }

    /// A consuming tool invoked from a git hook inherits `GIT_AUTHOR_NAME` and
    /// its five siblings, and those variables outrank the `user.name` this
    /// module's fixture builder configures. `.husky/pre-commit` in this
    /// repository is such a hook, and it runs `cargo test --workspace`, so
    /// this is the environment a hand-typed commit hands the whole suite.
    ///
    /// The environment belongs to a re-executed child of this test binary
    /// rather than to this process. `std::env::set_var` would leak into every
    /// other test in the binary, and a child process keeps concurrent runs of
    /// this suite isolated from each other.
    #[test]
    fn a_fixture_commits_under_its_own_identity_in_a_hook_environment() {
        if std::env::var_os(CHILD_MARKER).is_some() {
            assert_fixture_identity();
            // Reached only when the assertions above held, and read by the
            // parent as the one proof that this branch ran at all.
            child_ran();
            return;
        }

        let outcome = run_child_half(IDENTITY_TEST_PATH, |child| {
            child.env(CHILD_MARKER, "1");
            for (name, value) in HOOK_ENVIRONMENT {
                child.env(name, value);
            }
        });

        if let Err(report) = outcome {
            panic!("a fixture commit did not survive a hook environment:\n{report}");
        }
    }

    /// A libtest filter naming a test this file does not define, which is what
    /// a renamed test looks like from the parent's side.
    const UNMATCHED_TEST_PATH: &str = "testing::tests::no_test_in_this_file_carries_this_name";

    /// A filter is a string, and nothing ties a string to the test it names.
    /// Rename the test, the `tests` module or the `testing` module and the
    /// filter stays as it was, so the child matches nothing — and libtest exits
    /// 0 when a filter matches nothing. A parent that reads the exit status
    /// alone therefore calls the rename a pass, and every guard built on
    /// [`run_child_half`] checks nothing from that commit on, in silence.
    ///
    /// So the child runner has to refuse a child that ran no test, and this
    /// pins that it does. The rename that breaks a filter is the rename that
    /// hides the breakage, which is why the refusal cannot live in the filter
    /// constants themselves.
    #[test]
    fn a_child_half_that_matched_no_test_is_a_failure_not_a_pass() {
        let outcome = run_child_half(UNMATCHED_TEST_PATH, |_| {});

        let report = outcome.expect_err(
            "a child that matched no test must be a failure: libtest exits 0 on an empty filter, \
             so accepting that exit means a renamed test reports a pass while nothing runs",
        );
        assert!(
            report.contains(UNMATCHED_TEST_PATH),
            "the refusal has to name the filter that matched nothing, because the filter is the \
             thing that went stale: {report}"
        );
        assert!(
            report.contains("did not run the test it names"),
            "the refusal has to say what went wrong - a child that ran nothing, not a child that \
             failed - or a reader repairs the wrong half: {report}"
        );
    }

    /// A test of this file that no child half names, so a run of it stands for
    /// a filter pointed at the wrong test.
    ///
    /// It runs a git command of its own and returns, and it spawns no child, so
    /// the child that runs it costs one repository and stops there.
    const DECOY_TEST_PATH: &str =
        "testing::tests::try_git_hands_back_a_failure_instead_of_raising_it";

    /// A filter is a string, and nothing ties a string to the test it names.
    /// A rename that leaves a filter pointed at a *neighbouring* test — the
    /// copied constant, the renamed function, the test split in two — hands the
    /// parent a child that ran, passed, and never touched the assertions the
    /// parent is reading the run for.
    ///
    /// libtest's own count cannot tell those two runs apart, because both of
    /// them are one test passing. Only the child can: a line it prints from the
    /// end of its own body is proof of *which* work was done, where a count is
    /// proof that some work was done.
    ///
    /// So this pins that the child runner refuses a child that ran another
    /// test. The rename that breaks a filter is the rename that hides the
    /// breakage, which is why the refusal cannot live in the filter constants
    /// themselves.
    #[test]
    fn a_child_half_that_ran_another_test_is_not_taken_for_the_one_that_was_named() {
        let outcome = run_child_half(DECOY_TEST_PATH, |_| {});

        let report = outcome.expect_err(
            "a child that ran some other test must be a failure: it passes, and libtest counts \
             it exactly as it counts the test that was meant to run, so accepting that count \
             means a filter pointed at a neighbour reports a pass while the assertions the \
             parent needs never run",
        );
        assert!(
            report.contains(DECOY_TEST_PATH),
            "the refusal has to name the filter that ran the wrong test, because the filter is \
             the thing that went stale: {report}"
        );
        assert!(
            report.contains("did not run the test it names"),
            "the refusal has to say what went wrong - a child that ran another test, not a child \
             that failed - or a reader repairs the wrong half: {report}"
        );
    }

    /// The name of the planted directory that holds a space.
    const SPACED_DIRECTORY: &str = "directory with a space";

    /// The work tree of the plant that holds a space, one level under it.
    const SPACED_WORK_TREE: &str = "home";

    /// The name of the directory the ancestor check runs from, one level under
    /// the repository that holds it.
    const DIRECTORY_INSIDE_A_REPOSITORY: &str = "inside";

    /// Prove the ancestor check finds a repository that holds a directory.
    ///
    /// [`DetachedGitDirRepo`] stands on one fact about its own temporary
    /// directory: no directory above it holds a `.git` entry. Every guard built
    /// on the fixture rests on that fact, because `repowalker::find_git_repo`
    /// walks upward and stops at the first `.git` entry it meets. A temporary
    /// directory inside a repository therefore hands a tool that repository,
    /// and `nodenuke` deletes every `node_modules`, `.next`, `.open-next` and
    /// `.turbo` directory below the root it gets. `TempDir` reads `TMPDIR`, and
    /// a `TMPDIR` inside a checkout is a configuration some machines carry.
    ///
    /// The check is what makes the fixture refuse such a machine, so the check
    /// gets the treatment it gives the tools: a plant it must find, and a
    /// directory it must pass.
    #[test]
    fn the_ancestor_check_finds_the_repository_a_directory_sits_inside() {
        let repo = TestRepo::init();
        let inside = repo.path().join(DIRECTORY_INSIDE_A_REPOSITORY);
        std::fs::create_dir_all(&inside).expect("create a directory inside the repository");

        assert_eq!(
            ancestor_repository(&inside),
            Some(repo.path().to_path_buf()),
            "the check must find the repository above the directory"
        );
        assert_eq!(
            ancestor_repository(repo.path()),
            Some(repo.path().to_path_buf()),
            "the check must find a repository the directory itself holds"
        );

        let outside = TempDir::new().expect("create temp dir");
        assert_eq!(
            ancestor_repository(outside.path()),
            None,
            "the check must find nothing above a bare temporary directory, and a \
             failure here means TMPDIR sits inside a repository"
        );
    }

    /// Prove the path check can fail, before a clean answer from it is trusted.
    ///
    /// Three tools rest on this one function - `gitnuke`, `nodenuke` and
    /// `repotidy` each assert that it answers `None` for the output of a run -
    /// and a matcher that never matches answers `None` for every input. A guard
    /// that reports clean for the wrong reason is the defect those three files
    /// exist to stop, so the check gets the same treatment it gives the tools.
    ///
    /// Five plants: the work tree, the directory above it, the same work tree
    /// inside quotation marks and before a comma, a directory whose name holds
    /// a space, and the git directory, which the nested shape keeps under the
    /// work tree. The first four must match and the last one must not.
    ///
    /// The plant that holds a space carries a work tree of its own, because
    /// every directory above the work tree of the fixture has a name of one
    /// word. It is the parent of that second work tree, so the check must flag
    /// it. A scan of white-space-separated tokens reads the first word of that
    /// name alone and finds nothing.
    #[test]
    fn the_path_check_flags_the_work_tree_and_the_directory_above_it() {
        let repo = DetachedGitDirRepo::nested();
        let work_tree = canonical(repo.work_tree());
        let above = work_tree
            .parent()
            .expect("the work tree has a parent")
            .to_path_buf();
        let spaced = above.join(SPACED_DIRECTORY);
        let spaced_work_tree = spaced.join(SPACED_WORK_TREE);
        std::fs::create_dir_all(&spaced_work_tree)
            .expect("create the work tree under a directory whose name holds a space");

        assert_eq!(
            path_at_or_above(&format!("root: {}", work_tree.display()), repo.work_tree()),
            Some(work_tree.clone()),
            "the check must flag the work tree itself"
        );
        assert_eq!(
            path_at_or_above(&format!("root: {}", above.display()), repo.work_tree()),
            Some(above),
            "the check must flag a directory above the work tree"
        );
        assert_eq!(
            path_at_or_above(
                &format!("root: \"{}\", and more", work_tree.display()),
                repo.work_tree()
            ),
            Some(work_tree),
            "the check must flag a path that carries punctuation on either end"
        );
        assert_eq!(
            path_at_or_above(&format!("root: {}", spaced.display()), &spaced_work_tree),
            Some(canonical(&spaced)),
            "the check must flag a path whose name holds a space"
        );
        assert_eq!(
            path_at_or_above(
                &format!("root: {}", repo.git_dir().display()),
                repo.work_tree()
            ),
            None,
            "the check must pass a directory under the work tree"
        );
    }

    /// The directory the walk strips before the planted panic stops it. It sits
    /// under [`super::SEAL_PANIC_DIRECTORY`], which is what makes the order the
    /// file system hands its entries back in irrelevant.
    #[cfg(unix)]
    const SEALED_BEFORE_THE_PANIC: &str = "stripped-first";

    /// The owner's write bit, the one bit the seal takes off a directory.
    #[cfg(unix)]
    const OWNER_WRITE: u32 = 0o200;

    /// Every directory at or under `path`, with the mode it carries now.
    ///
    /// # Panics
    ///
    /// Panics if a directory cannot be listed or a mode cannot be read.
    #[cfg(unix)]
    fn directory_modes(path: &std::path::Path) -> Vec<(std::path::PathBuf, u32)> {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = std::fs::metadata(path)
            .unwrap_or_else(|e| panic!("read permissions of {}: {e}", path.display()))
            .permissions()
            .mode();
        let mut modes = vec![(path.to_path_buf(), mode)];

        for entry in std::fs::read_dir(path)
            .unwrap_or_else(|e| panic!("list {}: {e}", path.display()))
            .flatten()
        {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                modes.extend(directory_modes(&entry.path()));
            }
        }

        modes
    }

    /// Put the owner's write bit back on `path` and every directory beneath it.
    ///
    /// The test repairs the tree itself rather than leaving the repair to the
    /// guard, because whether the guard repaired it is the thing under test. A
    /// tree that keeps its stripped write bits stops its own `TempDir` from
    /// deleting itself, and the litter that leaves needs a `chmod -R u+w` by
    /// hand.
    ///
    /// # Panics
    ///
    /// Panics if a mode cannot be read or set.
    #[cfg(unix)]
    fn unseal_directories_under(path: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt as _;

        for (directory, mode) in directory_modes(path) {
            let mut permissions = std::fs::metadata(&directory)
                .unwrap_or_else(|e| panic!("read permissions of {}: {e}", directory.display()))
                .permissions();
            permissions.set_mode(mode | OWNER_WRITE);
            std::fs::set_permissions(&directory, permissions)
                .unwrap_or_else(|e| panic!("unseal {}: {e}", directory.display()));
        }
    }

    /// The seal walk raises every I/O error as a panic, and the guard that puts
    /// the modes back is what makes the fixture's own temporary directory
    /// deletable again.
    ///
    /// So the guard has to be alive while the walk runs. Built after the walk
    /// returns, it is never built at all when the walk panics partway: the
    /// directories stripped up to that point keep their modes, `TempDir` cannot
    /// delete the tree it owns, and the litter it leaves is a tree `rm -rf`
    /// refuses — permission denied on the files, directory not empty on the
    /// parents — until somebody runs `chmod -R u+w` on it by hand.
    ///
    /// The panic is planted rather than provoked, because nothing a test can
    /// put on disk makes the walk fail *after* it has stripped something. See
    /// [`super::SEAL_PANIC_DIRECTORY`].
    #[cfg(unix)]
    #[test]
    fn a_panic_inside_the_seal_walk_puts_back_the_directories_it_already_stripped() {
        let repo = TestRepo::init();
        repo.commit_file("seed.txt", "seed\n", "seed");

        let objects = repo.path().join(".git").join("objects");
        let stripped_first = objects
            .join(super::SEAL_PANIC_DIRECTORY)
            .join(SEALED_BEFORE_THE_PANIC);
        std::fs::create_dir_all(&stripped_first)
            .expect("plant the directory the walk strips before it panics");

        let outcome = std::panic::catch_unwind(|| drop(repo.seal_object_store()));

        // Read before the repair, and repaired before the assertions, so a
        // failing run leaves no tree behind that the next developer has to
        // chmod their way out of.
        let modes = directory_modes(&objects);
        unseal_directories_under(&objects);

        outcome.expect_err(
            "the planted directory has to stop the walk, or this test watches an unwind that \
             never happened and reports that the guard survived it",
        );
        let held: Vec<String> = modes
            .iter()
            .filter(|(_, mode)| mode & OWNER_WRITE == 0)
            .map(|(directory, mode)| format!("{} ({mode:o})", directory.display()))
            .collect();
        assert!(
            held.is_empty(),
            "a panic inside the seal walk has to unwind through a live guard, so every directory \
             it had already stripped comes back writable. These kept the mode the walk gave \
             them: {held:?}"
        );
    }
}
