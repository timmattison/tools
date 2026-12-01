//! End-to-end: drive the real `gitnuke` binary against throwaway git repos.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// Pin what these fixtures need. The command arrives swept from
/// [`childenv::fixture_command`].
///
/// In a *worktree*, git exports an absolute `GIT_DIR`, `GIT_WORK_TREE`,
/// `GIT_INDEX_FILE` and `GIT_PREFIX` to the pre-commit hook. Those leak into
/// child `git` and `gitnuke` processes and pin them to the *real* repo whatever
/// `current_dir(tempdir)` says, so fixture commits would land in the real repo
/// and `gitnuke` would nuke real worktrees. Every git and gitnuke invocation
/// here routes through this so the per-test tempdir is the only thing at risk.
///
/// [`childenv::fixture_command`] removes the whole `GIT_`
/// family rather than the four names this fixture used to list, because a list
/// strips nothing new the day git adds a variable.
///
/// The pins come after the sweep and so win. `GIT_CONFIG_GLOBAL` and
/// `GIT_CONFIG_SYSTEM` point at `/dev/null` so the developer's own git config
/// (aliases, `init.defaultBranch`, hooks) cannot change what these tests
/// observe.
fn pin_git_config(cmd: &mut Command) -> &mut Command {
    cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
}

/// Run `git <args>` in `dir` and assert it succeeded.
fn git(dir: &Path, args: &[&str]) -> Output {
    let mut cmd = childenv::fixture_command("git");
    cmd.args(args).current_dir(dir);
    let output = pin_git_config(&mut cmd)
        .output()
        .expect("failed to run git");
    assert!(
        output.status.success(),
        "git {args:?} in {} failed: {}",
        dir.display(),
        String::from_utf8_lossy(&output.stderr),
    );
    output
}

/// Run `git <args>` in `dir` without asserting success.
fn git_allow_fail(dir: &Path, args: &[&str]) -> Output {
    let mut cmd = childenv::fixture_command("git");
    cmd.args(args).current_dir(dir);
    pin_git_config(&mut cmd)
        .output()
        .expect("failed to run git")
}

/// The `HOME` that each run through [`gitnuke_command`] gets.
///
/// `--shell-setup` writes into an rc file under `$HOME`. A mutant of a test once
/// reached it with the real `HOME`, and it wrote the gitnuke block into the
/// shell config of the developer. Nothing can make a file under this path,
/// because its parent directory does not exist. So even a run that knows the
/// shell fails before it writes.
const STRAY_HOME: &str = "/nonexistent/gitnuke-test-home";

/// The `SHELL` that each run through [`gitnuke_command`] gets.
///
/// `shellsetup` refuses a shell that it does not know before it opens a file.
/// This value is the first of two layers. [`STRAY_HOME`] is the second, so each
/// layer alone stops the write.
const STRAY_SHELL: &str = "/nonexistent/gitnuke-test-shell";

/// Build the real `gitnuke` binary's command, ready to run in `dir`.
///
/// The pty tests take this command and give it a terminal for standard input.
/// [`gitnuke`] takes it and runs it with standard input on null.
///
/// The command starts without [`CD_FILE_ENV`]. A value from the shell of the
/// developer must not reach the binary. A test that needs the variable sets it
/// after this call.
///
/// The command also gets [`STRAY_HOME`] and [`STRAY_SHELL`], so a run that
/// reaches `--shell-setup` cannot write the rc file of the developer. A test
/// that installs the function on purpose sets its own `HOME` and `SHELL` after
/// this call.
fn gitnuke_command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = childenv::fixture_command(env!("CARGO_BIN_EXE_gitnuke"));
    cmd.env_remove(CD_FILE_ENV)
        .env("HOME", STRAY_HOME)
        .env("SHELL", STRAY_SHELL);
    cmd.args(args).current_dir(dir);
    pin_git_config(&mut cmd);
    cmd
}

/// Run the real `gitnuke` binary in `dir` and capture its result.
///
/// Standard input is null, so it is not a terminal and gitnuke cannot ask.
fn gitnuke(dir: &Path, args: &[&str]) -> Output {
    gitnuke_command(dir, args)
        .output()
        .expect("failed to run gitnuke")
}

/// Combined stdout + stderr of a `gitnuke` run, for message assertions.
fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The variable that names the file where gitnuke writes the path for the shell
/// function to move to.
///
/// Stated here and not imported, like the exit codes: it is a published
/// contract. The shell function sets it, and a change of its name breaks the
/// function.
const CD_FILE_ENV: &str = "GITNUKE_CD_FILE";

/// Make an empty file for the destination path, as `mktemp` does in the shell
/// function.
///
/// The fixture root is a unique temporary directory, so the name is safe for
/// parallel runs.
fn empty_cd_file(fixture: &Fixture) -> PathBuf {
    let path = fixture.root.join("cd-file");
    std::fs::write(&path, "").expect("create the cd file");
    path
}

/// Run the real `gitnuke` binary in `dir` with [`CD_FILE_ENV`] set to `cd_file`.
fn gitnuke_with_cd_file(dir: &Path, args: &[&str], cd_file: &Path) -> Output {
    gitnuke_command(dir, args)
        .env(CD_FILE_ENV, cd_file)
        .output()
        .expect("failed to run gitnuke")
}

/// Read the cd file back, so a test can check the path gitnuke wrote.
fn read_cd_file(path: &Path) -> String {
    std::fs::read_to_string(path).expect("read the cd file")
}

/// The exit codes `gitnuke --help` and the README publish.
///
/// Spelled out here rather than imported from the binary on purpose: these are a
/// contract callers script against, so the test has to state the numbers
/// independently. A copy that followed `mod exit_codes` around would pin nothing.
mod exit_codes {
    pub const SUCCESS: i32 = 0;
    pub const NOT_IN_REPO: i32 = 1;
    pub const GIT_COMMAND_ERROR: i32 = 2;
    pub const WORKTREE_NOT_FOUND: i32 = 3;
    pub const MULTIPLE_MATCHES: i32 = 4;
    pub const SUBMODULES_PRESENT: i32 = 5;
    pub const INSIDE_TARGET: i32 = 6;
    pub const BRANCH_NOT_DELETED: i32 = 7;
    pub const LOCKED_WORKTREE: i32 = 8;
    pub const DIRTY_WORKTREE: i32 = 9;
    pub const BRANCH_NOT_NAMED: i32 = 10;
    pub const SHELL_SETUP_FAILED: i32 = 11;
}

/// How many recent commits gitnuke reads to find a branch name.
///
/// Stated here and not imported, like the exit codes: it is a published rule.
const RECENT_COMMIT_COUNT: usize = 10;

/// The text git prints when *it* is the one refusing something.
///
/// A refusal gitnuke gates itself must never contain this: reaching git at all
/// for a condition gitnuke already knows about means the gate did not fire, and
/// the caller gets git's locale-dependent wording under a generic exit code
/// instead of gitnuke's own.
const GIT_FATAL_PREFIX: &str = "fatal:";

/// Assert the process exited with exactly `code`, showing gitnuke's output on
/// failure.
///
/// `context` says what the run was supposed to be refusing (or doing), so a
/// failure names the behaviour rather than just the number. A run killed by a
/// signal has no exit code at all; that is reported as such instead of being
/// silently compared against `None`.
fn assert_exit_code(output: &Output, code: i32, context: &str) {
    let actual = output.status.code();
    assert_eq!(
        actual,
        Some(code),
        "{context}: expected exit code {code}, got {}\n--- gitnuke output ---\n{}",
        match actual {
            Some(actual) => actual.to_string(),
            None => format!("no exit code ({})", output.status),
        },
        combined(output),
    );
}

/// A throwaway directory holding a `main` repo plus any worktrees a test adds.
///
/// Every path lives under a fresh `TempDir`, so concurrent runs of the same
/// test never collide.
struct Fixture {
    /// Held only to keep the temp directory alive for the test's lifetime.
    _tmp: TempDir,
    /// Canonicalized temp root (macOS `/var` is a symlink to `/private/var`,
    /// and git records canonical worktree paths).
    root: PathBuf,
}

impl Fixture {
    /// Create a temp root containing a `main` repo with one commit on `main`.
    fn new() -> Self {
        Self::from_tempdir(tempfile::tempdir().expect("tempdir"))
    }

    /// Like `new`, but the temp root has a space in its name.
    ///
    /// The quotes of `SHELL_CODE` exist for such a path.
    #[cfg(unix)]
    fn with_space_in_root() -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("gitnuke space ")
            .tempdir()
            .expect("tempdir");
        let fixture = Self::from_tempdir(tmp);
        assert!(
            fixture.root.to_str().expect("utf-8 path").contains(' '),
            "the fixture root holds no space: {}",
            fixture.root.display()
        );
        fixture
    }

    /// Build the fixture on an existing temp directory.
    fn from_tempdir(tmp: TempDir) -> Self {
        let root = tmp.path().canonicalize().expect("canonicalize tempdir");
        let fixture = Fixture { _tmp: tmp, root };
        fixture.init_repo("main");
        fixture
    }

    /// `git init` a repo named `name` under the temp root, with one commit.
    fn init_repo(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        std::fs::create_dir_all(&path).expect("create repo dir");
        git(&path, &["init", "-q", "-b", "main"]);
        git(&path, &["config", "user.email", "test@example.com"]);
        git(&path, &["config", "user.name", "Test"]);
        std::fs::write(path.join("README.md"), "hello\n").expect("write README");
        git(&path, &["add", "README.md"]);
        git(&path, &["commit", "-qm", "initial"]);
        path
    }

    fn main_repo(&self) -> PathBuf {
        self.root.join("main")
    }

    /// Make an empty commit on `main` with a subject and a body.
    ///
    /// A squash merge that obeys the `Branch:` convention names its branch on a
    /// `Branch: <branch>` line of the body. An empty commit leaves the index
    /// and the files unchanged.
    fn commit_on_main(&self, subject: &str, body: &str) {
        git(
            &self.main_repo(),
            &["commit", "--allow-empty", "-q", "-m", subject, "-m", body],
        );
    }

    /// Make `count` empty commits on `main` that name no branch.
    fn unrelated_commits_on_main(&self, count: usize) {
        for index in 0..count {
            self.commit_on_main(&format!("unrelated {index}"), "nothing to see");
        }
    }

    /// Create a `sub` repo and register it as a submodule at `sub/` in `main`.
    ///
    /// Must be called *before* `add_worktree` so the worktree's HEAD contains
    /// the gitlink. `protocol.file.allow` is needed because git refuses
    /// file-transport submodule clones by default (CVE-2022-39253).
    fn add_submodule(&self) {
        self.init_repo("sub");
        let main = self.main_repo();
        git(
            &main,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                "../sub",
                "sub",
            ],
        );
        git(&main, &["commit", "-qm", "add submodule"]);
    }

    /// Check out the submodule contents inside a linked worktree, which is what
    /// makes git refuse to remove that worktree.
    fn populate_submodule(&self, worktree: &Path) {
        git(
            worktree,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "update",
                "--init",
                "-q",
            ],
        );
    }

    /// Lock `worktree` the way `git worktree lock` does, with or without a
    /// reason.
    ///
    /// A lock is a deliberate "leave this alone" marker, and git treats it as a
    /// refusal of its own: `git worktree remove --force` still declines and asks
    /// for `remove -f -f`.
    fn lock_worktree(&self, worktree: &Path, reason: Option<&str>) {
        let path = worktree.to_str().expect("utf-8 path");
        match reason {
            Some(reason) => git(
                &self.main_repo(),
                &["worktree", "lock", "--reason", reason, path],
            ),
            None => git(&self.main_repo(), &["worktree", "lock", path]),
        };
    }

    /// Add a linked worktree at `<root>/<dir>` checked out on a new `branch`.
    fn add_worktree(&self, dir: &str, branch: &str) -> PathBuf {
        let path = self.root.join(dir);
        git(
            &self.main_repo(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                branch,
                path.to_str().expect("utf-8 path"),
            ],
        );
        path
    }
}

/// True if `refs/heads/<branch>` still exists in the repo.
fn branch_exists(repo: &Path, branch: &str) -> bool {
    git_allow_fail(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .status
    .success()
}

/// True if git still tracks a worktree at `path`.
fn worktree_registered(repo: &Path, path: &Path) -> bool {
    let output = git(repo, &["worktree", "list", "--porcelain"]);
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.strip_prefix("worktree ") == Some(path.to_str().expect("utf-8 path")))
}

/// The path the cwd-guard hint offers as somewhere to cd to, if it offered one.
///
/// Asserting on the whole message cannot tell a useful hint from a useless one:
/// the target's path legitimately appears earlier in it ("you are inside
/// <target>"), so a plain `contains` is satisfied by a hint that names the very
/// directory being nuked. This pulls out just the parenthesised suggestion, and
/// yields None when the message makes none at all.
fn suggested_destination(message: &str) -> Option<&str> {
    let (_, after_marker) = message.split_once("(for example ")?;
    let (path, _) = after_marker.split_once(')')?;
    Some(path)
}

/// Nuking the worktree your shell is sitting in leaves that shell in a deleted
/// directory, where every later git command fails confusingly. gitnuke is not a
/// shell function and cannot cd you out, so it must refuse — even with --force,
/// which is about git's refusals, not about breaking your shell.
#[test]
fn refuses_to_nuke_the_worktree_you_are_standing_in() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&worktree, &["--force", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::INSIDE_TARGET,
        "gitnuke should refuse to nuke its own cwd",
    );
    assert!(worktree.exists(), "the worktree must survive: {message}");
    assert!(
        branch_exists(&main, "feature"),
        "the branch must survive: {message}"
    );
    assert!(
        message.contains(main.to_str().expect("utf-8 path")),
        "the message should point at the main worktree to cd to: {message}"
    );
    assert_eq!(
        suggested_destination(&message),
        Some(main.to_str().expect("utf-8 path")),
        "the ordinary case should send the caller to the main worktree: {message}"
    );
}

/// The hint has to name somewhere *else*. It is built from git's worktree list,
/// where the main worktree comes first — which is the right answer for every
/// target except the main worktree itself. Standing in it and naming it, taking
/// the first entry regardless produces "cd somewhere else, for example: here",
/// advice that is useless in exactly the case it fires.
#[test]
fn never_suggests_cd_ing_to_the_worktree_being_nuked() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let elsewhere = fixture.add_worktree("elsewhere-wt", "elsewhere");

    let output = gitnuke(&main, &["--force", "main"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::INSIDE_TARGET,
        "the cwd guard owns the case of standing in the main worktree",
    );
    let Some(suggestion) = suggested_destination(&message) else {
        panic!("a worktree the caller could go to exists, so the hint should name it: {message}");
    };
    assert_ne!(
        suggestion,
        main.to_str().expect("utf-8 path"),
        "the hint must not send the caller to the directory it is refusing over: {message}"
    );
    assert_eq!(
        suggestion,
        elsewhere.to_str().expect("utf-8 path"),
        "the hint should name the worktree that is not the target: {message}"
    );
    assert!(main.exists(), "the main worktree must survive: {message}");
}

/// A repo with nothing but its main worktree has nowhere to send the caller.
/// The refusal still stands — the shell would still be stranded — so the hint
/// offers nothing rather than offering the target back.
#[test]
fn omits_the_suggestion_when_there_is_no_other_worktree_to_offer() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--force", "main"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::INSIDE_TARGET,
        "the cwd guard still refuses when it has no advice to give",
    );
    assert_eq!(
        suggested_destination(&message),
        None,
        "with nowhere else to go the hint must stay silent, not name the target: {message}"
    );
    assert!(
        message.contains("cd somewhere else"),
        "the refusal should still say why it refused: {message}"
    );
    assert!(main.exists(), "the main worktree must survive: {message}");
}

/// A subdirectory of the target is just as fatal to the shell as its root.
#[test]
fn refuses_when_cwd_is_below_the_target_worktree() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let nested = worktree.join("nested/deeper");
    std::fs::create_dir_all(&nested).expect("create nested dir");
    let main = fixture.main_repo();

    let output = gitnuke(&nested, &["--force", "feature"]);

    assert_exit_code(
        &output,
        exit_codes::INSIDE_TARGET,
        "gitnuke should refuse from a subdirectory of the target",
    );
    assert!(worktree.exists(), "the worktree must survive");
    assert!(branch_exists(&main, "feature"), "the branch must survive");
}

#[test]
fn dry_run_reports_the_plan_without_touching_anything() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--dry-run", "feature"]);
    let message = combined(&output);

    assert!(output.status.success(), "dry run should succeed: {message}");
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch"
    );
    assert!(
        message.contains("would"),
        "dry run should describe what it would do: {message}"
    );
    assert!(
        message.contains("feature"),
        "dry run should name the branch: {message}"
    );
}

/// Uncommitted changes are one of the two refusals git itself raises, and a dry
/// run never invokes git to find out. The preflight promise is worthless if
/// `gitnuke -n x` clears a target that `gitnuke x` turns away.
#[test]
fn dry_run_reports_a_dirty_worktree_refusal() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("README.md"), "uncommitted work\n").expect("dirty the worktree");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--dry-run", "feature"]);
    let message = combined(&output);

    // The same code the real run reports for this refusal, so the two agree.
    assert_exit_code(
        &output,
        exit_codes::DIRTY_WORKTREE,
        "a dry run must report the refusal a real run would hit",
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        worktree_registered(&main, &worktree),
        "dry run must leave git still tracking the worktree: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch: {message}"
    );
    assert!(
        message.contains("--force"),
        "should point at --force, like the real refusal does: {message}"
    );
}

/// A dirty worktree is gitnuke's refusal to make, not git's to report.
///
/// gitnuke already knows the answer — the dry run has been asking `git status`
/// for it all along — so handing the case to `git worktree remove` and relaying
/// whatever it says buys nothing and costs everything the submodule gate was
/// built to keep: a diagnosis that does not depend on git's locale, and an exit
/// code that names *this* refusal rather than "some git command failed".
#[test]
fn refuses_a_dirty_worktree_on_gitnukes_own_terms() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("README.md"), "uncommitted work\n").expect("dirty the worktree");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::DIRTY_WORKTREE,
        "a dirty worktree has its own exit code, not the generic git-failed one",
    );
    assert!(
        !message.contains(GIT_FATAL_PREFIX),
        "gitnuke must gate this itself rather than relaying git's refusal: {message}"
    );
    assert!(
        message.contains("--force"),
        "the refusal should point at the flag that overrides it: {message}"
    );
    assert!(
        worktree.exists() && worktree_registered(&main, &worktree),
        "the dirty worktree must survive: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "the branch must survive a refused removal: {message}"
    );
}

/// The preflight's contract, stated at its strictest: for the same dirty
/// worktree the two runs must be indistinguishable — same words, same code.
/// Two gates written separately drift, which is how `gitnuke -n x` ends up
/// promising a refusal `gitnuke x` words differently or numbers differently.
#[test]
fn a_dirty_worktree_reads_the_same_dry_or_not() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("scratch.txt"), "untracked\n").expect("add untracked file");
    let main = fixture.main_repo();

    let dry_run = gitnuke(&main, &["--dry-run", "feature"]);
    // Order matters: the dry run must not have changed anything, so the real
    // run that follows meets exactly the worktree the dry run reported on.
    let real_run = gitnuke(&main, &["feature"]);

    assert_eq!(
        real_run.status.code(),
        dry_run.status.code(),
        "the two runs must agree on the code:\n--- dry ---\n{}\n--- real ---\n{}",
        combined(&dry_run),
        combined(&real_run),
    );
    assert_eq!(
        combined(&real_run),
        combined(&dry_run),
        "the two runs must agree word for word, which one shared message is what \
         guarantees"
    );
    assert_exit_code(
        &real_run,
        exit_codes::DIRTY_WORKTREE,
        "both runs refuse a dirty worktree with its own code",
    );
    assert!(
        worktree.exists() && branch_exists(&main, "feature"),
        "neither run may destroy anything: {}",
        combined(&real_run)
    );
}

/// Two refusals at once, and the submodule one still answers.
///
/// A submodule checkout can hold commits and untracked files that exist nowhere
/// else, so it is the more consequential thing to be told about — and the dirty
/// gate arriving first would quietly demote it to a footnote of exit 9. The
/// ordering is the contract; this pins it against the new gate.
#[test]
fn the_submodule_refusal_still_answers_before_the_dirty_one() {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    fixture.populate_submodule(&worktree);
    std::fs::write(worktree.join("scratch.txt"), "untracked\n").expect("dirty the worktree");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::SUBMODULES_PRESENT,
        "submodules outrank uncommitted changes when a worktree has both",
    );
    assert!(
        message.contains("submodule"),
        "the message should name the more consequential problem: {message}"
    );
    assert!(
        worktree.exists() && branch_exists(&main, "feature"),
        "nothing may be destroyed: {message}"
    );

    // And the dry run reaches the same verdict, as it does for every other gate.
    let dry_run = gitnuke(&main, &["--dry-run", "feature"]);

    assert_exit_code(
        &dry_run,
        exit_codes::SUBMODULES_PRESENT,
        "the dry run must order the two gates the same way the real run does",
    );
}

/// git refuses on untracked files too, not just modified ones — a preflight that
/// only asked about tracked changes would clear half the targets git rejects.
#[test]
fn dry_run_reports_an_untracked_only_worktree_refusal() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("scratch.txt"), "untracked\n").expect("add untracked file");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--dry-run", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::DIRTY_WORKTREE,
        "untracked files alone are enough for git to refuse",
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch: {message}"
    );
}

/// The other refusal a real run hits: `--safe` keeps an unmerged branch and
/// exits 7. A dry run that reported "would delete branch feature" for it would
/// be advertising a deletion git is going to refuse.
#[test]
fn dry_run_reports_an_unmerged_branch_refusal_under_safe() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("work.txt"), "unmerged work\n").expect("write work file");
    git(&worktree, &["add", "work.txt"]);
    git(&worktree, &["commit", "-qm", "unmerged commit"]);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--safe", "--dry-run", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::BRANCH_NOT_DELETED,
        "a dry run must report the branch --safe would refuse to delete",
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        worktree_registered(&main, &worktree),
        "dry run must leave git still tracking the worktree: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch: {message}"
    );
    assert!(
        message.contains("feature"),
        "the message should name the branch that would be kept: {message}"
    );
}

/// The other half of the preflight's contract: it must not refuse what a real
/// run would happily do. Without this, a merge check that always answered "not
/// merged" would still satisfy the refusal tests above.
#[test]
fn dry_run_clears_a_merged_branch_under_safe() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--safe", "--dry-run", "feature"]);
    let message = combined(&output);

    assert!(
        output.status.success(),
        "a merged branch would be deleted for real, so the dry run must clear \
         it: {message}"
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch: {message}"
    );
}

/// `git branch -d` measures merged-ness against a branch's *upstream* when it
/// has one, so a branch whose commits are only on its remote is still
/// deletable. The dry run has to answer the same question against the same ref
/// — and the real run immediately after it proves that is what git does.
#[test]
fn dry_run_clears_a_branch_merged_only_into_its_upstream_under_safe() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let remote = fixture.root.join("remote.git");
    let remote_path = remote.to_str().expect("utf-8 path");
    git(&main, &["init", "-q", "--bare", remote_path]);
    git(&main, &["remote", "add", "origin", remote_path]);

    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("work.txt"), "work only on the remote\n").expect("write file");
    git(&worktree, &["add", "work.txt"]);
    git(&worktree, &["commit", "-qm", "unmerged locally"]);
    // Now 'feature' is ahead of HEAD but identical to its upstream.
    git(&worktree, &["push", "-q", "-u", "origin", "feature"]);

    let dry_run = gitnuke(&main, &["--yes", "--safe", "--dry-run", "feature"]);

    assert!(
        dry_run.status.success(),
        "a branch merged into its upstream is deletable, so the dry run must \
         not refuse it: {}",
        combined(&dry_run)
    );

    let real_run = gitnuke(&main, &["--yes", "--safe", "feature"]);

    assert!(
        real_run.status.success(),
        "the real run must reach the same verdict the dry run gave: {}",
        combined(&real_run)
    );
    assert!(
        !branch_exists(&main, "feature"),
        "the branch should have been deleted for real"
    );
}

/// A detached worktree has no branch, so `--safe` has nothing to ask about
/// merged-ness. The preflight must clear it rather than invent a refusal.
#[test]
fn dry_run_of_a_detached_worktree_under_safe_still_succeeds() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.root.join("detached-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().expect("utf-8 path"),
        ],
    );

    let output = gitnuke(&main, &["--safe", "--dry-run", "detached-wt"]);
    let message = combined(&output);

    assert!(
        output.status.success(),
        "a clean detached worktree would be removed for real, so the dry run \
         must succeed: {message}"
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        message.contains("detached"),
        "should explain why no branch would be deleted: {message}"
    );
}

/// A dry run is a preflight: it runs the same gates, so a submodule worktree
/// reports the same refusal it would hit for real.
#[test]
fn dry_run_reports_a_submodule_refusal() {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    fixture.populate_submodule(&worktree);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--dry-run", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::SUBMODULES_PRESENT,
        "a dry run that would be refused should report the refusal's own code",
    );
    assert!(
        message.contains("--force"),
        "should point at --force: {message}"
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
}

/// `--safe` is the gitclean half of the tool: remove the worktree, but refuse to
/// throw away a branch whose commits are not merged anywhere.
#[test]
fn safe_mode_removes_the_worktree_but_keeps_an_unmerged_branch() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("work.txt"), "unmerged work\n").expect("write work file");
    git(&worktree, &["add", "work.txt"]);
    git(&worktree, &["commit", "-qm", "unmerged commit"]);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--safe", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::BRANCH_NOT_DELETED,
        "keeping an unmerged branch is a failure to report, not a silent skip",
    );
    assert!(!worktree.exists(), "the worktree should still be removed");
    assert!(
        branch_exists(&main, "feature"),
        "an unmerged branch must survive --safe: {message}"
    );
    assert!(
        message.contains("feature"),
        "the message should name the surviving branch: {message}"
    );
}

#[test]
fn safe_mode_deletes_a_merged_branch() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--safe", "feature"]);

    assert!(
        output.status.success(),
        "a merged branch should be deleted under --safe: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !branch_exists(&main, "feature"),
        "the merged branch should be deleted"
    );
}

/// Default (non-`--safe`) behaviour is `git branch -D`: unmerged is no obstacle.
#[test]
fn deletes_an_unmerged_branch_by_default() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("work.txt"), "unmerged work\n").expect("write work file");
    git(&worktree, &["add", "work.txt"]);
    git(&worktree, &["commit", "-qm", "unmerged commit"]);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "feature"]);

    assert!(
        output.status.success(),
        "gitnuke should force-delete an unmerged branch: {}",
        combined(&output)
    );
    assert!(
        !branch_exists(&main, "feature"),
        "branch 'feature' should be force-deleted"
    );
}

/// A worktree containing a populated submodule is the case plain
/// `git worktree remove` refuses outright ("working trees containing submodules
/// cannot be moved or removed"). gitnuke must refuse too — but say what is in
/// the way and how to override it, and leave the branch alone.
#[test]
fn refuses_a_submodule_worktree_without_force() {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    fixture.populate_submodule(&worktree);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::SUBMODULES_PRESENT,
        "gitnuke should refuse a submodule worktree without --force",
    );
    assert!(
        worktree.exists(),
        "the worktree must survive a refusal: {message}"
    );
    assert!(
        worktree_registered(&main, &worktree),
        "git must still track the worktree after a refusal: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "the branch must survive a refused removal: {message}"
    );
    assert!(
        message.contains("submodule"),
        "the message should say submodules are the problem: {message}"
    );
    assert!(
        message.contains("sub"),
        "the message should name the submodule in the way: {message}"
    );
    assert!(
        message.contains("--force"),
        "the message should point at --force: {message}"
    );
}

#[test]
fn nukes_a_submodule_worktree_with_force() {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    fixture.populate_submodule(&worktree);
    assert!(
        worktree.join("sub/README.md").exists(),
        "fixture should have a populated submodule checkout"
    );
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--force", "feature"]);

    assert!(
        output.status.success(),
        "gitnuke --force should nuke a submodule worktree: {}",
        combined(&output)
    );
    assert!(
        !worktree.exists(),
        "worktree directory should be gone, submodule and all"
    );
    assert!(
        !worktree_registered(&main, &worktree),
        "git should no longer track the worktree"
    );
    assert!(
        !branch_exists(&main, "feature"),
        "branch 'feature' should be deleted"
    );
}

/// A lock is git's *third* refusal, and the one `--force` deliberately does not
/// buy through: `git worktree remove --force` on a locked worktree still fails,
/// asking for `remove -f -f`. A lock is a deliberate "leave this alone" marker
/// set by hand, so gitnuke honours it rather than escalating — and diagnoses it
/// itself instead of letting git's raw `fatal:` leak out.
#[test]
fn refuses_a_locked_worktree_even_with_force() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();
    fixture.lock_worktree(&worktree, None);

    let output = gitnuke(&main, &["--force", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::LOCKED_WORKTREE,
        "a locked worktree must get its own refusal, not git's raw failure",
    );
    assert!(
        worktree.exists(),
        "the locked worktree must survive: {message}"
    );
    assert!(
        worktree_registered(&main, &worktree),
        "git must still track the locked worktree: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "the branch must survive a refused removal: {message}"
    );
    assert!(
        message.contains("locked"),
        "the message should say the lock is what is in the way: {message}"
    );
    assert!(
        message.contains(&format!(
            "git worktree unlock {}",
            worktree.to_str().expect("utf-8 path")
        )),
        "the message should hand back the exact unlock command: {message}"
    );
}

/// The lock refusal must not depend on `--force`. Each other lock test in this
/// file passes `--force`. Thus, if the lock check moved under that flag, those
/// tests stay green, but a plain `gitnuke` goes on to `git worktree remove` and
/// prints the raw `fatal:` of git. `--safe` is the path that `gitclean` takes.
/// `hold-worktree` locks a worktree to put it on hold, and each way to nuke
/// that worktree must refuse it with the same code.
#[test]
fn refuses_a_locked_worktree_without_force() {
    for flags in [&[][..], &["--safe"][..]] {
        let fixture = Fixture::new();
        let worktree = fixture.add_worktree("feature-wt", "feature");
        let main = fixture.main_repo();
        fixture.lock_worktree(&worktree, Some("on hold"));

        let mut args = flags.to_vec();
        args.push("feature");
        let output = gitnuke(&main, &args);
        let message = combined(&output);

        assert_exit_code(
            &output,
            exit_codes::LOCKED_WORKTREE,
            &format!("gitnuke {flags:?} must refuse a locked worktree with its own code"),
        );
        assert!(
            worktree.exists(),
            "gitnuke {flags:?}: the locked worktree must survive: {message}"
        );
        assert!(
            worktree_registered(&main, &worktree),
            "gitnuke {flags:?}: git must still track the locked worktree: {message}"
        );
        assert!(
            branch_exists(&main, "feature"),
            "gitnuke {flags:?}: the branch must survive a refused removal: {message}"
        );
    }
}

/// `git worktree lock --reason` records *why* the worktree was locked. That
/// reason is the whole reason the lock is respectable, so the refusal has to
/// quote it back rather than making the caller go look it up.
#[test]
fn locked_worktree_refusal_quotes_the_lock_reason() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();
    fixture.lock_worktree(&worktree, Some("mid-bisect, do not touch"));

    let output = gitnuke(&main, &["--force", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::LOCKED_WORKTREE,
        "a reason does not change the refusal, only what it says",
    );
    assert!(
        message.contains("mid-bisect, do not touch"),
        "the message should quote git's recorded lock reason: {message}"
    );
    assert!(worktree.exists(), "the locked worktree must survive");
    assert!(branch_exists(&main, "feature"), "the branch must survive");
}

/// git prints a non-ASCII lock reason C-quoted and octal-escaped in its
/// porcelain output (`locked "\343\203\254..."`). Echoing that back at the
/// person who typed the reason is not surfacing it.
#[test]
fn locked_worktree_refusal_quotes_a_multibyte_lock_reason() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();
    fixture.lock_worktree(&worktree, Some("レビュー待ち 🎉"));

    let output = gitnuke(&main, &["--force", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::LOCKED_WORKTREE,
        "a multi-byte reason is still just a locked worktree",
    );
    assert!(
        message.contains("レビュー待ち 🎉"),
        "the reason should be readable, not octal-escaped: {message}"
    );
}

/// A dry run is a preflight: `gitnuke -n x` failing has to mean `gitnuke x`
/// fails the same way, so the lock must be reported with the same code there.
#[test]
fn dry_run_reports_a_locked_worktree_refusal() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();
    fixture.lock_worktree(&worktree, Some("held for CI"));

    let output = gitnuke(&main, &["--force", "--dry-run", "feature"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::LOCKED_WORKTREE,
        "a dry run must report the refusal a real run would hit",
    );
    assert!(worktree.exists(), "dry run must not remove the worktree");
    assert!(
        worktree_registered(&main, &worktree),
        "dry run must leave git still tracking the worktree: {message}"
    );
    assert!(
        branch_exists(&main, "feature"),
        "dry run must not delete the branch: {message}"
    );
    assert!(
        message.contains("held for CI"),
        "the dry run should quote the lock reason too: {message}"
    );
}

/// The other half of the contract: the check must key on the lock being *there*,
/// not on the worktree having once been locked. Unlocking puts it straight back
/// in reach of `--force`.
#[test]
fn force_still_nukes_a_worktree_that_was_unlocked_again() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();
    let path = worktree.to_str().expect("utf-8 path");
    fixture.lock_worktree(&worktree, Some("briefly"));
    git(&main, &["worktree", "unlock", path]);

    let output = gitnuke(&main, &["--yes", "--force", "feature"]);

    assert!(
        output.status.success(),
        "an unlocked worktree must still nuke: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !worktree_registered(&main, &worktree),
        "git should no longer track the worktree"
    );
    assert!(
        !branch_exists(&main, "feature"),
        "branch 'feature' should be deleted"
    );
}

/// Uncommitted work is git's other reason to refuse a removal. gitnuke must not
/// delete the branch when that happens — the whole point of the worktree being
/// left standing is that the work inside it is still recoverable.
#[test]
fn keeps_the_branch_when_a_dirty_worktree_is_refused() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("README.md"), "uncommitted work\n").expect("dirty the worktree");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["feature"]);
    let message = combined(&output);

    // gitnuke's own refusal, with its own code — the same shape the submodule
    // gate has, so a caller scripting around exit codes can tell the two apart.
    assert_exit_code(
        &output,
        exit_codes::DIRTY_WORKTREE,
        "gitnuke should refuse a dirty worktree without --force",
    );
    assert!(worktree.exists(), "the dirty worktree must survive");
    assert!(
        branch_exists(&main, "feature"),
        "the branch must survive a refused removal: {message}"
    );
}

#[test]
fn force_nukes_a_dirty_worktree() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("README.md"), "uncommitted work\n").expect("dirty the worktree");
    std::fs::write(worktree.join("scratch.txt"), "untracked\n").expect("add untracked file");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--force", "feature"]);

    assert!(
        output.status.success(),
        "gitnuke --force should nuke a dirty worktree: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !branch_exists(&main, "feature"),
        "branch 'feature' should be deleted"
    );
}

#[test]
fn nukes_a_worktree_given_its_path() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", worktree.to_str().expect("utf-8 path")]);

    assert!(
        output.status.success(),
        "gitnuke failed: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !worktree_registered(&main, &worktree),
        "git should no longer track the worktree"
    );
    assert!(
        !branch_exists(&main, "feature"),
        "branch 'feature' should be deleted"
    );
}

#[test]
fn nukes_a_worktree_given_its_branch_name() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("some-directory", "issue-42");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "issue-42"]);

    assert!(
        output.status.success(),
        "gitnuke failed: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !branch_exists(&main, "issue-42"),
        "branch 'issue-42' should be deleted"
    );
}

#[test]
fn nukes_a_worktree_given_its_directory_name() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("absurd-rock", "feature/login");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "absurd-rock"]);

    assert!(
        output.status.success(),
        "gitnuke failed: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !branch_exists(&main, "feature/login"),
        "branch 'feature/login' should be deleted"
    );
}

/// git refuses to remove the main worktree at all — `fatal: '…' is a main
/// working tree`, with or without `--force` — so gitnuke must fail too.
///
/// The run is deliberately made from a *second* worktree. From inside the main
/// worktree the cwd guard answers first (see
/// `cwd_guard_answers_before_the_main_worktree_refusal`), so a test standing
/// there passes without this rule ever being reached.
#[test]
fn refuses_the_main_worktree() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let elsewhere = fixture.add_worktree("elsewhere-wt", "elsewhere");

    let output = gitnuke(&elsewhere, &["--force", "main"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::GIT_COMMAND_ERROR,
        "gitnuke must never nuke the main worktree",
    );
    assert!(main.exists(), "the main worktree must survive: {message}");
    assert!(
        worktree_registered(&main, &main),
        "git must still track the main worktree: {message}"
    );
    assert!(
        branch_exists(&main, "main"),
        "branch 'main' must survive: {message}"
    );
    assert!(
        message.contains(main.to_str().expect("utf-8 path")),
        "the refusal should name the worktree it is about: {message}"
    );
}

/// The dry run's whole promise is that its verdict is the real run's verdict.
/// The main worktree is the one target no check gitnuke performs can catch —
/// it is neither locked, nor dirty, nor holding submodules — so a preflight
/// that never consults the worktree's *position* in git's listing reports
/// "would remove" for the one worktree that can never be removed.
#[test]
fn dry_run_refuses_the_main_worktree() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let elsewhere = fixture.add_worktree("elsewhere-wt", "elsewhere");

    let output = gitnuke(&elsewhere, &["--dry-run", "main"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::GIT_COMMAND_ERROR,
        "a dry run must report the refusal a real run would hit",
    );
    assert!(
        !message.contains("would remove"),
        "a dry run must not advertise a removal git will never perform: {message}"
    );
    assert!(main.exists(), "dry run must not remove the main worktree");
    assert!(
        worktree_registered(&main, &main),
        "dry run must leave git still tracking the main worktree: {message}"
    );
    assert!(
        branch_exists(&main, "main"),
        "dry run must not delete branch 'main': {message}"
    );
}

/// Standing in the main worktree and naming it trips two rules at once, and the
/// cwd guard owns the case. Whichever way the removal would have ended, a shell
/// left in a deleted directory is the caller's more immediate problem, and exit
/// 6 — not the main-worktree refusal's exit 2 — is what says so.
#[test]
fn cwd_guard_answers_before_the_main_worktree_refusal() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--force", "main"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::INSIDE_TARGET,
        "the cwd guard, not the main-worktree rule, answers this case",
    );
    assert!(main.exists(), "the main worktree must survive: {message}");
    assert!(
        worktree_registered(&main, &main),
        "git must still track the main worktree: {message}"
    );
    assert!(
        branch_exists(&main, "main"),
        "branch 'main' must survive: {message}"
    );
}

#[test]
fn removes_a_detached_head_worktree_without_deleting_a_branch() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.root.join("detached-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().expect("utf-8 path"),
        ],
    );

    let output = gitnuke(&main, &["detached-wt"]);
    let message = combined(&output);

    assert!(output.status.success(), "gitnuke failed: {message}");
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        branch_exists(&main, "main"),
        "no branch should have been deleted: {message}"
    );
    assert!(
        message.contains("detached"),
        "should explain why no branch was deleted: {message}"
    );
}

#[test]
fn reports_an_unknown_target_and_lists_the_known_worktrees() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["no-such-thing"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::WORKTREE_NOT_FOUND,
        "an unknown target should fail",
    );
    assert!(
        message.contains("no-such-thing"),
        "should quote the target back: {message}"
    );
    assert!(
        message.contains(worktree.to_str().expect("utf-8 path")),
        "should list the worktrees that do exist: {message}"
    );
    assert!(worktree.exists(), "nothing should have been removed");
}

/// A near-miss must be a miss end to end, not just in the resolver unit tests.
#[test]
fn never_nukes_a_worktree_whose_branch_merely_contains_the_target() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("wt-421", "issue-421");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["issue-42"]);

    assert_exit_code(
        &output,
        exit_codes::WORKTREE_NOT_FOUND,
        "a substring must not resolve",
    );
    assert!(worktree.exists(), "issue-421's worktree must survive");
    assert!(
        branch_exists(&main, "issue-421"),
        "issue-421 must survive a request to nuke issue-42"
    );
}

/// A name that is one worktree's *directory* and another worktree's *branch* is
/// genuinely ambiguous. gitnuke destroys whatever it resolves, so an ambiguous
/// target has to destroy nothing at all and hand back both candidates.
#[test]
fn refuses_an_ambiguous_target_and_destroys_nothing() {
    let fixture = Fixture::new();
    // "shared" is the directory name of one worktree and the branch of another.
    let by_directory = fixture.add_worktree("shared", "branch-a");
    let by_branch = fixture.add_worktree("other", "shared");
    let main = fixture.main_repo();

    // Run from the main repo so "shared" cannot resolve as a relative path:
    // `<main>/shared` does not exist, only `<root>/shared` does.
    let output = gitnuke(&main, &["shared"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::MULTIPLE_MATCHES,
        "an ambiguous target must be refused",
    );
    assert!(
        by_directory.exists() && worktree_registered(&main, &by_directory),
        "the directory-name match must survive: {message}"
    );
    assert!(
        by_branch.exists() && worktree_registered(&main, &by_branch),
        "the branch-name match must survive: {message}"
    );
    assert!(
        branch_exists(&main, "branch-a") && branch_exists(&main, "shared"),
        "neither branch may be deleted for an ambiguous target: {message}"
    );
    assert!(
        message.contains(by_directory.to_str().expect("utf-8 path"))
            && message.contains(by_branch.to_str().expect("utf-8 path")),
        "both candidates should be listed so the caller can disambiguate: {message}"
    );
}

#[test]
fn nukes_every_target_it_can_and_reports_the_ones_it_cannot() {
    let fixture = Fixture::new();
    let first = fixture.add_worktree("first-wt", "first");
    let second = fixture.add_worktree("second-wt", "second");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "first", "no-such-thing", "second"]);
    let message = combined(&output);

    // The run exits with the *first* failure's code; the only failing target here
    // is the unresolvable one.
    assert_exit_code(
        &output,
        exit_codes::WORKTREE_NOT_FOUND,
        "a failed target should fail the run",
    );
    assert!(!first.exists(), "'first' should have been nuked: {message}");
    assert!(
        !second.exists(),
        "'second' should have been nuked: {message}"
    );
    assert!(
        !branch_exists(&main, "first") && !branch_exists(&main, "second"),
        "both resolvable branches should be deleted: {message}"
    );
    assert!(
        message.contains("no-such-thing"),
        "the unresolvable target should be reported: {message}"
    );
}

/// Naming the same target twice is one instruction, not two. The first pass
/// nukes the worktree and the second finds nothing left to match, so a run that
/// took the list verbatim would report "no worktree matches 'dup'" and exit 3 —
/// an error about its own success, on a tool people script around exit codes.
#[test]
fn nukes_a_repeated_target_once_and_still_succeeds() {
    let fixture = Fixture::new();
    let worktree = fixture.add_worktree("dup-wt", "dup");
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "dup", "dup"]);
    let message = combined(&output);

    assert_exit_code(
        &output,
        exit_codes::SUCCESS,
        "a repeated target is one nuke, not a nuke followed by a failure",
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !worktree_registered(&main, &worktree),
        "git should no longer track the worktree: {message}"
    );
    assert!(
        !branch_exists(&main, "dup"),
        "branch 'dup' should be deleted: {message}"
    );
    assert!(
        !message.contains("no worktree matches"),
        "the second mention must not be reported as a miss: {message}"
    );
}

/// Directory names, branch names and submodule paths can all be multi-byte;
/// none of it may panic or mis-slice.
#[test]
fn nukes_a_worktree_with_multibyte_names_and_submodules() {
    let fixture = Fixture::new();
    fixture.add_submodule();
    let worktree = fixture.add_worktree("日本語テスト", "機能/ログイン-🎉");
    fixture.populate_submodule(&worktree);
    let main = fixture.main_repo();

    let output = gitnuke(&main, &["--yes", "--force", "機能/ログイン-🎉"]);

    assert!(
        output.status.success(),
        "gitnuke should handle multi-byte names: {}",
        combined(&output)
    );
    assert!(!worktree.exists(), "worktree directory should be gone");
    assert!(
        !branch_exists(&main, "機能/ログイン-🎉"),
        "the multi-byte branch should be deleted"
    );
}

#[test]
fn reports_its_version_with_git_metadata() {
    let fixture = Fixture::new();

    let output = gitnuke(&fixture.main_repo(), &["--version"]);
    let version = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "--version should succeed");
    assert!(
        version.starts_with("gitnuke 0.1.0 ("),
        "expected 'gitnuke <version> (<hash>, <status>)', got: {version}"
    );
}

#[test]
fn refuses_to_run_outside_a_git_repository() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let output = gitnuke(tmp.path(), &["anything"]);

    assert_exit_code(
        &output,
        exit_codes::NOT_IN_REPO,
        "gitnuke should fail outside a repo",
    );
    assert!(
        combined(&output).contains("git repository"),
        "should say why: {}",
        combined(&output)
    );
}

/// The exit-code list `gitnuke --help` publishes, one entry per rendered line.
///
/// Stated here rather than derived from the binary for the same reason as
/// `mod exit_codes` above: this is the contract users read, so the test has to
/// spell it out independently.
const HELP_EXIT_CODE_LINES: [&str; 12] = [
    "- 0: Success",
    "- 1: Not in a git repository",
    "- 2: A git command failed",
    "- 3: No worktree matched the target",
    "- 4: The target matched more than one worktree",
    "- 5: The worktree contains submodules and `--force` was not given",
    "- 6: The shell is standing inside the target worktree. For `--this`: the shell function is not loaded, or gitnuke cannot open or write `GITNUKE_CD_FILE`",
    "- 7: The worktree was removed but its branch could not be deleted",
    "- 8: The worktree is locked, which `--force` does not override",
    "- 9: The worktree contains modified or untracked files and `--force` was not given",
    "- 10: No recent commit names the branch, and nobody answered yes",
    "- 11: --shell-setup could not install the shell function",
];

/// The usage examples `gitnuke --help` publishes, as (command, trailing note).
///
/// Each pair has to land on a single rendered line of its own: the command at
/// the start, its explanatory comment at the end.
const HELP_USAGE_EXAMPLES: [(&str, &str); 4] = [
    ("gitnuke ../feature-wt", "# by path"),
    ("gitnuke feature-wt", "# by directory name"),
    ("gitnuke issue-42", "# by branch name"),
    (
        "gitnuke --this",
        "# the worktree you are in (see --shell-setup)",
    ),
];

/// `--help` has to render its long description with the newlines intact.
///
/// clap only keeps the line breaks of a doc comment when the *command* itself
/// carries `verbatim_doc_comment`; the per-flag attributes do not cover the
/// struct's own doc comment. Without it every usage example is jammed onto one
/// line and every exit code runs together as a single paragraph.
#[test]
fn long_help_renders_one_line_per_entry() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let output = gitnuke(tmp.path(), &["--help"]);

    assert!(
        output.status.success(),
        "--help should succeed: {}",
        combined(&output)
    );
    let help = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = help.lines().map(str::trim).collect();

    for entry in HELP_EXIT_CODE_LINES {
        assert!(
            lines.contains(&entry),
            "exit code entry {entry:?} should be a line of its own, got:\n{help}"
        );
    }

    for (command, note) in HELP_USAGE_EXAMPLES {
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(command) && line.ends_with(note)),
            "usage example {command:?} should be a line of its own ending in {note:?}, got:\n{help}"
        );
    }
}

/// Assert the worktree and the branch are both still there.
fn assert_kept(repo: &Path, worktree: &Path, branch: &str, context: &str) {
    assert!(
        worktree_registered(repo, worktree),
        "{context}: the worktree was removed"
    );
    assert!(
        branch_exists(repo, branch),
        "{context}: the branch {branch} was deleted"
    );
}

/// Assert the worktree and the branch are both gone.
fn assert_nuked(repo: &Path, worktree: &Path, branch: &str, context: &str) {
    assert!(
        !worktree_registered(repo, worktree),
        "{context}: the worktree is still there"
    );
    assert!(
        !branch_exists(repo, branch),
        "{context}: the branch {branch} is still there"
    );
}

/// A near miss in the issue number is the typo this gate exists for.
///
/// Main names `issue-421`, the target is `issue-42`, and nobody can answer.
/// The run must refuse. The two ways to skip the question must work after that.
#[test]
fn refuses_an_unnamed_branch_when_nobody_can_answer() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: issue-421");
    let worktree = fixture.add_worktree("typo-wt", "issue-42");

    let output = gitnuke(&main, &["issue-42"]);
    assert_exit_code(
        &output,
        exit_codes::BRANCH_NOT_NAMED,
        "unnamed branch, no terminal",
    );
    assert_kept(&main, &worktree, "issue-42", "unnamed branch, no terminal");
    let text = combined(&output);
    assert!(text.contains("git fetch"), "no fetch advice in: {text}");
    assert!(text.contains("--yes"), "no --yes advice in: {text}");

    let output = gitnuke(&main, &["-n", "-y", "issue-42"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "dry run with -y");
    assert_kept(&main, &worktree, "issue-42", "dry run with -y");

    let output = gitnuke(&main, &["--yes", "issue-42"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "run with --yes");
    assert_nuked(&main, &worktree, "issue-42", "run with --yes");
}

/// `gh pr merge` in a worktree does not move the local `main`.
///
/// The squash commit that names the branch is on `origin/main` only. The gate
/// must read the upstream of `main` too, or it asks about every normal merge.
#[test]
fn reads_the_upstream_of_the_main_branch_too() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let remote = fixture.root.join("origin.git");
    git(
        &fixture.root,
        &["init", "-q", "--bare", "-b", "main", "origin.git"],
    );
    git(
        &main,
        &[
            "remote",
            "add",
            "origin",
            remote.to_str().expect("utf-8 path"),
        ],
    );
    git(&main, &["push", "-q", "-u", "origin", "main"]);
    let worktree = fixture.add_worktree("feature-wt", "feature");

    let control = gitnuke(&main, &["-n", "feature"]);
    assert_exit_code(
        &control,
        exit_codes::BRANCH_NOT_NAMED,
        "control: nothing names feature",
    );

    fixture.commit_on_main("Squash (#9)", "Branch: feature");
    git(&main, &["push", "-q", "origin", "main"]);
    git(&main, &["update-ref", "refs/heads/main", "HEAD~1"]);
    let local_log = git(&main, &["log", "-n", "5", "--format=%B", "main"]);
    assert!(
        !String::from_utf8_lossy(&local_log.stdout).contains("Branch: feature"),
        "the local main must not name the branch"
    );

    let output = gitnuke(&main, &["feature"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "named only upstream");
    assert_nuked(&main, &worktree, "feature", "named only upstream");
    assert!(
        !combined(&output).contains("[y/N]"),
        "gitnuke asked although the upstream names the branch"
    );
}

/// Only the last `RECENT_COMMIT_COUNT` commits count.
///
/// The commit that names `old` is the 11th, so it does not count. The commit
/// that names `edge` is the 10th, so it counts. This pins the off-by-one.
#[test]
fn reads_exactly_the_recent_commit_count() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#2)", "Branch: old");
    fixture.unrelated_commits_on_main(RECENT_COMMIT_COUNT);
    let worktree = fixture.add_worktree("old-wt", "old");

    let output = gitnuke(&main, &["-n", "old"]);
    assert_exit_code(
        &output,
        exit_codes::BRANCH_NOT_NAMED,
        "11th commit names the branch",
    );
    assert_kept(&main, &worktree, "old", "11th commit names the branch");

    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#3)", "Branch: edge");
    fixture.unrelated_commits_on_main(RECENT_COMMIT_COUNT - 1);
    fixture.add_worktree("edge-wt", "edge");

    let output = gitnuke(&main, &["-n", "edge"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "10th commit names the branch");
}

/// `--force` overrides git's refusals about the content of a worktree.
///
/// It does not say which worktree the person meant, so it must not skip the
/// question.
#[test]
fn force_does_not_skip_the_question() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.add_worktree("forced-wt", "forced");

    let output = gitnuke(&main, &["--force", "forced"]);
    assert_exit_code(&output, exit_codes::BRANCH_NOT_NAMED, "--force alone");
    assert_kept(&main, &worktree, "forced", "--force alone");
}

/// A dry run owes the verdict of the real run, and it never asks.
#[test]
fn dry_run_gives_the_verdict_without_asking() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.add_worktree("dry-wt", "dry");

    let output = gitnuke(&main, &["--dry-run", "dry"]);
    assert_exit_code(
        &output,
        exit_codes::BRANCH_NOT_NAMED,
        "dry run of an unnamed branch",
    );
    assert_kept(&main, &worktree, "dry", "dry run of an unnamed branch");
    let text = combined(&output);
    assert!(
        text.contains("a real run asks"),
        "no mention of the real run in: {text}"
    );
    assert!(!text.contains("[y/N]"), "a dry run asked: {text}");

    let output = gitnuke(&main, &["--dry-run", "--yes", "dry"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "dry run with --yes");
    assert_kept(&main, &worktree, "dry", "dry run with --yes");
}

/// A detached worktree has no branch to delete, so nothing can name a typo.
#[test]
fn a_detached_worktree_is_removed_without_a_question() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let branched = fixture.add_worktree("branched-wt", "branched");
    let control = gitnuke(&main, &["-n", "branched"]);
    assert_exit_code(
        &control,
        exit_codes::BRANCH_NOT_NAMED,
        "control: branched worktree",
    );
    assert_kept(&main, &branched, "branched", "control: branched worktree");

    let detached = fixture.root.join("detached-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            detached.to_str().expect("utf-8 path"),
        ],
    );
    let output = gitnuke(&main, &["detached-wt"]);
    assert_exit_code(&output, exit_codes::SUCCESS, "detached worktree");
    assert!(
        !worktree_registered(&main, &detached),
        "the detached worktree is still there"
    );
    assert!(
        !combined(&output).contains("[y/N]"),
        "gitnuke asked about a detached worktree"
    );
}

/// Each target gets its own verdict, and one refusal stops no other target.
#[test]
fn a_refused_target_does_not_stop_the_next_one() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#4)", "Branch: named");
    let named = fixture.add_worktree("named-wt", "named");
    let unnamed = fixture.add_worktree("unnamed-wt", "unnamed");

    let output = gitnuke(&main, &["named", "unnamed"]);
    assert_exit_code(&output, exit_codes::BRANCH_NOT_NAMED, "one named, one not");
    assert_nuked(&main, &named, "named", "the named target");
    assert_kept(&main, &unnamed, "unnamed", "the unnamed target");
}

/// A person at a terminal types `y` and the nuke goes ahead.
#[cfg(unix)]
#[test]
fn removes_the_worktree_when_the_person_types_y() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.add_worktree("yes-wt", "yes-branch");

    let command = gitnuke_command(&main, &["yes-branch"]);
    let output =
        gitscratch::testing::pty::Pty::open(80).run_with_stdin_on_terminal(command, b"y\n");

    let question = format!(
        "Remove worktree {} and delete branch yes-branch? [y/N]",
        worktree.display()
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&question), "no question in: {stderr}");
    assert_exit_code(&output, exit_codes::SUCCESS, "answer y");
    assert_nuked(&main, &worktree, "yes-branch", "answer y");
}

/// A person at a terminal types `n` and nothing is removed.
#[cfg(unix)]
#[test]
fn keeps_everything_when_the_person_types_n() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.add_worktree("no-wt", "no-branch");

    let command = gitnuke_command(&main, &["no-branch"]);
    let output =
        gitscratch::testing::pty::Pty::open(80).run_with_stdin_on_terminal(command, b"n\n");

    let question = format!(
        "Remove worktree {} and delete branch no-branch? [y/N]",
        worktree.display()
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&question), "no question in: {stderr}");
    assert_exit_code(&output, exit_codes::BRANCH_NOT_NAMED, "answer n");
    assert_kept(&main, &worktree, "no-branch", "answer n");
}

/// `--this` nukes the worktree that holds the current directory.
///
/// It starts from the root of the worktree and from a directory deep inside it.
/// Both must name the same worktree. gitnuke then writes the path of the main
/// worktree into the cd file, so the shell function knows where to move the
/// shell.
#[test]
fn this_nukes_the_current_worktree_and_names_the_main_worktree() {
    for nested in [false, true] {
        let fixture = Fixture::new();
        let main = fixture.main_repo();
        fixture.commit_on_main("Squash (#1)", "Branch: feature");
        let worktree = fixture.add_worktree("feature-wt", "feature");
        let start = if nested {
            let deeper = worktree.join("nested").join("deeper");
            std::fs::create_dir_all(&deeper).expect("create nested directory");
            deeper
        } else {
            worktree.clone()
        };
        let cd_file = empty_cd_file(&fixture);
        let context = format!("--this from {}", start.display());

        let output = gitnuke_with_cd_file(&start, &["--this"], &cd_file);

        assert_exit_code(&output, exit_codes::SUCCESS, &context);
        assert_nuked(&main, &worktree, "feature", &context);
        assert_eq!(
            read_cd_file(&cd_file),
            main.to_str().expect("utf-8 path"),
            "{context}: the cd file must name the main worktree"
        );
    }
}

/// `--this` in the main worktree refuses with gitnuke's own words.
///
/// The main worktree is not a linked worktree, and `--this` must not pick
/// another one. With `--yes`, a run without the gate reaches
/// `git worktree remove` and gets the fatal of git. The run must not do this.
/// The refusal leaves the cd file empty and removes nothing.
#[test]
fn this_refuses_the_main_worktree() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let other = fixture.add_worktree("other-wt", "other");
    let cd_file = empty_cd_file(&fixture);

    for args in [&["--this"][..], &["--this", "--yes"][..]] {
        let context = format!("gitnuke {args:?} in the main worktree");
        let output = gitnuke_with_cd_file(&main, args, &cd_file);

        assert_exit_code(&output, exit_codes::GIT_COMMAND_ERROR, &context);
        let text = combined(&output);
        assert!(text.contains("--this"), "{context}: no --this in: {text}");
        assert!(
            text.contains("no linked worktree"),
            "{context}: no explanation in: {text}"
        );
        assert!(
            !text.contains(GIT_FATAL_PREFIX),
            "{context}: the gate did not fire, git refused: {text}"
        );
        assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");
        assert!(main.exists(), "{context}: the main worktree is gone");
        assert_kept(&main, &other, "other", &context);
    }
}

/// `--this` refuses when the shell function is not loaded.
///
/// Without the function, nothing moves the shell out of the deleted directory.
/// The function sets [`CD_FILE_ENV`]. A missing variable and an empty one both
/// mean that the function is absent. The refusal removes nothing and points the
/// user to `--shell-setup`.
#[test]
fn this_refuses_without_the_shell_function() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");

    // Each run starts after the checks of the run before it. A run without the
    // gate removes the worktree, and the next run then has no directory to
    // start in.
    for (context, set_empty) in [("variable unset", false), ("variable empty", true)] {
        let mut command = gitnuke_command(&worktree, &["--this"]);
        if set_empty {
            command.env(CD_FILE_ENV, "");
        }
        let output = command.output().expect("failed to run gitnuke");

        assert_exit_code(&output, exit_codes::INSIDE_TARGET, context);
        assert_kept(&main, &worktree, "feature", context);
        let text = combined(&output);
        assert!(
            text.contains("--shell-setup"),
            "{context}: no --shell-setup advice in: {text}"
        );
    }
}

/// `--this` refuses a cd file that gitnuke cannot open.
///
/// gitnuke writes the destination after it removes the worktree. A bad path
/// found at that point leaves the shell in a deleted directory. gitnuke must
/// open the file first. The refusal removes nothing and names the variable.
///
/// The shell function makes the file with `mktemp`, so gitnuke does not make a
/// missing file. A missing file in a directory that exists gets the same
/// refusal, and the run leaves no new file.
#[test]
fn this_refuses_a_cd_file_it_cannot_open() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let missing_directory = fixture.root.join("no-such-dir").join("cd-file");
    let missing_file = fixture.root.join("no-such-cd-file");

    for (context, cd_file) in [
        (
            "--this with a cd file in a missing directory",
            missing_directory,
        ),
        ("--this with a missing cd file", missing_file),
    ] {
        let output = gitnuke_with_cd_file(&worktree, &["--this"], &cd_file);

        assert_exit_code(&output, exit_codes::INSIDE_TARGET, context);
        assert_kept(&main, &worktree, "feature", context);
        let text = combined(&output);
        assert!(
            text.contains(CD_FILE_ENV),
            "{context}: no {CD_FILE_ENV} in: {text}"
        );
        assert!(!cd_file.exists(), "{context}: gitnuke made the cd file");
    }
}

/// `--this` moves the shell when the worktree goes but the branch stays.
///
/// `--safe` keeps a branch that is not merged, and gitnuke then exits 7 after
/// it removed the worktree. The shell is in a deleted directory at that point.
/// gitnuke must write the main path into the cd file in this case too.
#[test]
fn this_moves_the_shell_when_the_worktree_goes_but_the_branch_stays() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    git(
        &worktree,
        &["commit", "--allow-empty", "-q", "-m", "work in progress"],
    );
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&worktree, &["--this", "--safe"], &cd_file);

    let context = "--this --safe with an unmerged branch";
    assert_exit_code(&output, exit_codes::BRANCH_NOT_DELETED, context);
    assert!(
        !worktree_registered(&main, &worktree),
        "{context}: the worktree is still registered"
    );
    assert!(
        !worktree.exists(),
        "{context}: the directory is still there"
    );
    assert!(
        branch_exists(&main, "feature"),
        "{context}: the branch is gone"
    );
    assert_eq!(
        read_cd_file(&cd_file),
        main.to_str().expect("utf-8 path"),
        "{context}: the cd file must name the main worktree"
    );
}

/// `--this` on a detached worktree asks nothing and still moves the shell.
///
/// Issue #875: a detached-HEAD worktree has no branch, so no question is due.
/// Standard input is null, so a question would give exit 10, not 0. The cd file
/// still names the main worktree.
#[test]
fn this_removes_a_detached_worktree_without_a_question() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let detached = fixture.root.join("detached-wt");
    git(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            detached.to_str().expect("utf-8 path"),
        ],
    );
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&detached, &["--this"], &cd_file);

    let context = "--this on a detached worktree";
    assert_exit_code(&output, exit_codes::SUCCESS, context);
    assert!(
        !worktree_registered(&main, &detached),
        "{context}: the worktree is still registered"
    );
    assert!(
        !detached.exists(),
        "{context}: the directory is still there"
    );
    assert!(
        !combined(&output).contains("[y/N]"),
        "{context}: gitnuke asked a question"
    );
    assert_eq!(
        read_cd_file(&cd_file),
        main.to_str().expect("utf-8 path"),
        "{context}: the cd file must name the main worktree"
    );
    assert!(
        branch_exists(&main, "main"),
        "{context}: the main branch is gone"
    );
}

/// `--this` asks about a branch that no recent commit names.
///
/// The question is a gate of a normal run. Standard input is null, so gitnuke
/// cannot ask, and it exits 10. The worktree stays and the cd file stays empty.
#[test]
fn this_asks_about_a_branch_that_no_recent_commit_names() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&worktree, &["--this"], &cd_file);

    let context = "--this with an unnamed branch";
    assert_exit_code(&output, exit_codes::BRANCH_NOT_NAMED, context);
    assert_kept(&main, &worktree, "feature", context);
    assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");
}

/// `--this` refuses a worktree with uncommitted changes.
///
/// The dirty-tree gate of a normal run applies to `--this`. The refusal removes
/// nothing and leaves the cd file empty.
#[test]
fn this_refuses_uncommitted_changes() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    std::fs::write(worktree.join("untracked.txt"), "work").expect("write untracked file");
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&worktree, &["--this"], &cd_file);

    let context = "--this with an untracked file";
    assert_exit_code(&output, exit_codes::DIRTY_WORKTREE, context);
    assert_kept(&main, &worktree, "feature", context);
    assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");
}

/// `--this --dry-run` removes nothing and writes nothing.
///
/// A dry run owes the verdict of the real run. With a cd file, it succeeds and
/// leaves the cd file empty. Without a cd file, it exits 6, as the real run
/// does.
#[test]
fn this_dry_run_removes_nothing_and_writes_nothing() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&worktree, &["--this", "--dry-run"], &cd_file);

    let context = "--this --dry-run with a cd file";
    assert_exit_code(&output, exit_codes::SUCCESS, context);
    assert_kept(&main, &worktree, "feature", context);
    assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");

    let output = gitnuke(&worktree, &["--this", "--dry-run"]);

    let context = "--this --dry-run without a cd file";
    assert_exit_code(&output, exit_codes::INSIDE_TARGET, context);
    assert_kept(&main, &worktree, "feature", context);
}

/// `--this` takes no target.
///
/// A target and `--this` name the worktree twice. clap refuses the pair as a
/// usage error. The refusal removes nothing and leaves the cd file empty.
#[test]
fn this_takes_no_target() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let cd_file = empty_cd_file(&fixture);

    let output = gitnuke_with_cd_file(&main, &["--this", "feature"], &cd_file);

    let context = "--this with a target";
    assert_exit_code(&output, exit_codes::GIT_COMMAND_ERROR, context);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used with"),
        "{context}: no clap conflict in: {stderr}"
    );
    assert_kept(&main, &worktree, "feature", context);
    assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");
}

/// `--this` refuses to run outside a git repository.
///
/// The exit code is the one of every run outside a repository. The cd file
/// stays empty.
#[test]
fn this_refuses_to_run_outside_a_git_repository() {
    let dir = tempfile::tempdir().expect("create temporary directory");
    let cd_file = dir.path().join("cd-file");
    std::fs::write(&cd_file, "").expect("create the cd file");

    let output = gitnuke_with_cd_file(dir.path(), &["--this"], &cd_file);

    let context = "--this outside a repository";
    assert_exit_code(&output, exit_codes::NOT_IN_REPO, context);
    assert_eq!(read_cd_file(&cd_file), "", "{context}: the cd file changed");
}

/// A shell that runs the installed gitnuke function.
///
/// The function is zsh and bash code. A test that runs it in one shell proves
/// nothing about the other, so each test body runs in both.
#[cfg(unix)]
#[derive(Debug, Clone, Copy)]
enum TestShell {
    Zsh,
    Bash,
}

#[cfg(unix)]
impl TestShell {
    /// Build the command that starts this shell with no startup file.
    ///
    /// zsh starts with `-f` and bash with `--noprofile --norc`. Neither shell
    /// then reads a startup file of the developer. Each shell has its own
    /// `fixture_command` call, so the spawn ban sees a literal program name.
    fn command(self) -> Command {
        match self {
            TestShell::Zsh => {
                let mut command = childenv::fixture_command("zsh");
                command.arg("-f");
                command
            }
            TestShell::Bash => {
                let mut command = childenv::fixture_command("bash");
                command.args(["--noprofile", "--norc"]);
                command
            }
        }
    }

    /// The value for `SHELL`. `shellsetup` reads only its base name.
    fn shell_variable(self) -> &'static str {
        match self {
            TestShell::Zsh => "/bin/zsh",
            TestShell::Bash => "/bin/bash",
        }
    }

    /// The rc file that `--shell-setup` writes in an empty home.
    fn rc_file(self) -> &'static str {
        match self {
            TestShell::Zsh => ".zshrc",
            TestShell::Bash => ".bashrc",
        }
    }

    /// The name that the shell reports as `$0` in the test script.
    fn script_name(self) -> &'static str {
        match self {
            TestShell::Zsh => "zsh-test",
            TestShell::Bash => "bash-test",
        }
    }
}

/// Both shells, for a test that must hold in each of them.
#[cfg(unix)]
const TEST_SHELLS: [TestShell; 2] = [TestShell::Zsh, TestShell::Bash];

/// The directories that one run of the installed function needs.
///
/// All three live under the fixture root, which is unique for each test.
#[cfg(unix)]
struct ShellHome {
    /// An empty `HOME`, so `--shell-setup` writes the rc file there.
    home: PathBuf,
    /// Holds a symlink named `gitnuke` to the real binary. The function calls
    /// `command gitnuke`, so this directory must come first on `PATH`.
    bin: PathBuf,
    /// The `TMPDIR` of the function. It must be empty after each run.
    tmp: PathBuf,
}

#[cfg(unix)]
impl ShellHome {
    /// Make the three directories and the symlink under the fixture root.
    fn new(fixture: &Fixture) -> Self {
        let home = fixture.root.join("shell-home");
        let bin = fixture.root.join("shell-bin");
        let tmp = fixture.root.join("shell-tmp");
        for directory in [&home, &bin, &tmp] {
            std::fs::create_dir_all(directory).expect("create shell directory");
        }
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_gitnuke"), bin.join("gitnuke"))
            .expect("link the gitnuke binary");
        ShellHome { home, bin, tmp }
    }
}

/// Run `gitnuke --shell-setup` from `home.home`, which is not a repository.
///
/// The environment holds only `HOME`, `SHELL` and `PATH`. The directory is not
/// a git repository, so the run proves that `--shell-setup` needs none.
#[cfg(unix)]
fn install_shell_function(shell: TestShell, home: &ShellHome) -> Output {
    install_with_shell_variable(shell.shell_variable(), home)
}

/// Run `gitnuke --shell-setup` with a chosen value for `SHELL`.
#[cfg(unix)]
fn install_with_shell_variable(shell_variable: &str, home: &ShellHome) -> Output {
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_gitnuke"));
    command
        .env_clear()
        .env("HOME", &home.home)
        .env("SHELL", shell_variable)
        .env("PATH", "/usr/bin:/bin")
        .arg("--shell-setup")
        .current_dir(&home.home)
        .stdin(std::process::Stdio::null());
    command
        .output()
        .expect("failed to run gitnuke --shell-setup")
}

/// Run the installed function in a shell, and report where the shell ends.
///
/// The shell sources the rc file, moves to `start`, and runs `gitnuke <args>`.
/// It prints its final directory on a line that starts with `PWD=`. Each path
/// and each argument is a positional parameter. The script text holds no
/// runtime value. Standard input is null, so there is no terminal.
///
/// Returns the output and the final directory. The function must remove its
/// temporary file, so the helper asserts that `home.tmp` is empty.
#[cfg(unix)]
fn run_installed_function(
    shell: TestShell,
    home: &ShellHome,
    start: &Path,
    args: &[&str],
) -> (Output, PathBuf) {
    let script = match shell {
        TestShell::Zsh => ZSH_SCRIPT,
        TestShell::Bash => BASH_SCRIPT,
    };
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(home.bin.clone()).chain(std::env::split_paths(&inherited)),
    )
    .expect("join PATH");
    let mut command = shell.command();
    command
        .env_clear()
        .env("HOME", &home.home)
        .env("PATH", path)
        .env("TMPDIR", &home.tmp)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args(["-c", script, shell.script_name()])
        .arg(start)
        .args(args)
        .stdin(std::process::Stdio::null());
    let output = command.output().expect("failed to run the shell");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let final_dir = stdout
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("PWD="))
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("the shell printed no PWD line:\n{}", combined(&output)));
    let leftovers: Vec<_> = std::fs::read_dir(&home.tmp)
        .expect("read TMPDIR")
        .map(|entry| entry.expect("read entry").file_name())
        .collect();
    assert!(
        leftovers.is_empty(),
        "the function left temporary files behind: {leftovers:?}"
    );
    (output, final_dir)
}

/// The script that the zsh test shell runs. `$1` is the start directory.
#[cfg(unix)]
const ZSH_SCRIPT: &str = r#"source "$HOME/.zshrc" || exit 98; cd -- "$1" || exit 99; shift; gitnuke "$@"; __rc=$?; printf "PWD=%s\n" "$PWD"; exit "$__rc""#;

/// The script that the bash test shell runs. `$1` is the start directory.
#[cfg(unix)]
const BASH_SCRIPT: &str = r#"source "$HOME/.bashrc" || exit 98; cd -- "$1" || exit 99; shift; gitnuke "$@"; __rc=$?; printf "PWD=%s\n" "$PWD"; exit "$__rc""#;

/// The shared body: `--this` through the installed function moves the shell.
///
/// The caller gives the fixture, so a caller can choose a root whose path holds
/// a space.
#[cfg(unix)]
fn assert_function_moves_shell_after_this(shell: TestShell, fixture: Fixture) {
    let main = fixture.main_repo();
    fixture.commit_on_main("Squash (#1)", "Branch: feature");
    let worktree = fixture.add_worktree("feature-wt", "feature");
    let nested = worktree.join("nested");
    std::fs::create_dir_all(&nested).expect("create nested directory");
    let home = ShellHome::new(&fixture);
    let context = format!("{shell:?}: --this through the installed function");

    let install = install_shell_function(shell, &home);
    assert_exit_code(&install, exit_codes::SUCCESS, &context);
    let rc = std::fs::read_to_string(home.home.join(shell.rc_file())).expect("read the rc file");
    assert!(
        rc.contains("function gitnuke()"),
        "{context}: rc file:\n{rc}"
    );

    let (output, final_dir) = run_installed_function(shell, &home, &nested, &["--this"]);

    assert_exit_code(&output, exit_codes::SUCCESS, &context);
    assert_eq!(
        final_dir, main,
        "{context}: the shell must end in the main worktree"
    );
    assert_nuked(&main, &worktree, "feature", &context);
}

/// The function moves a zsh shell to the main worktree after `--this`.
#[cfg(unix)]
#[test]
fn installed_function_moves_the_zsh_shell_to_the_main_worktree_after_this() {
    assert_function_moves_shell_after_this(TestShell::Zsh, Fixture::new());
}

/// The function moves a bash shell to the main worktree after `--this`.
#[cfg(unix)]
#[test]
fn installed_function_moves_the_bash_shell_to_the_main_worktree_after_this() {
    assert_function_moves_shell_after_this(TestShell::Bash, Fixture::new());
}

/// The function quotes each path, so it moves the shell when every path holds
/// a space: the main worktree, `HOME`, `TMPDIR` and the `PATH` entry.
#[cfg(unix)]
#[test]
fn installed_function_moves_the_shell_when_the_paths_hold_a_space() {
    for shell in TEST_SHELLS {
        assert_function_moves_shell_after_this(shell, Fixture::with_space_in_root());
    }
}

/// After a refusal, the function leaves the shell where it was.
///
/// No commit names the branch, and the shell has no terminal. `--this` exits
/// with code 10 and writes nothing to the cd file. The worktree still exists,
/// so the shell must stay inside it.
#[cfg(unix)]
#[test]
fn installed_function_keeps_the_shell_in_place_after_a_refusal() {
    for shell in TEST_SHELLS {
        let fixture = Fixture::new();
        let main = fixture.main_repo();
        let worktree = fixture.add_worktree("feature-wt", "feature");
        let nested = worktree.join("nested");
        std::fs::create_dir_all(&nested).expect("create nested directory");
        let home = ShellHome::new(&fixture);
        let context = format!("{shell:?}: a refused --this");
        assert_exit_code(
            &install_shell_function(shell, &home),
            exit_codes::SUCCESS,
            &context,
        );

        let (output, final_dir) = run_installed_function(shell, &home, &nested, &["--this"]);

        assert_exit_code(&output, exit_codes::BRANCH_NOT_NAMED, &context);
        assert_eq!(final_dir, nested, "{context}: the shell must not move");
        assert_kept(&main, &worktree, "feature", &context);
    }
}

/// A run with a target never moves the shell.
///
/// The shell stands in `b-wt` and nukes `a`. The function must leave the shell
/// in `b-wt`, because only `--this` asks for a move.
#[cfg(unix)]
#[test]
fn installed_function_does_not_move_the_shell_for_a_target() {
    for shell in TEST_SHELLS {
        let fixture = Fixture::new();
        let main = fixture.main_repo();
        fixture.commit_on_main("Squash (#1)", "Branch: a");
        let a_worktree = fixture.add_worktree("a-wt", "a");
        let b_worktree = fixture.add_worktree("b-wt", "b");
        let home = ShellHome::new(&fixture);
        let context = format!("{shell:?}: a run with a target");
        assert_exit_code(
            &install_shell_function(shell, &home),
            exit_codes::SUCCESS,
            &context,
        );

        let (output, final_dir) = run_installed_function(shell, &home, &b_worktree, &["a"]);

        assert_exit_code(&output, exit_codes::SUCCESS, &context);
        assert_eq!(final_dir, b_worktree, "{context}: the shell must not move");
        assert_nuked(&main, &a_worktree, "a", &context);
        assert_kept(&main, &b_worktree, "b", &context);
    }
}

/// `--shell-setup` refuses a shell that it does not know.
///
/// The exit code is 11. The output holds the block to add by hand. The run
/// writes no rc file.
#[cfg(unix)]
#[test]
fn shell_setup_refuses_an_unsupported_shell() {
    let fixture = Fixture::new();
    let home = ShellHome::new(&fixture);

    let output = install_with_shell_variable("/usr/bin/fish", &home);

    assert_exit_code(
        &output,
        exit_codes::SHELL_SETUP_FAILED,
        "an unsupported shell",
    );
    assert!(
        combined(&output).contains("function gitnuke()"),
        "the output must hold the block to add by hand:\n{}",
        combined(&output)
    );
    for rc in [".zshrc", ".bashrc", ".bash_profile"] {
        assert!(
            !home.home.join(rc).exists(),
            "{rc} must not exist after a refusal"
        );
    }
}

/// A run through [`gitnuke_command`] that reaches `--shell-setup` writes no rc
/// file.
///
/// Each run turns off one of the two layers, [`STRAY_SHELL`] and
/// [`STRAY_HOME`], so the test proves that each layer alone stops the write.
/// Without them, such a run writes into the shell config of the developer.
#[test]
fn a_stray_shell_setup_writes_no_rc_file() {
    let tmp = tempfile::tempdir().expect("tempdir");

    let output = gitnuke(tmp.path(), &["--shell-setup"]);
    assert_exit_code(
        &output,
        exit_codes::SHELL_SETUP_FAILED,
        "both layers: the stray shell and the stray home",
    );

    let output = gitnuke_command(tmp.path(), &["--shell-setup"])
        .env("SHELL", "/bin/zsh")
        .output()
        .expect("failed to run gitnuke");
    assert_exit_code(
        &output,
        exit_codes::SHELL_SETUP_FAILED,
        "the stray home alone, with a shell that shellsetup knows",
    );
    assert!(!Path::new(STRAY_HOME).exists(), "the run made {STRAY_HOME}");
}

/// `--shell-setup` conflicts with a target and with `--this`.
///
/// clap refuses the pair with exit code 2 and says that the two flags cannot
/// be used together. The run gets a home of its own, so a broken refusal
/// installs the function into a temporary rc file and not into the real one.
#[cfg(unix)]
#[test]
fn shell_setup_takes_no_target() {
    let fixture = Fixture::new();
    let main = fixture.main_repo();
    let home = ShellHome::new(&fixture);
    for args in [
        &["--shell-setup", "feature"][..],
        &["--shell-setup", "--this"][..],
    ] {
        let output = gitnuke_command(&main, args)
            .env("HOME", &home.home)
            .env("SHELL", TestShell::Zsh.shell_variable())
            .output()
            .expect("failed to run gitnuke");

        assert_exit_code(&output, exit_codes::GIT_COMMAND_ERROR, &format!("{args:?}"));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("cannot be used with"),
            "{args:?}: stderr must name the conflict:\n{}",
            combined(&output)
        );
    }
}

/// A second `--shell-setup` replaces the block and does not add a copy.
///
/// This property belongs to `shellsetup`. The test pins it for gitnuke.
#[cfg(unix)]
#[test]
fn shell_setup_twice_keeps_one_copy() {
    let fixture = Fixture::new();
    let home = ShellHome::new(&fixture);

    for run in ["first", "second"] {
        let output = install_shell_function(TestShell::Zsh, &home);
        assert_exit_code(&output, exit_codes::SUCCESS, run);
    }

    let rc = std::fs::read_to_string(home.home.join(".zshrc")).expect("read the rc file");
    let marker = "# gitnuke - Nuke a worktree shell integration";
    assert_eq!(
        rc.lines().filter(|line| *line == marker).count(),
        1,
        "the marker must appear once:\n{rc}"
    );
    assert_eq!(
        rc.matches("function gitnuke()").count(),
        1,
        "the function must appear once:\n{rc}"
    );
}
