//! End-to-end tests of the op-cache audit trail. Each test builds a fixture
//! with a fake `op` on PATH and runs the real `op-cache` binary against it.
//! The process environment of the test is never changed.

// The fake programs are `#!/bin/sh` scripts, and the fixture links the system
// programs that they start.
#![cfg(unix)]

use gitscratch::testing::executable::write_executable;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const REFERENCE: &str = "op://Private/Item/field";

/// Each program that `op-cache` or a fake script of this file starts by name.
/// The `PATH` of the fixture holds these programs and no other system program.
const SYSTEM_PROGRAMS: [&str; 5] = ["git", "ls", "mv", "sleep", "wc"];

/// The directories that hold the programs of [`SYSTEM_PROGRAMS`].
const SYSTEM_DIRECTORIES: [&str; 2] = ["/usr/bin", "/bin"];

/// One throwaway world: a git repo, a fake `op`, and private state directories.
struct Fixture {
    root: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("create fixture dir");
        for dir in ["bin", "system", "home", "state", "claude", "repo"] {
            fs::create_dir_all(root.path().join(dir)).expect("create fixture subdir");
        }
        for program in SYSTEM_PROGRAMS {
            let target = SYSTEM_DIRECTORIES
                .iter()
                .map(|directory| Path::new(directory).join(program))
                .find(|path| path.exists())
                .unwrap_or_else(|| panic!("{program} is in {SYSTEM_DIRECTORIES:?}"));
            symlink(target, root.path().join("system").join(program)).expect("link a program");
        }
        let status = childenv::fixture_command("git")
            .args(["init", "-q"])
            .current_dir(root.path().join("repo"))
            .status()
            .expect("run git init");
        assert!(status.success(), "git init failed");
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// Writes an executable `#!/bin/sh` script named `name` into `<fixture>/bin`.
    fn install_script(&self, name: &str, body: &str) {
        let script = self.path("bin").join(name);
        write_executable(&script, format!("#!/bin/sh\n{body}\n")).expect("write script");
    }

    fn install_fake_op(&self, body: &str) {
        self.install_script("op", body);
    }

    /// The audit file: `<fixture>/state/op-cache/audit.jsonl`.
    fn audit_file(&self) -> PathBuf {
        self.path("state").join("op-cache").join("audit.jsonl")
    }

    /// Writes `session` as the Claude session file of the test process:
    /// `<fixture>/claude/sessions/<pid>.json`. The test process starts
    /// `op-cache`, so it is an ancestor that a session file can name.
    fn write_session_file(&self, session: &serde_json::Value) {
        let sessions = self.path("claude").join("sessions");
        fs::create_dir_all(&sessions).expect("create sessions dir");
        fs::write(
            sessions.join(format!("{}.json", std::process::id())),
            session.to_string(),
        )
        .expect("write session file");
    }

    /// A command for the real binary with a hermetic environment.
    fn command(&self) -> Command {
        let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_op-cache"));
        // A failed execve of one PATH entry makes execvp go on to the next entry,
        // so a real `op` further along PATH would run. A system directory can
        // hold one, for example /usr/bin/op of the Linux package. Thus PATH
        // names no system directory. The PATH of the test process is never
        // read.
        let mut path = self.path("bin").into_os_string();
        path.push(":");
        path.push(self.path("system"));
        command
            .env("PATH", path)
            .env("HOME", self.path("home"))
            .env("XDG_STATE_HOME", self.path("state"))
            .env("CLAUDE_CONFIG_DIR", self.path("claude"))
            .env("OP_CACHE_NOTIFY", "0")
            .env_remove("ZELLIJ_SESSION_NAME")
            .env_remove("ZELLIJ_PANE_ID")
            .env_remove("TERM_PROGRAM")
            .current_dir(self.path("repo"));
        command
    }

    fn read(&self, reference: &str) -> Output {
        self.command()
            .args(["read", reference])
            .output()
            .expect("run op-cache")
    }
}

/// A token no other test shares, so a leak of the value is easy to see.
fn unique_token(label: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    format!("SENTINEL-{label}-{}-{nanos}", std::process::id())
}

/// The raw text of the audit file.
fn audit_text(fixture: &Fixture) -> String {
    let path = fixture.audit_file();
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("no audit file at {}: {error}", path.display()))
}

/// Each line of the audit file, parsed as JSON.
fn records(text: &str) -> Vec<serde_json::Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("bad JSON {line:?}: {e}")))
        .collect()
}

/// True when `text` looks like `2026-11-06T15:38:24.333Z`.
fn is_millisecond_utc_time(text: &str) -> bool {
    const SHAPE: &str = "dddd-dd-ddTdd:dd:dd.dddZ";
    text.chars().count() == SHAPE.len()
        && text
            .chars()
            .zip(SHAPE.chars())
            .all(|(got, want)| match want {
                'd' => got.is_ascii_digit(),
                other => got == other,
            })
}

#[test]
fn read_prints_the_value_byte_for_byte() {
    let fixture = Fixture::new();
    let sentinel = unique_token("stdout");
    fixture.install_fake_op(&format!("echo '{sentinel}'"));

    let output = fixture.read(REFERENCE);

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, sentinel.as_bytes());
}

#[test]
fn read_writes_one_op_start_and_one_ok_op_end_and_never_the_value() {
    let fixture = Fixture::new();
    let sentinel = unique_token("record");
    fixture.install_fake_op(&format!("echo '{sentinel}'"));

    let output = fixture.read(REFERENCE);
    assert!(output.status.success());

    let text = audit_text(&fixture);
    assert!(
        !text.contains(&sentinel),
        "the secret value reached the trail"
    );
    let records = records(&text);
    assert_eq!(records.len(), 2, "audit file: {text}");

    let (start, end) = (&records[0], &records[1]);
    assert_eq!(start["event"], "op_start");
    assert_eq!(start["attempt"], 1);
    assert_eq!(start["operation"], "read");
    assert_eq!(start["reference"], REFERENCE);
    assert!(
        start["cache_path"]
            .as_str()
            .is_some_and(|path| path.ends_with(".op-cache.json")),
        "cache_path: {}",
        start["cache_path"]
    );
    assert_eq!(end["event"], "op_end");
    assert_eq!(end["outcome"], "ok");
    assert_eq!(end["exit_code"], 0);
    assert!(
        end.get("op_stderr").is_none(),
        "an ok record has no op_stderr"
    );
    assert!(start["request_id"]
        .as_str()
        .is_some_and(|id| !id.is_empty()));
    assert_eq!(start["request_id"], end["request_id"]);
    for record in [start, end] {
        let time = record["time"].as_str().unwrap_or_default();
        assert!(is_millisecond_utc_time(time), "bad time {time:?}");
    }
}

#[test]
fn failed_op_writes_three_failed_pairs_with_its_stderr() {
    let fixture = Fixture::new();
    let message = "[ERROR] authorization prompt dismissed";
    fixture.install_fake_op(&format!("echo '{message}' >&2\nexit 1"));

    let output = fixture.read(REFERENCE);

    assert!(!output.status.success(), "op-cache should fail");
    assert!(output.stdout.is_empty(), "nothing may reach stdout");
    let records = records(&audit_text(&fixture));
    assert_eq!(records.len(), 6, "three pairs expected: {records:?}");
    let mut request_ids = Vec::new();
    for (index, pair) in records.chunks(2).enumerate() {
        let (start, end) = (&pair[0], &pair[1]);
        let attempt = u64::try_from(index + 1).expect("small index");
        assert_eq!(start["event"], "op_start");
        assert_eq!(start["attempt"], attempt);
        assert_eq!(end["event"], "op_end");
        assert_eq!(end["attempt"], attempt);
        assert_eq!(start["request_id"], end["request_id"]);
        assert_eq!(end["outcome"], "failed");
        assert_eq!(end["exit_code"], 1);
        assert_eq!(end["op_stderr"], message);
        request_ids.push(start["request_id"].as_str().expect("id").to_owned());
    }
    request_ids.sort();
    request_ids.dedup();
    assert_eq!(request_ids.len(), 3, "each attempt has its own request_id");
}

#[test]
fn op_that_gives_no_value_writes_three_empty_pairs() {
    let fixture = Fixture::new();
    fixture.install_fake_op("echo 'op warning text' >&2\nprintf '  \\n'\nexit 0");

    let output = fixture.read(REFERENCE);

    assert!(!output.status.success(), "op-cache should fail");
    assert!(output.stdout.is_empty(), "nothing may reach stdout");
    let records = records(&audit_text(&fixture));
    assert_eq!(records.len(), 6, "three pairs expected: {records:?}");
    for (index, pair) in records.chunks(2).enumerate() {
        let (start, end) = (&pair[0], &pair[1]);
        let attempt = u64::try_from(index + 1).expect("small index");
        assert_eq!(start["event"], "op_start");
        assert_eq!(start["attempt"], attempt);
        assert_eq!(end["event"], "op_end");
        assert_eq!(end["attempt"], attempt);
        assert_eq!(start["request_id"], end["request_id"]);
        assert_eq!(end["outcome"], "empty");
        assert_eq!(end["exit_code"], 0);
        assert_eq!(end["op_stderr"], "op warning text");
    }
}

#[test]
fn read_binary_that_writes_no_file_writes_three_empty_pairs() {
    let fixture = Fixture::new();
    fixture.install_fake_op("exit 0");

    let output = fixture
        .command()
        .args(["read-binary", "op://Private/Item/file.png", "out/file.png"])
        .output()
        .expect("run op-cache");

    assert!(!output.status.success(), "op-cache should fail");
    let records = records(&audit_text(&fixture));
    assert_eq!(records.len(), 6, "three pairs expected: {records:?}");
    for pair in records.chunks(2) {
        assert_eq!(pair[0]["event"], "op_start");
        assert_eq!(pair[0]["operation"], "read-binary");
        assert_eq!(pair[1]["event"], "op_end");
        assert_eq!(pair[1]["outcome"], "empty");
        assert_eq!(pair[1]["exit_code"], 0);
    }
}

#[test]
fn op_stderr_is_truncated_to_512_bytes_on_a_char_boundary() {
    let fixture = Fixture::new();
    let full = "日".repeat(300);
    fixture.install_fake_op(&format!("printf '%s' '{full}' >&2\nexit 1"));

    let output = fixture.read(REFERENCE);

    assert!(!output.status.success(), "op-cache should fail");
    let records = records(&audit_text(&fixture));
    let ends: Vec<_> = records
        .iter()
        .filter(|record| record["event"] == "op_end")
        .collect();
    assert_eq!(ends.len(), 3);
    for end in ends {
        let stderr = end["op_stderr"].as_str().expect("op_stderr is text");
        assert!(!stderr.is_empty(), "op_stderr is empty");
        assert!(stderr.len() <= 512, "op_stderr has {} bytes", stderr.len());
        assert!(full.starts_with(stderr), "op_stderr is not a prefix");
        assert_eq!(stderr.len(), 510);
        assert_eq!(stderr.chars().count(), 170);
    }
}

#[test]
fn unstartable_op_writes_spawn_error_pairs() {
    let fixture = Fixture::new();
    let interpreter = unique_token("interpreter");
    let script = fixture.path("bin").join("op");
    write_executable(&script, format!("#!/nonexistent/{interpreter}\n")).expect("write script");

    let output = fixture.read(REFERENCE);

    assert!(!output.status.success(), "op-cache should fail");
    let records = records(&audit_text(&fixture));
    assert_eq!(records.len(), 6, "three pairs expected: {records:?}");
    for pair in records.chunks(2) {
        let (start, end) = (&pair[0], &pair[1]);
        assert_eq!(start["event"], "op_start");
        assert_eq!(end["event"], "op_end");
        assert_eq!(start["request_id"], end["request_id"]);
        assert_eq!(end["outcome"], "spawn_error");
        assert!(
            end["error"].as_str().is_some_and(|text| !text.is_empty()),
            "error: {}",
            end["error"]
        );
        assert!(
            end["exit_code"].is_null(),
            "exit_code: {}",
            end["exit_code"]
        );
        assert!(
            end.get("op_stderr").is_none(),
            "no op_stderr on a spawn error"
        );
    }
}

#[test]
fn read_binary_writes_a_pair_with_operation_read_binary() {
    let fixture = Fixture::new();
    let bytes = unique_token("binary");
    // Called as: op read --out-file <path> <reference>
    fixture.install_fake_op(&format!("printf '%s' '{bytes}' > \"$3\""));

    let output = fixture
        .command()
        .args(["read-binary", "op://Private/Item/file.png", "out/file.png"])
        .output()
        .expect("run op-cache");

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let written = fs::read(fixture.path("repo").join("out").join("file.png")).expect("out file");
    assert_eq!(written, bytes.as_bytes());
    let text = audit_text(&fixture);
    assert!(!text.contains(&bytes), "the file bytes reached the trail");
    let records = records(&text);
    assert_eq!(records.len(), 2, "audit file: {text}");
    assert_eq!(records[0]["event"], "op_start");
    assert_eq!(records[0]["operation"], "read-binary");
    assert_eq!(records[0]["reference"], "op://Private/Item/file.png");
    assert_eq!(records[1]["event"], "op_end");
    assert_eq!(records[1]["outcome"], "ok");
}

#[test]
fn list_fields_writes_a_pair_with_operation_item_get_and_never_a_value() {
    let fixture = Fixture::new();
    let value = unique_token("field");
    // Called as: op item get --vault <vault> --format json -- <item>
    fixture.install_fake_op(&format!(
        r#"[ "$*" = "item get --vault Private --format json -- Item" ] || exit 9
printf '%s' '{{"title":"Item","fields":[{{"label":"credential","value":"{value}"}}]}}'"#
    ));

    let output = fixture
        .command()
        .args(["list-fields", "op://Private/Item"])
        .output()
        .expect("run op-cache");

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "  credential\n");
    let text = audit_text(&fixture);
    assert!(!text.contains(&value), "a field value reached the trail");
    let records = records(&text);
    assert_eq!(records.len(), 2, "audit file: {text}");
    assert_eq!(records[0]["event"], "op_start");
    assert_eq!(records[0]["operation"], "item-get");
    assert_eq!(records[0]["reference"], "op://Private/Item");
    assert_eq!(records[1]["event"], "op_end");
    assert_eq!(records[1]["request_id"], records[0]["request_id"]);
    assert_eq!(records[1]["outcome"], "ok");
}

#[test]
fn list_fields_gives_an_item_title_that_starts_with_a_dash_after_the_end_of_the_flags() {
    for title in ["-old key", "--help"] {
        let fixture = Fixture::new();
        // op reads an argument that starts with '-' as a flag until `--`.
        fixture.install_fake_op(&format!(
            r#"[ "$#" = 8 ] && [ "$1 $2 $3 $4 $5 $6 $7" = "item get --vault Private --format json --" ] && [ "$8" = '{title}' ] || exit 9
printf '%s' '{{"title":"x","fields":[{{"label":"credential","value":"v"}}]}}'"#
        ));

        let output = fixture
            .command()
            .args(["list-fields", &format!("op://Private/{title}")])
            .output()
            .expect("run op-cache");

        assert!(
            output.status.success(),
            "op got the title {title:?} as a flag: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "  credential\n");
    }
}

#[test]
fn list_fields_fetches_again_when_the_cached_field_list_cannot_be_read() {
    let fixture = Fixture::new();
    let value = unique_token("refetched-field");
    fixture.install_fake_op(&format!(
        r#"printf '%s' '{{"title":"Item","fields":[{{"label":"credential","value":"{value}"}}]}}'"#
    ));
    // An entry of another shape, as a hand edit or an earlier build can leave.
    let key = "op://Private/Item/__item_fields__/credential";
    let cache_path = fixture.path("repo").join(".op-cache.json");
    let mut cache = serde_json::Map::new();
    cache.insert(
        key.to_owned(),
        serde_json::json!({
            "value": r#"{"credential":"old shape"}"#,
            "fetchedAt": "2026-01-01T00:00:00Z",
        }),
    );
    fs::write(&cache_path, serde_json::Value::Object(cache).to_string()).expect("write cache");

    let output = fixture
        .command()
        .args(["list-fields", "op://Private/Item"])
        .output()
        .expect("run op-cache");

    assert!(
        output.status.success(),
        "a cached field list that cannot be read stopped list-fields: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "  credential\n");
    let text = audit_text(&fixture);
    assert_eq!(
        records(&text).len(),
        2,
        "the field list must come from op again: {text}"
    );
    let cache: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cache_path).expect("read cache"))
            .expect("the cache is JSON");
    let entry = cache[key]["value"]
        .as_str()
        .expect("the entry holds a string");
    let pairs: Vec<(String, String)> =
        serde_json::from_str(entry).expect("the new entry is a list of pairs");
    assert_eq!(pairs, vec![("credential".to_owned(), value)]);
}

/// serde_json quotes a string of the wrong type in the text of its error, so
/// a warning that prints that text prints a cached secret.
#[test]
fn list_fields_never_prints_a_value_of_a_cached_field_list_that_cannot_be_read() {
    let token = unique_token("cached-field-secret");
    let shapes = [
        ("a JSON string", serde_json::json!(token)),
        ("a list of strings", serde_json::json!([token])),
    ];
    for (shape, entry) in shapes {
        let fixture = Fixture::new();
        fixture.install_fake_op(
            r#"printf '%s' '{"title":"Item","fields":[{"label":"credential","value":"fresh"}]}'"#,
        );
        let mut cache = serde_json::Map::new();
        cache.insert(
            "op://Private/Item/__item_fields__/credential".to_owned(),
            serde_json::json!({
                "value": entry.to_string(),
                "fetchedAt": "2026-01-01T00:00:00Z",
            }),
        );
        fs::write(
            fixture.path("repo").join(".op-cache.json"),
            serde_json::Value::Object(cache).to_string(),
        )
        .expect("write cache");

        let output = fixture
            .command()
            .args(["list-fields", "op://Private/Item"])
            .output()
            .expect("run op-cache");

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "a cached field list that holds {shape} stopped list-fields: {stderr}"
        );
        assert!(
            stderr.contains("cached field list"),
            "no warning for a cached field list that holds {shape}: {stderr}"
        );
        assert!(
            !stderr.contains(&token),
            "the warning for a cached field list that holds {shape} printed its value: {stderr}"
        );
    }
}

/// The same leak through the parse of the whole cache file.
#[test]
fn read_never_prints_a_value_of_a_cache_file_that_cannot_be_read() {
    let fixture = Fixture::new();
    let token = unique_token("cache-file-secret");
    fixture.install_fake_op("printf '%s' fresh");
    let mut cache = serde_json::Map::new();
    cache.insert(REFERENCE.to_owned(), serde_json::json!(token));
    fs::write(
        fixture.path("repo").join(".op-cache.json"),
        serde_json::Value::Object(cache).to_string(),
    )
    .expect("write cache");

    let output = fixture.read(REFERENCE);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "a cache file that cannot be read stopped read: {stderr}"
    );
    assert!(
        stderr.contains("op-cache file is corrupted"),
        "no warning for a cache file that cannot be read: {stderr}"
    );
    assert!(
        !stderr.contains(&token),
        "the warning for a cache file that cannot be read printed a value: {stderr}"
    );
}

#[test]
fn list_fields_caches_the_field_list_so_a_second_call_runs_no_op() {
    let fixture = Fixture::new();
    let value = unique_token("cached-field");
    fixture.install_fake_op(&format!(
        r#"printf '%s' '{{"title":"Item","fields":[{{"label":"credential","value":"{value}"}}]}}'"#
    ));
    let first = fixture
        .command()
        .args(["list-fields", "op://Private/Item"])
        .output()
        .expect("run op-cache");
    assert!(
        first.status.success(),
        "the first call failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    fixture.install_fake_op(OP_MUST_NOT_RUN);
    let second = fixture
        .command()
        .args(["list-fields", "op://Private/Item"])
        .output()
        .expect("run op-cache");

    assert!(
        second.status.success(),
        "the second call asked op again: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(second.stdout, first.stdout);
    let text = audit_text(&fixture);
    assert_eq!(
        records(&text).len(),
        2,
        "only the first call may run op: {text}"
    );
}

#[test]
fn list_fields_output_that_is_not_json_fails_at_once_with_no_second_attempt() {
    let fixture = Fixture::new();
    fixture.install_fake_op("echo 'this is not json'");

    let output = fixture
        .command()
        .args(["list-fields", "op://Private/Item"])
        .output()
        .expect("run op-cache");

    assert!(!output.status.success(), "output that is not JSON passed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid JSON from `op item get`"),
        "the error must name the JSON: {stderr}"
    );
    let text = audit_text(&fixture);
    assert_eq!(
        records(&text).len(),
        2,
        "one attempt is one op_start and one op_end: {text}"
    );
}

const OP_MUST_NOT_RUN: &str = "echo 'op must not run' >&2\nexit 1";

#[test]
fn cache_hit_writes_no_record() {
    let fixture = Fixture::new();
    fixture.install_fake_op(OP_MUST_NOT_RUN);
    fs::write(
        fixture.path("repo").join(".op-cache.json"),
        format!(
            r#"{{"{REFERENCE}":{{"value":"cached-value","fetchedAt":"2026-01-01T00:00:00Z"}}}}"#
        ),
    )
    .expect("write cache");

    let output = fixture.read(REFERENCE);

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"cached-value");
    assert!(!fixture.audit_file().exists(), "a cache hit wrote a record");
}

#[test]
fn env_var_override_writes_no_record() {
    let fixture = Fixture::new();
    fixture.install_fake_op(OP_MUST_NOT_RUN);
    let variable = unique_token("ENVVAR").replace('-', "_");

    let output = fixture
        .command()
        .args(["read", REFERENCE, "--env-var", &variable])
        .env(&variable, "from-env")
        .output()
        .expect("run op-cache");

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"from-env");
    assert!(!fixture.audit_file().exists(), "an override wrote a record");
}

#[test]
fn blocked_audit_directory_gives_one_warning_and_the_read_succeeds() {
    let fixture = Fixture::new();
    let sentinel = unique_token("blocked");
    fixture.install_fake_op(&format!("echo '{sentinel}'"));
    fs::write(fixture.path("state").join("op-cache"), "not a directory").expect("block dir");

    let output = fixture.read(REFERENCE);

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, sentinel.as_bytes());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "stderr: {stderr}");
    assert!(stderr.contains("warning:"), "stderr: {stderr}");
}

const SESSION_NAME: &str = "name with \" and \\ in it";

#[test]
fn op_start_names_the_ancestors_the_claude_session_and_the_terminal() {
    let fixture = Fixture::new();
    fixture.install_fake_op("echo value");
    let session_id = unique_token("session").replace("SENTINEL", "sess");
    let zellij_session = unique_token("zellij").replace("SENTINEL", "zs");
    let test_pid = std::process::id();
    fixture.write_session_file(&serde_json::json!({
        "pid": test_pid,
        "sessionId": session_id,
        "name": SESSION_NAME,
        "startedAt": now_ms(),
    }));

    let output = fixture
        .command()
        .args(["read", REFERENCE])
        .env("ZELLIJ_SESSION_NAME", &zellij_session)
        .env("ZELLIJ_PANE_ID", "7")
        .env("TERM_PROGRAM", "WezTerm")
        .output()
        .expect("run op-cache");

    assert!(
        output.status.success(),
        "op-cache failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let records = records(&audit_text(&fixture));
    let start = &records[0];
    assert_eq!(start["event"], "op_start");
    let ancestors = start["ancestors"].as_array().expect("ancestors array");
    assert!(!ancestors.is_empty(), "no ancestors");
    assert!(ancestors.len() <= 32, "{} ancestors", ancestors.len());
    assert_eq!(ancestors[0]["pid"], test_pid);
    assert!(ancestors[0]["name"]
        .as_str()
        .is_some_and(|name| !name.is_empty()));
    assert_eq!(
        start["claude"],
        serde_json::json!({
            "pid": test_pid,
            "session_id": session_id,
            "name": SESSION_NAME,
        })
    );
    assert_eq!(start["zellij_session"], zellij_session.as_str());
    assert_eq!(start["zellij_pane"], "7");
    assert_eq!(start["term_program"], "WezTerm");
}

/// The current time in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after the epoch");
    u64::try_from(elapsed.as_millis()).expect("milliseconds fit in u64")
}

#[test]
fn op_start_ignores_a_session_file_older_than_its_process() {
    let fixture = Fixture::new();
    fixture.install_fake_op("echo value");
    fixture.write_session_file(&serde_json::json!({
        "pid": std::process::id(),
        "sessionId": "stale-session",
        "name": SESSION_NAME,
        "startedAt": 1000,
    }));

    let output = fixture.read(REFERENCE);

    assert!(output.status.success());
    let records = records(&audit_text(&fixture));
    assert!(
        records[0]["claude"].is_null(),
        "claude: {}",
        records[0]["claude"]
    );
}

#[test]
fn op_start_has_no_claude_without_a_session_file() {
    let fixture = Fixture::new();
    fixture.install_fake_op("echo value");

    let output = fixture.read(REFERENCE);

    assert!(output.status.success());
    let records = records(&audit_text(&fixture));
    assert!(
        records[0]["claude"].is_null(),
        "claude: {}",
        records[0]["claude"]
    );
}

/// The tests of the macOS notification. Each one puts a fake `osascript` in
/// `<fixture>/bin`. The PATH of the fixture holds no system directory, thus the
/// real `/usr/bin/osascript` cannot show a notification on the screen of the
/// person who runs the tests.
#[cfg(target_os = "macos")]
mod notification {
    use super::*;

    /// Where the fake `osascript` leaves one file for each call.
    fn record_dir(fixture: &Fixture) -> PathBuf {
        fixture.path("osascript")
    }

    /// Installs the fake `osascript`: it writes its arguments, each ended by
    /// a NUL byte, to a file in the record directory (atomically, through a
    /// rename), and then runs `after`.
    fn install_fake_osascript(fixture: &Fixture, after: &str) {
        let dir = record_dir(fixture);
        fs::create_dir_all(&dir).expect("create record dir");
        let tmp = fixture.path("osascript-tmp");
        fixture.install_script(
            "osascript",
            &format!(
                "printf '%s\\0' \"$@\" > '{tmp}'-$$\nmv '{tmp}'-$$ '{dir}'/$$\n{after}",
                tmp = tmp.display(),
                dir = dir.display(),
            ),
        );
    }

    /// Shell text that waits, for 20 seconds at most, until the record
    /// directory holds at least `count_expr` files.
    fn wait_for_records(fixture: &Fixture, count_expr: &str) -> String {
        let dir = record_dir(fixture);
        format!(
            "i=0\nwhile [ \"$(ls '{dir}' | wc -l)\" -lt {count_expr} ] && [ \"$i\" -lt 200 ]; do sleep 0.1; i=$((i+1)); done",
            dir = dir.display(),
        )
    }

    /// A command with notifications turned on. It refuses to build when the
    /// fake `osascript` is missing.
    fn notifying_command(fixture: &Fixture) -> Command {
        let fake = fixture.path("bin").join("osascript");
        assert!(fake.exists(), "no fake osascript at {}", fake.display());
        let mut command = fixture.command();
        command.env_remove("OP_CACHE_NOTIFY");
        command
    }

    /// Each call of the fake `osascript`: (file name, arguments), by file name.
    fn osascript_calls(fixture: &Fixture) -> Vec<(String, Vec<String>)> {
        let mut calls: Vec<(String, Vec<String>)> = fs::read_dir(record_dir(fixture))
            .expect("read record dir")
            .map(|entry| {
                let entry = entry.expect("record entry");
                let bytes = fs::read(entry.path()).expect("read record");
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let args = text
                    .strip_suffix('\0')
                    .map(|rest| rest.split('\0').map(str::to_owned).collect())
                    .unwrap_or_default();
                (entry.file_name().to_string_lossy().into_owned(), args)
            })
            .collect();
        calls.sort();
        calls
    }

    const SCRIPT_ARGS: [&str; 6] = [
        "-e",
        "on run argv",
        "-e",
        "display notification (item 3 of argv) with title (item 1 of argv) subtitle (item 2 of argv)",
        "-e",
        "end run",
    ];

    /// The three texts after the script arguments.
    fn expected_args(title: &str, subtitle: &str) -> Vec<String> {
        SCRIPT_ARGS
            .iter()
            .copied()
            .chain([title, subtitle, REFERENCE])
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn notification_names_the_claude_session_and_the_zellij_session() {
        let fixture = Fixture::new();
        let sentinel = unique_token("notify");
        install_fake_osascript(&fixture, "exit 0");
        fixture.install_fake_op(&format!(
            "{}\necho '{sentinel}'",
            wait_for_records(&fixture, "1")
        ));
        let zellij_session = unique_token("zellij").replace("SENTINEL", "zs");
        fixture.write_session_file(&serde_json::json!({
            "pid": std::process::id(),
            "sessionId": "s",
            "name": SESSION_NAME,
        }));

        let output = notifying_command(&fixture)
            .args(["read", REFERENCE])
            .env("ZELLIJ_SESSION_NAME", &zellij_session)
            .output()
            .expect("run op-cache");

        let calls = osascript_calls(&fixture);
        assert_eq!(calls.len(), 1, "calls: {calls:?}");
        assert_eq!(
            calls[0].1,
            expected_args(
                "op-cache → 1Password",
                &format!("{SESSION_NAME} · {zellij_session}")
            )
        );
        assert_eq!(output.stdout, sentinel.as_bytes());
    }

    #[test]
    fn notification_falls_back_to_the_repo_directory_name() {
        let fixture = Fixture::new();
        let sentinel = unique_token("notify");
        install_fake_osascript(&fixture, "exit 0");
        fixture.install_fake_op(&format!(
            "{}\necho '{sentinel}'",
            wait_for_records(&fixture, "1")
        ));

        let output = notifying_command(&fixture)
            .args(["read", REFERENCE])
            .output()
            .expect("run op-cache");

        let calls = osascript_calls(&fixture);
        assert_eq!(calls.len(), 1, "calls: {calls:?}");
        assert_eq!(calls[0].1, expected_args("op-cache → 1Password", "repo"));
        assert_eq!(output.stdout, sentinel.as_bytes());
    }

    #[test]
    fn op_cache_notify_0_shows_no_notification() {
        let fixture = Fixture::new();
        let sentinel = unique_token("quiet");
        install_fake_osascript(&fixture, "exit 0");
        // Waits 2 seconds at most for a record that must never come.
        let dir = record_dir(&fixture);
        fixture.install_fake_op(&format!(
            "i=0\nwhile [ \"$(ls '{dir}' | wc -l)\" -lt 1 ] && [ \"$i\" -lt 20 ]; do sleep 0.1; i=$((i+1)); done\necho '{sentinel}'",
            dir = dir.display()
        ));
        assert!(fixture.path("bin").join("osascript").exists());

        let output = fixture
            .command()
            .args(["read", REFERENCE])
            .env("OP_CACHE_NOTIFY", "0")
            .output()
            .expect("run op-cache");

        assert_eq!(output.stdout, sentinel.as_bytes());
        assert_eq!(osascript_calls(&fixture), vec![]);
    }

    #[test]
    fn retries_number_the_attempt_in_the_title() {
        let fixture = Fixture::new();
        install_fake_osascript(&fixture, "exit 0");
        let runs = fixture.path("op-runs");
        fixture.install_fake_op(&format!(
            "echo run >> '{runs}'\n{wait}\necho 'op failed' >&2\nexit 1",
            runs = runs.display(),
            wait = wait_for_records(&fixture, &format!("\"$(wc -l < '{}')\"", runs.display())),
        ));

        let output = notifying_command(&fixture)
            .args(["read", REFERENCE])
            .output()
            .expect("run op-cache");

        assert!(!output.status.success());
        let mut titles: Vec<String> = osascript_calls(&fixture)
            .into_iter()
            .map(|(_, args)| args[6].clone())
            .collect();
        titles.sort();
        assert_eq!(
            titles,
            [
                "op-cache → 1Password",
                "op-cache → 1Password (attempt 2 of 3)",
                "op-cache → 1Password (attempt 3 of 3)",
            ]
        );
    }

    #[test]
    fn a_notification_that_outlives_op_is_killed() {
        let fixture = Fixture::new();
        let sentinel = unique_token("kill");
        install_fake_osascript(&fixture, "exec sleep 120");
        fixture.install_fake_op(&format!(
            "{}\necho '{sentinel}'",
            wait_for_records(&fixture, "1")
        ));

        let started = std::time::Instant::now();
        let output = notifying_command(&fixture)
            .args(["read", REFERENCE])
            .output()
            .expect("run op-cache");
        let elapsed = started.elapsed();

        let calls = osascript_calls(&fixture);
        let pid = calls.first().map(|(pid, _)| pid.clone());
        let alive = pid.as_deref().is_some_and(|pid| {
            childenv::fixture_command("ps")
                .args(["-p", pid])
                .output()
                .expect("run ps")
                .status
                .success()
        });
        if alive {
            // Never leave a `sleep` behind, whatever the assertions say.
            if let Some(pid) = pid.as_deref() {
                let _ = childenv::fixture_command("kill").args(["-9", pid]).status();
            }
        }
        assert!(output.status.success());
        assert_eq!(output.stdout, sentinel.as_bytes());
        assert!(
            elapsed < std::time::Duration::from_secs(60),
            "took {elapsed:?}"
        );
        assert_eq!(calls.len(), 1, "calls: {calls:?}");
        assert!(!alive, "osascript {pid:?} outlived op-cache");
    }

    #[test]
    fn failing_notification_gives_one_warning_and_the_read_continues() {
        let fixture = Fixture::new();
        install_fake_osascript(&fixture, "exit 1");
        // The sleep lets the fake osascript exit before op returns.
        fixture.install_fake_op(&format!(
            "{}\nsleep 1\necho 'op failed' >&2\nexit 1",
            wait_for_records(&fixture, "1")
        ));

        let output = notifying_command(&fixture)
            .args(["read", REFERENCE])
            .output()
            .expect("run op-cache");

        let stderr = String::from_utf8_lossy(&output.stderr);
        let warnings: Vec<&str> = stderr.lines().filter(|l| l.contains("warning:")).collect();
        assert_eq!(warnings.len(), 1, "stderr: {stderr}");
        assert!(warnings[0].contains("notification"), "{}", warnings[0]);
        let ends = records(&audit_text(&fixture))
            .into_iter()
            .filter(|record| record["event"] == "op_end")
            .count();
        assert_eq!(ends, 3);
    }
}
