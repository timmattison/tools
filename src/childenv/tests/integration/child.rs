//! A child process for a test that needs `GIT_` variables in the real
//! environment.
//!
//! No test of this binary sets a variable in its own process. Cargo runs the
//! tests of one binary on many threads, so a `set_var` changes what each other
//! test sees. Such a test starts the test binary again instead, and it sets the
//! variables on that child only.
//!
//! `gitscratch::testing::run_child_half` does the same job for the other
//! crates. `childenv` has no dependencies on purpose, thus it has its own copy.

/// The variable that tells a test it runs as the child.
const MARKER: &str = "CHILDENV_TEST_CHILD";

/// Printed by a child that ran its body to the end, and required by the parent.
///
/// libtest exits zero when `--exact` matches no test. The path of a test in a
/// module is longer than the name of its function, so a path with no module
/// matches nothing. Only a child that reached the end of its body prints this
/// line.
const BODY_RAN: &str = "CHILDENV_TEST_BODY_RAN";

/// Run `body` in a child process that holds `variables`.
///
/// `test_path` is the path of the calling test, with its module. In the child,
/// this function runs `body` and prints [`BODY_RAN`]. In the parent, it starts
/// the test binary again with `variables`, and asserts that the child passed and
/// printed that line.
pub fn in_child_with<'a>(
    test_path: &str,
    variables: impl IntoIterator<Item = (&'a str, &'a str)>,
    body: impl FnOnce(),
) {
    if std::env::var_os(MARKER).is_some() {
        body();
        println!("{BODY_RAN}");
        return;
    }

    let exe = std::env::current_exe().expect("the path of the test binary");
    let mut child = childenv::fixture_command(exe);
    child
        .args(["--exact", test_path, "--nocapture"])
        .env(MARKER, "1")
        .envs(variables);
    let output = child.output().expect("start the test binary again");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "the child test {test_path} failed:\n{stdout}\n{stderr}",
    );
    assert!(
        stdout.contains(BODY_RAN),
        "the child test {test_path} ran no body, because `--exact` matched no test:\n{stdout}\n{stderr}",
    );
}
