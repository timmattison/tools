//! Guard tests for `repo_guards::wait_bounds::audit`.
//!
//! Each fixture test writes a real workspace on disk and gives it to the real
//! `audit()`. Each fixture holds one syntactic form, because each form is a
//! separate way for the guard to see nothing. The forms that the guard must not
//! report have the same weight: sample data, a product option, and the argument
//! of a `sleep` are not limits of a wait.
//!
//! Parallel safety: each fixture lives in its own `tempfile::TempDir`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use repo_guards::wait_bounds::{self, Offender, Report, WaitBoundsError};
use tempfile::TempDir;

/// Writes `text` to `root/relative`, and makes the parent directories.
fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("a fixture path has a parent"))
        .expect("create the fixture directory");
    fs::write(&path, text).expect("write the fixture file");
}

/// A workspace with one member, whose files are `files`. Each path starts at the
/// directory of the member.
fn workspace(files: &[(&str, &str)]) -> TempDir {
    let temp = TempDir::new().expect("create the temporary directory");
    let root = temp.path();
    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");
    write(
        root,
        "src/one/Cargo.toml",
        "[package]\nname = \"one\"\nedition = \"2021\"\n",
    );
    write(root, "src/one/src/lib.rs", "");
    for (relative, text) in files {
        write(root, &format!("src/one/{relative}"), text);
    }
    temp
}

/// The verdict for a member whose files are `files`.
fn audit(files: &[(&str, &str)]) -> Report {
    let fixture = workspace(files);
    wait_bounds::audit(fixture.path()).expect("the audit reaches a verdict")
}

/// The verdict for one test function whose body is `body`.
fn audit_body(body: &str) -> Report {
    audit(&[(
        "tests/cli.rs",
        &format!("#[test]\nfn waits() {{\n{body}\n}}\n"),
    )])
}

/// Each offender as its constant, or `None` for a value with no constant, and
/// its time.
fn found(report: &Report) -> Vec<(Option<&str>, Duration)> {
    report
        .offenders()
        .iter()
        .map(|offender| (offender.constant(), offender.time()))
        .collect()
}

/// Asserts that the body of a test holds one wait of `time` with no constant.
fn assert_literal(body: &str, time: Duration) {
    let report = audit_body(body);
    assert_eq!(found(&report), [(None, time)], "{body}\n{report}");
}

/// Asserts that the guard reports nothing in the body of a test.
fn assert_clean(body: &str) {
    let report = audit_body(body);
    assert!(report.is_compliant(), "{body}\n{report}");
}

/// The verdict for a member that has `source` in a file below `src`, and one
/// integration test with no wait.
fn audit_source(source: &str) -> Report {
    audit(&[
        ("src/worker.rs", source),
        ("tests/cli.rs", "#[test]\nfn nothing() {}\n"),
    ])
}

const TWO_SECONDS: Duration = Duration::from_secs(2);

/// A function that waits for an event for [`TWO_SECONDS`].
const SHORT_WAIT: &str = "fn waits() { receiver.recv_timeout(Duration::from_secs(2)); }";

// ---------------------------------------------------------------------------
// The forms that the guard refuses.
// ---------------------------------------------------------------------------

#[test]
fn a_constant_whose_name_says_timeout_is_refused() {
    let report = audit(&[(
        "tests/cli.rs",
        "use std::time::Duration;\n\nconst LINE_TIMEOUT: Duration = Duration::from_secs(5);\n",
    )]);

    assert_eq!(
        found(&report),
        [(Some("LINE_TIMEOUT"), Duration::from_secs(5))],
        "{report}"
    );
    let offender = &report.offenders()[0];
    assert_eq!(offender.path(), Path::new("src/one/tests/cli.rs"));
    assert_eq!(offender.line(), 3);
}

#[test]
fn a_literal_in_a_wait_call_is_refused() {
    let report = audit_body("    receiver.recv_timeout(Duration::from_secs(2)).unwrap();");
    assert_eq!(found(&report), [(None, TWO_SECONDS)], "{report}");
    assert_eq!(report.offenders()[0].line(), 3);

    for body in [
        "wait_for(\"ready\", Duration::from_secs(2));",
        "tokio::time::timeout(Duration::from_secs(2), task).await;",
        "stream.set_read_timeout(Some(Duration::from_secs(2)));",
        "child.wait_or_kill(&Duration::from_millis(2_000));",
        "wait_for(std::time::Duration::from_secs_f64(2.0));",
        "wait_for(Duration::from_nanos(2_000_000_000));",
        "wait_for(Duration::from_micros(2_000_000));",
        "wait_for(Duration::from_mins(1) / 30);",
        "wait_for(Duration::from_hours(1) / 1_800);",
        "wait_for(Duration::new(1, 1_000_000_000));",
        "wait_for(Duration::try_from_secs_f64(2.0).unwrap());",
        "wait_for(Duration::from_secs(u64::from(2_u32)));",
    ] {
        assert_literal(body, TWO_SECONDS);
    }
}

#[test]
fn a_constant_in_a_wait_call_is_refused_whatever_its_name_says() {
    let report = audit(&[(
        "tests/cli.rs",
        "const PATIENT: Duration = Duration::from_secs(2);\n\
         static LINE: Duration = Duration::from_secs(5);\n\
         #[test]\nfn waits() {\n    receiver.recv_timeout(PATIENT);\n    other.recv_timeout(PATIENT);\n    \
         other.recv_timeout(LINE);\n}\n",
    )]);
    assert_eq!(
        found(&report),
        [
            (Some("PATIENT"), TWO_SECONDS),
            (Some("LINE"), Duration::from_secs(5)),
        ],
        "one constant is one offender, and its line is the line of the constant: {report}"
    );
    assert_eq!(report.offenders()[0].line(), 1);
}

#[test]
fn a_constant_of_a_different_test_file_is_refused() {
    let report = audit(&[
        (
            "tests/support/mod.rs",
            "pub struct Limits;\nimpl Limits {\n    pub const EVENT: Duration = Duration::from_secs(2);\n}\n\
             pub const LINE_SECS: u64 = 5;\n",
        ),
        (
            "tests/cli.rs",
            "mod support;\n#[test]\nfn waits() {\n    \
             receiver.recv_timeout(support::Limits::EVENT);\n    \
             receiver.recv_timeout(Duration::from_secs(support::LINE_SECS));\n}\n",
        ),
    ]);
    assert_eq!(
        found(&report),
        [
            (Some("EVENT"), TWO_SECONDS),
            (Some("LINE_SECS"), Duration::from_secs(5)),
        ],
        "{report}"
    );
    assert_eq!(
        report.offenders()[0].path(),
        Path::new("src/one/tests/support/mod.rs")
    );
}

#[test]
fn a_short_deadline_is_refused() {
    for body in [
        "let deadline = Instant::now() + Duration::from_secs(2);",
        "let start = Instant::now();\nwhile Instant::now() < start + Duration::from_secs(2) {}",
        "let deadline = Instant::now().checked_add(Duration::from_secs(2)).unwrap();",
        "let limit = Duration::from_secs(2);\nlet deadline = Instant::now() + limit;",
        "let mut end = Instant::now();\nend += Duration::from_secs(2);",
        "let deadline = Some(Instant::now() + Duration::from_secs(2));",
        "let deadline = overall.min(Instant::now() + Duration::from_secs(2));",
        "let deadline = std::cmp::min(overall, Instant::now() + Duration::from_secs(2));",
        "let deadline = Box::new(Instant::now() + Duration::from_secs(2));",
    ] {
        assert_literal(body, TWO_SECONDS);
    }
}

#[test]
fn a_short_deadline_from_an_instant_in_a_variable_is_refused() {
    for wait in [
        "while Instant::now() < end {}",
        "if end <= Instant::now() { panic!(\"no line came\"); }",
        "assert!(Instant::now() < end, \"no line came\");",
        "receiver.recv_timeout(end - Instant::now());",
        "receiver.recv_timeout(end.duration_since(Instant::now()));",
        "receiver.recv_timeout(end.saturating_duration_since(Instant::now()));",
        "receiver.recv_timeout(end.checked_duration_since(Instant::now()).unwrap());",
        "let left = end.saturating_duration_since(Instant::now());\nreceiver.recv_timeout(left);",
        "tokio::time::timeout_at(end, task).await;",
        "until(end);",
    ] {
        let report = audit(&[
            (
                "tests/support/mod.rs",
                "pub fn until(end: Instant) { while Instant::now() < end {} }\n",
            ),
            (
                "tests/cli.rs",
                &format!(
                    "#[test]\nfn waits() {{\nlet start = Instant::now();\n\
                     let end = start + Duration::from_secs(2);\n{wait}\n}}\n"
                ),
            ),
        ]);
        assert_eq!(found(&report), [(None, TWO_SECONDS)], "{wait}\n{report}");
    }
}

#[test]
fn a_comparison_with_an_elapsed_time_is_refused() {
    for body in [
        "assert!(start.elapsed() < Duration::from_secs(2));",
        "assert!(Duration::from_secs(2) >= start.elapsed(), \"it took {:?}\", start.elapsed());",
        "while start.elapsed() < Duration::from_secs(2) { look(); }",
        "if start.elapsed() > Duration::from_secs(2) { panic!(\"no line came\"); }",
        "assert!(start.elapsed().as_secs() < 2);",
        "assert!(start.elapsed().as_millis() < 2_000);",
        "assert!(start.elapsed().as_micros() < 2_000_000);",
        "assert!(start.elapsed().as_nanos() < 2_000_000_000);",
        "let elapsed = start.elapsed();\nassert!(done && elapsed <= Duration::from_secs(2));",
        "let took = Instant::now() - Instant::now();\nassert!(took < Duration::from_secs(2));",
        "assert!(run.elapsed < Duration::from_secs(2));",
        "let (output, waited) = run();\nassert!(waited < Duration::from_secs(2));",
        "let base = start.elapsed();\nassert!(start.elapsed() < base + Duration::from_secs(2));",
    ] {
        assert_literal(body, TWO_SECONDS);
    }
}

#[test]
fn a_limit_that_a_helper_of_the_tests_waits_for_is_refused() {
    let report = audit(&[
        (
            "tests/support/mod.rs",
            "pub fn read(needle: &str, limit: Duration) {\n    let end = Instant::now() + limit;\n}\n\
             pub fn read_all(limit: Duration) { read(\"all\", limit); }\n\
             pub fn read_secs(secs: u64) { read_all(Duration::from_secs(secs)); }\n\
             pub fn look(times: usize) { wait_for(times); }\n\
             pub fn until(end: Instant) { while Instant::now() < end {} }\n\
             impl Reader { pub fn line(&self, limit: Duration) { wait_for(limit); } }\n\
             pub trait Lines { fn last(&self, limit: Duration) { wait_for(limit); } }\n",
        ),
        (
            "tests/cli.rs",
            "mod support;\n#[test]\nfn waits() {\n    \
             support::read(\"a\", Duration::from_secs(1));\n    \
             support::read_all(Duration::from_secs(2));\n    \
             support::read_secs(3);\n    \
             support::look(4);\n    \
             support::until(Instant::now() + Duration::from_secs(5));\n    \
             reader.line(Duration::from_secs(6));\n    \
             reader.last(Duration::from_secs(7));\n}\n",
        ),
    ]);
    let times: Vec<u64> = report
        .offenders()
        .iter()
        .map(|offender| offender.time().as_secs())
        .collect();
    assert_eq!(times, [1, 2, 3, 5, 6, 7], "{report}");
}

#[test]
fn a_wait_in_the_body_of_a_macro_is_refused() {
    for body in [
        "assert!(receiver.recv_timeout(Duration::from_secs(2)).is_ok(), \"no line\");",
        "assert!(matches!(receiver.recv_timeout(Duration::from_secs(2)), Ok(line) if line.is_empty()));",
        "check! { let line = receiver.recv_timeout(Duration::from_secs(2)); drop(line); }",
        "tokio::select! {\n    line = read() => drop(line),\n    \
         () = wait_for(Duration::from_secs(2)) => panic!(\"no line\"),\n}",
    ] {
        assert_literal(body, TWO_SECONDS);
    }
}

#[test]
fn a_time_that_arithmetic_makes_short_is_refused() {
    for body in [
        "receiver.recv_timeout(Duration::from_secs(1) * 2);",
        "receiver.recv_timeout(Duration::from_secs(1) + Duration::from_millis(1_000));",
        "receiver.recv_timeout(testwait::EVENT_BOUND / 30);",
        "receiver.recv_timeout(remaining.min(Duration::from_secs(2)));",
        "receiver.recv_timeout(Duration::from_secs(2).saturating_sub(spent));",
    ] {
        assert_literal(body, TWO_SECONDS);
    }
}

#[test]
fn a_quiet_name_that_also_names_a_limit_is_refused() {
    let report = audit(&[(
        "tests/cli.rs",
        "const SETTLE_TIMEOUT: Duration = Duration::from_secs(2);\n\
         #[test]\nfn waits() { receiver.recv_timeout(SETTLE_TIMEOUT); }\n",
    )]);
    assert_eq!(
        found(&report),
        [(Some("SETTLE_TIMEOUT"), TWO_SECONDS)],
        "{report}"
    );
}

#[test]
fn a_short_name_in_a_part_of_a_limit_does_not_excuse_the_limit() {
    for (limit, millis) in [
        ("Duration::from_secs(2) * POLL_ATTEMPTS", 6_000),
        ("POLL_ATTEMPTS * Duration::from_secs(2)", 6_000),
        ("Duration::from_secs(POLL_ATTEMPTS * 2)", 6_000),
        ("Duration::from_secs(6) / POLL_ATTEMPTS", 2_000),
        ("Duration::from_secs(5) + SETTLE", 5_300),
        ("SETTLE + Duration::from_secs(5)", 5_300),
        ("Duration::from_secs(5) - SETTLE", 4_700),
    ] {
        let report = audit(&[(
            "tests/cli.rs",
            &format!(
                "const POLL_ATTEMPTS: u32 = 3;\n\
                 const SETTLE: Duration = Duration::from_millis(300);\n\
                 #[test]\nfn waits() {{ receiver.recv_timeout({limit}); }}\n"
            ),
        )]);
        assert_eq!(
            found(&report),
            [(None, Duration::from_millis(millis))],
            "{limit}\n{report}"
        );
    }
}

#[test]
fn the_report_tells_what_to_do() {
    let report = audit_body("receiver.recv_timeout(Duration::from_secs(2));").to_string();
    for part in [
        "src/one/tests/cli.rs:3",
        "2s",
        "recv_timeout",
        "testwait::EVENT_BOUND",
        "QUIET",
        "SETTLE",
        "POLL",
    ] {
        assert!(
            report.contains(part),
            "the report names {part:?}:\n{report}"
        );
    }
}

// ---------------------------------------------------------------------------
// The forms that the guard does not refuse.
// ---------------------------------------------------------------------------

#[test]
fn a_quiet_time_a_settle_time_and_a_poll_interval_pass() {
    let report = audit(&[(
        "tests/cli.rs",
        "const QUIET: Duration = Duration::from_millis(500);\n\
         const SETTLE_BEFORE_SIGNAL: Duration = Duration::from_millis(300);\n\
         const POLL_INTERVAL: Duration = Duration::from_millis(20);\n\
         const QUIET_MS: u64 = 500;\n\
         const QUIET_SECS: u64 = 1;\n\
         fn stays_silent(quiet: Duration) { receiver.recv_timeout(quiet); }\n\
         #[test]\nfn waits() {\n    \
         assert!(receiver.recv_timeout(QUIET).is_err());\n    \
         assert!(receiver.recv_timeout(Duration::from_millis(QUIET_MS)).is_err());\n    \
         let settled = Instant::now() + SETTLE_BEFORE_SIGNAL;\n    \
         while start.elapsed() < QUIET * 2 {}\n    \
         receiver.recv_timeout(2 * QUIET / 3);\n    \
         receiver.recv_timeout(QUIET + SETTLE_BEFORE_SIGNAL);\n    \
         receiver.recv_timeout(Duration::new(QUIET_SECS, 0) - POLL_INTERVAL);\n    \
         lines.wait_timeout(guard, remaining.min(POLL_INTERVAL));\n    \
         stays_silent(QUIET);\n}\n",
    )]);
    assert!(report.is_compliant(), "{report}");
}

#[test]
fn a_limit_of_60_seconds_or_more_passes() {
    for body in [
        "receiver.recv_timeout(testwait::EVENT_BOUND);",
        "receiver.recv_timeout(testwait::EVENT_BOUND * 2);",
        "receiver.recv_timeout(Duration::from_secs(60));",
        "receiver.recv_timeout(Duration::from_millis(60_000));",
        "receiver.recv_timeout(Duration::from_mins(1));",
        "let deadline = Instant::now() + Duration::from_secs(600);",
        "assert!(start.elapsed().as_secs() < 60);",
        // The fallback applies only after the deadline.
        "let deadline = Instant::now() + Duration::from_secs(90);\n\
         let left = deadline.checked_duration_since(Instant::now());\n\
         receiver.recv_timeout(left.unwrap_or(Duration::from_millis(1)));\n\
         receiver.recv_timeout(left.unwrap_or_else(|| Duration::from_millis(1)));",
    ] {
        assert_clean(body);
    }
}

#[test]
fn a_time_that_limits_no_wait_passes() {
    for body in [
        // The argument of a sleep.
        "thread::sleep(Duration::from_secs(2));",
        // Sample data and virtual time.
        "let sample = Sample { elapsed: Duration::from_secs(2), at: 5 };",
        "let later = clock + Duration::from_secs(2);",
        "assert_eq!(format(Duration::from_secs(2)), \"2s\");",
        "assert_eq!(text, did_not_report_within(Duration::from_secs(2)));",
        // An option of the code under test.
        "let load = Load::start(2, Instant::now() + Duration::from_secs(2));",
        "let options = Options { timeout: Duration::from_secs(2) };",
        // The least time that a run must take.
        "assert!(start.elapsed() >= Duration::from_secs(2));",
        "debug_assert!(start.elapsed() >= Duration::from_secs(2));",
        "assert!(Duration::from_secs(2) < start.elapsed());",
        "let start = Instant::now();\nassert!(Instant::now() >= start + Duration::from_secs(2));",
        // A look that does not wait.
        "receiver.recv_timeout(Duration::ZERO);",
        // A constructor of a different type.
        "wait_for(Version::new(2, 0));",
        // Text is not code.
        "// receiver.recv_timeout(Duration::from_secs(2));\nlet text = \"recv_timeout(Duration::from_secs(2))\";",
    ] {
        assert_clean(body);
    }
}

#[test]
fn a_constant_that_is_an_option_of_the_product_passes() {
    let report = audit(&[(
        "tests/cli.rs",
        "const SHORT_TIMEOUT: Duration = Duration::from_secs(1);\n\
         const SPIN_DEADLINE: Duration = Duration::from_secs(2);\n\
         #[test]\nfn options() {\n    read(\"command\", SHORT_TIMEOUT);\n    \
         Load::start(2, Instant::now() + SPIN_DEADLINE);\n}\n",
    )]);
    assert!(report.is_compliant(), "{report}");
}

#[test]
fn a_qualified_path_finds_the_item_of_its_module() {
    let report = audit(&[
        (
            "tests/support/mod.rs",
            "use std::time::Duration;\n\
             pub const LINE_TIMEOUT: Duration = Duration::from_secs(2);\n\
             pub const LIMIT: Duration = Duration::from_secs(3);\n\
             pub fn read(text: &str, limit: Duration) { wait_for(limit); }\n",
        ),
        (
            "tests/cli.rs",
            "mod support;\n\
             use std::time::Duration;\n\
             const LINE_TIMEOUT: Duration = support::LINE_TIMEOUT;\n\
             const LIMIT: Duration = Duration::from_secs(60);\n\
             fn read(limit: Duration, text: &str) { wait_for(limit); }\n\
             #[test]\n\
             fn waits() {\n\
             receiver.recv_timeout(LINE_TIMEOUT);\n\
             receiver.recv_timeout(support::LIMIT);\n\
             support::read(\"a\", Duration::from_secs(4));\n\
             }\n",
        ),
    ]);

    assert_eq!(
        found(&report),
        [
            (Some("LINE_TIMEOUT"), TWO_SECONDS),
            (None, Duration::from_secs(4)),
            (Some("LIMIT"), Duration::from_secs(3)),
        ],
        "{report}"
    );
}

#[test]
fn a_path_of_self_finds_the_item_of_its_file() {
    let report = audit(&[
        (
            "tests/cli.rs",
            "struct Limits;\n\
             impl Limits {\n\
             const EVENT: Duration = Duration::from_secs(90);\n\
             fn waits() { receiver.recv_timeout(Self::EVENT); }\n\
             }\n",
        ),
        (
            "tests/other.rs",
            "const EVENT: Duration = Duration::from_secs(2);\n\
             fn rests() { std::thread::sleep(EVENT); }\n",
        ),
    ]);

    assert!(report.is_compliant(), "{report}");
}

#[test]
fn constants_of_one_name_that_subtract_each_other_give_a_verdict() {
    // Each run changes the two values again. The number of the runs has a limit.
    let user = "const LIMIT: Duration = \
                Duration::from_secs(100).saturating_sub(support::LIMIT);\n\
                fn waits() { receiver.recv_timeout(LIMIT); }\n";
    let report = audit(&[
        (
            "tests/support/mod.rs",
            "pub const LIMIT: Duration = Duration::from_secs(60);\n",
        ),
        ("tests/a.rs", user),
        ("tests/b.rs", user),
    ]);

    for file in ["src/one/tests/a.rs", "src/one/tests/b.rs"] {
        assert!(
            report.files().iter().any(|read| read == Path::new(file)),
            "{report}"
        );
    }
}

// ---------------------------------------------------------------------------
// The test code below `src`.
// ---------------------------------------------------------------------------

#[test]
fn a_short_limit_in_the_test_code_of_a_source_file_is_refused() {
    for source in [
        format!("#[cfg(test)]\nmod tests {{ {SHORT_WAIT} }}"),
        format!("#[cfg(all(test, unix))]\nmod tests {{ {SHORT_WAIT} }}"),
        format!("#[cfg(all(unix, test))]\nmod tests {{ {SHORT_WAIT} }}"),
        format!("#[cfg(all(unix, all(test, not(miri))))]\nmod tests {{ {SHORT_WAIT} }}"),
        format!("mod product {{\n#[cfg(test)]\nmod tests {{ {SHORT_WAIT} }}\n}}"),
        format!("#[cfg(test)]\n{SHORT_WAIT}"),
        format!("#[cfg(test)]\nimpl Reader {{ {SHORT_WAIT} }}"),
        format!("#[cfg(test)]\ntrait Reader {{ {SHORT_WAIT} }}"),
        format!("#[cfg(test)]\ncheck! {{ {SHORT_WAIT} }}"),
        "#[cfg(test)]\nconst LINE_TIMEOUT: Duration = Duration::from_secs(2);".to_owned(),
        "#[cfg(test)]\nstatic LINE_TIMEOUT: Duration = Duration::from_secs(2);".to_owned(),
    ] {
        let report = audit_source(&source);
        let times: Vec<Duration> = report.offenders().iter().map(Offender::time).collect();
        assert_eq!(times, [TWO_SECONDS], "{source}\n{report}");
        assert_eq!(
            report.offenders()[0].path(),
            Path::new("src/one/src/worker.rs")
        );
    }
}

#[test]
fn the_same_limit_outside_the_test_code_of_a_source_file_passes() {
    for product in [
        SHORT_WAIT.to_owned(),
        format!("mod product {{ {SHORT_WAIT} }}"),
        format!("mod product {{ {SHORT_WAIT}\n#[cfg(test)]\nmod tests {{ fn nothing() {{}} }}\n}}"),
        format!("#[cfg(unix)]\nmod product {{ {SHORT_WAIT} }}"),
        format!("#[cfg(not(test))]\nmod product {{ {SHORT_WAIT} }}"),
        format!("#[cfg(any(test, target_os = \"linux\"))]\nmod product {{ {SHORT_WAIT} }}"),
        format!("#[cfg(feature = \"test\")]\nmod product {{ {SHORT_WAIT} }}"),
        "const LINE_TIMEOUT: Duration = Duration::from_secs(2);".to_owned(),
    ] {
        let clean = format!("{product}\n#[cfg(test)]\nmod tests {{ fn nothing() {{}} }}\n");
        let report = audit_source(&clean);
        assert!(report.is_compliant(), "{clean}\n{report}");
        assert!(
            report
                .files()
                .contains(&PathBuf::from("src/one/src/worker.rs")),
            "the guard did not read the test module: {report}"
        );

        // The guard sees the time in the test module of the same file.
        let short = format!("{product}\n#[cfg(test)]\nmod tests {{ {SHORT_WAIT} }}\n");
        let report = audit_source(&short);
        let last = short.lines().count();
        let lines: Vec<usize> = report.offenders().iter().map(Offender::line).collect();
        assert_eq!(lines, [last], "{short}\n{report}");
    }
}

#[test]
fn a_test_module_in_a_file_of_its_own_is_read() {
    let report = audit(&[
        ("src/worker.rs", "mod product;\n#[cfg(test)]\nmod tests;\n"),
        ("src/worker/product.rs", SHORT_WAIT),
        (
            "src/worker/tests.rs",
            "mod support;\nfn waits() { receiver.recv_timeout(Duration::from_secs(3)); }\n",
        ),
        (
            "src/worker/tests/support.rs",
            "fn waits() { receiver.recv_timeout(Duration::from_secs(4)); }\n",
        ),
    ]);
    assert_eq!(
        found(&report),
        [
            (None, Duration::from_secs(4)),
            (None, Duration::from_secs(3)),
        ],
        "{report}"
    );
    assert_eq!(
        report.files(),
        [
            "src/one/src/worker/tests/support.rs",
            "src/one/src/worker/tests.rs",
            "src/one/src/worker.rs",
        ]
        .map(PathBuf::from)
    );
}

#[test]
fn an_integration_test_does_not_see_the_items_of_the_test_code_below_src() {
    let report = audit(&[
        (
            "src/worker.rs",
            "#[cfg(test)]\nmod tests {\n\
             const LIMIT: Duration = Duration::from_secs(2);\n\
             fn rests() { std::thread::sleep(LIMIT); }\n}\n",
        ),
        (
            "tests/cli.rs",
            "use one::LIMIT;\n#[test]\nfn waits() { receiver.recv_timeout(LIMIT); }\n",
        ),
    ]);
    assert!(report.is_compliant(), "{report}");
}

/// A test of a state machine makes its instants from one read of the clock, and
/// it gives them to the code under test. No wait has such a time.
#[test]
fn virtual_time_from_an_instant_in_a_variable_passes() {
    for body in [
        "schedule.on_change(start + Duration::from_secs(2));",
        "for at in [start, start + Duration::from_secs(2)] { schedule.on_change(at); }",
        "let clock = || start + Duration::from_secs(2);\nassert!(schedule.is_due(clock()));",
        "let due = start + Duration::from_secs(2);\nassert_eq!(schedule.next(), due);",
        "let due = start + Duration::from_secs(2);\nassert!(schedule.next() < due);",
        "let due = start.checked_add(Duration::from_secs(2)).unwrap();\nschedule.on_change(due);",
        "assert_eq!(schedule.left(start), (start + Duration::from_secs(2)) - start);",
    ] {
        let body = format!("let start = Instant::now();\n{body}");
        assert_clean(&body);
        let report = audit_source(&format!(
            "#[cfg(test)]\nmod tests {{\nfn ticks() {{\n{body}\n}}\n}}\n"
        ));
        assert!(report.is_compliant(), "{body}\n{report}");
    }
}

// ---------------------------------------------------------------------------
// The refusals.
// ---------------------------------------------------------------------------

#[test]
fn a_workspace_with_no_test_file_refuses() {
    let fixture = workspace(&[]);
    let error = wait_bounds::audit(fixture.path()).expect_err("no file gives no verdict");
    assert!(
        matches!(error, WaitBoundsError::NoTestFiles { members: 1 }),
        "{error}"
    );
}

#[test]
fn a_workspace_whose_tests_are_all_below_src_gives_a_verdict() {
    let report = audit(&[(
        "src/worker.rs",
        &format!("#[cfg(test)]\nmod tests {{ {SHORT_WAIT} }}\n"),
    )]);
    assert_eq!(found(&report), [(None, TWO_SECONDS)], "{report}");
}

#[test]
fn a_test_file_that_is_not_rust_refuses() {
    let fixture = workspace(&[("tests/cli.rs", "fn broken( {\n")]);
    let error = wait_bounds::audit(fixture.path()).expect_err("a broken file gives no verdict");
    assert!(error.to_string().contains("cli.rs"), "{error}");
}

// ---------------------------------------------------------------------------
// This workspace.
// ---------------------------------------------------------------------------

#[test]
fn the_shared_limit_is_not_below_the_minimum_of_the_guard() {
    assert!(testwait::EVENT_BOUND >= wait_bounds::MINIMUM);
}

/// The root of this repository.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve the repository root")
}

/// The files of the repository at `root` that `pattern` names, relative to it.
fn rust_files(root: &Path, pattern: &str) -> Vec<PathBuf> {
    glob::glob(root.join(pattern).to_str().expect("a UTF-8 path"))
        .expect("a correct pattern")
        .map(|path| {
            path.expect("a readable path")
                .strip_prefix(root)
                .expect("a path of the repository")
                .to_path_buf()
        })
        .collect()
}

/// Tells if a line of the file at `path` is the attribute of a test function.
fn holds_a_test(path: &Path) -> bool {
    let text = fs::read_to_string(path).expect("read a source file");
    text.lines()
        .map(str::trim_start)
        .any(|line| line.starts_with("#[test]") || line.starts_with("#[tokio::test"))
}

#[test]
fn no_wait_of_this_workspace_is_too_short() {
    let root = repo_root();
    let report = wait_bounds::audit(&root).expect("the audit reaches a verdict");

    // A clean report proves nothing when the audit did not read a test file.
    let mut test_files = rust_files(&root, "src/*/tests/*.rs");
    let modules = rust_files(&root, "src/*/tests/integration/**/*.rs");
    assert!(!modules.is_empty());
    test_files.extend(modules);
    let below_src: Vec<PathBuf> = rust_files(&root, "src/*/src/**/*.rs")
        .into_iter()
        .filter(|path| holds_a_test(&root.join(path)))
        .collect();
    assert!(!test_files.is_empty() && !below_src.is_empty());
    test_files.extend(below_src);
    test_files.retain(|path| !report.files().contains(path));
    let unread = test_files;
    assert!(unread.is_empty(), "the audit did not read {unread:?}");

    assert!(report.is_compliant(), "{report}");
}
