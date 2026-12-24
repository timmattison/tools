//! The reader of the Claude Code transcripts.
//!
//! [`Transcripts::find`] walks the projects directory, and
//! [`Transcripts::read`] reads each file that it found, on one thread for each
//! processor. A file or a line that the reader cannot read never stops a run.
//! The reader counts it, and it continues.
//!
//! An [`Entry`] holds the time, names, and numbers. It never holds the text of
//! a prompt, of an answer, or of a tool call, thus no view can show that text.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};

/// One entry of a transcript, of the type `user` or `assistant`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The time of the entry.
    pub time: DateTime<Utc>,
    /// The project of the entry, by the rule of [`project_name`]. `None` when
    /// the entry holds no `cwd`.
    pub project: Option<Arc<str>>,
    /// Who made the entry.
    pub role: Role,
}

/// Who made an entry, with the facts that only that role has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// The user, or a tool that gives its result to the model.
    User,
    /// The model.
    Assistant(Answer),
}

/// The facts of an entry of the type `assistant`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// `message.id`. Claude Code writes one line for each part of an answer,
    /// and each of these lines holds the same ID and the same usage.
    pub message_id: Option<Box<str>>,
    /// `message.model`.
    pub model: Option<Arc<str>>,
    /// `message.usage.input_tokens`, or 0.
    pub input_tokens: u64,
    /// `message.usage.output_tokens`, or 0.
    pub output_tokens: u64,
    /// The `name` of each `tool_use` item, in file order.
    pub tools: Vec<Arc<str>>,
}

/// What [`Transcripts::read`] learned.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// The entries, in the order of the paths of their files and then in file
    /// order.
    pub entries: Vec<Entry>,
    /// The count of the files that the reader read to their end.
    pub files: usize,
    /// The count of the files and the directories that the reader could not
    /// read.
    pub unreadable: usize,
    /// The count of the lines that are not a JSON object, or that hold a
    /// `timestamp` that is not a time.
    pub skipped_lines: usize,
}

/// The transcripts of a projects directory.
#[derive(Debug)]
pub struct Transcripts {
    files: Vec<TranscriptFile>,
    unreadable: usize,
}

/// A transcript, and its size when the reader found it.
#[derive(Debug)]
struct TranscriptFile {
    path: PathBuf,
    bytes: u64,
}

/// The reader could not list the projects directory.
#[derive(Debug, thiserror::Error)]
#[error("cannot list the projects directory {}: {source}", path.display())]
pub struct FindError {
    path: PathBuf,
    source: std::io::Error,
}

impl Transcripts {
    /// Finds each `.jsonl` file below `projects_dir`, at each depth. The
    /// transcripts of the subagents are below the directory of their session.
    ///
    /// The walk goes through a symbolic link. A directory below `projects_dir`
    /// that it cannot list adds 1 to [`Reading::unreadable`].
    ///
    /// # Errors
    ///
    /// Returns a [`FindError`] when `projects_dir` itself cannot be listed, for
    /// example because it does not exist.
    pub fn find(_projects_dir: &Path) -> Result<Self, FindError> {
        Ok(Self {
            files: Vec::new(),
            unreadable: 0,
        })
    }

    /// The count of the files.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// The sum of the sizes of the files, in bytes.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// Reads the files in parallel, with at most one thread for each processor.
    ///
    /// After each file, `on_file` gets the size of that file in bytes. The
    /// calls come from different threads.
    #[must_use]
    pub fn read(&self, _on_file: impl Fn(u64) + Sync) -> Reading {
        Reading {
            unreadable: self.unreadable,
            ..Reading::default()
        }
    }
}

/// The project that a working directory belongs to.
///
/// `nwt` puts the worktrees of the repository `X` into `X-worktrees/`. Thus a
/// path in `X-worktrees/` belongs to `X`, at each depth, and the innermost such
/// directory counts. Each other path belongs to its last component.
#[must_use]
pub fn project_name(cwd: &str) -> &str {
    cwd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use std::sync::Mutex;

    /// A projects directory of one test.
    struct Store {
        dir: tempfile::TempDir,
    }

    impl Store {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().expect("a temporary directory"),
            }
        }

        /// Writes `lines` to the transcript `name`.
        fn with(self, name: &str, lines: &[&str]) -> Self {
            let path = self.dir.path().join(name);
            fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
            fs::write(path, lines.join("\n")).expect("the transcript");
            self
        }

        fn find(&self) -> Transcripts {
            Transcripts::find(self.dir.path()).expect("the projects directory exists")
        }

        fn read(&self) -> Reading {
            self.find().read(|_| {})
        }
    }

    const USER: &str = r#"{"type":"user","timestamp":"2026-12-24T03:28:45.543Z","cwd":"/code/tools","message":{"role":"user","content":"a prompt"}}"#;
    const ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-12-24T03:28:46Z","cwd":"/code/tools","message":{"id":"msg_1","model":"claude-opus-5-5","usage":{"input_tokens":3,"output_tokens":40,"cache_read_input_tokens":500},"content":[{"type":"text","text":"an answer"},{"type":"tool_use","name":"Read","input":{}},{"type":"tool_use","name":"Bash","input":{}}]}}"#;

    fn time(text: &str) -> DateTime<Utc> {
        text.parse().expect("a time")
    }

    #[test]
    fn the_reader_keeps_the_facts_of_a_user_and_an_assistant_entry() {
        let reading = Store::new().with("p/a.jsonl", &[USER, ASSISTANT]).read();

        assert_eq!(
            reading.entries,
            [
                Entry {
                    time: time("2026-12-24T03:28:45.543Z"),
                    project: Some("tools".into()),
                    role: Role::User,
                },
                Entry {
                    time: time("2026-12-24T03:28:46Z"),
                    project: Some("tools".into()),
                    role: Role::Assistant(Answer {
                        message_id: Some("msg_1".into()),
                        model: Some("claude-opus-5-5".into()),
                        input_tokens: 3,
                        output_tokens: 40,
                        tools: vec!["Read".into(), "Bash".into()],
                    }),
                },
            ]
        );
        assert_eq!((reading.files, reading.skipped_lines), (1, 0));
    }

    #[test]
    fn an_entry_of_another_type_or_with_no_timestamp_is_not_used_and_not_counted() {
        let reading = Store::new()
            .with(
                "p/a.jsonl",
                &[
                    r#"{"type":"attachment","timestamp":"2026-12-24T03:28:45Z","cwd":"/code/tools"}"#,
                    r#"{"type":"system","timestamp":"2026-12-24T03:28:45Z","cwd":"/code/tools"}"#,
                    r#"{"type":"last-prompt","lastPrompt":"text"}"#,
                    r#"{"type":"user","cwd":"/code/tools"}"#,
                    r#"{"timestamp":"2026-12-24T03:28:45Z"}"#,
                    "",
                    USER,
                ],
            )
            .read();

        assert_eq!((reading.entries.len(), reading.skipped_lines), (1, 0));
    }

    #[test]
    fn a_line_that_the_reader_cannot_use_is_counted_and_does_not_stop_the_run() {
        let reading = Store::new()
            .with(
                "p/a.jsonl",
                &[
                    "this is not JSON",
                    r#"["an", "array"]"#,
                    r#"{"type":"user","timestamp":"yesterday","cwd":"/code/tools"}"#,
                    r#"{"type":"assistant","timestamp":17,"cwd":"/code/tools"}"#,
                    USER,
                    r#"{"type":"user","timest"#,
                ],
            )
            .read();

        assert_eq!((reading.entries.len(), reading.skipped_lines), (1, 5));
    }

    #[test]
    fn a_wrong_type_inside_a_message_costs_only_that_field() {
        let line = r#"{"type":"assistant","timestamp":"2026-12-24T03:28:46Z","cwd":7,"message":{"id":"msg_1","model":null,"usage":{"input_tokens":-3,"output_tokens":18446744073709551615},"content":[{"type":"tool_use","name":5},{"type":"tool_use","name":"Bash"},"text"]}}"#;
        let reading = Store::new().with("p/a.jsonl", &[line]).read();

        assert_eq!(
            reading.entries,
            [Entry {
                time: time("2026-12-24T03:28:46Z"),
                project: None,
                role: Role::Assistant(Answer {
                    message_id: Some("msg_1".into()),
                    model: None,
                    input_tokens: 0,
                    output_tokens: u64::MAX,
                    tools: vec!["Bash".into()],
                }),
            }]
        );
    }

    #[test]
    fn the_transcript_of_a_subagent_is_found_and_a_file_with_another_extension_is_not() {
        let reading = Store::new()
            .with("p/session.jsonl", &[USER])
            .with("p/session/subagents/agent-1.jsonl", &[ASSISTANT])
            .with("p/session/tool-results/1.txt", &[USER])
            .read();

        assert_eq!((reading.files, reading.entries.len()), (2, 2));
    }

    #[test]
    fn a_file_that_the_reader_cannot_open_is_counted_and_the_run_continues() {
        let store = Store::new()
            .with("p/a.jsonl", &[USER])
            .with("p/b.jsonl", &[USER])
            .with("p/c.jsonl", &[USER]);
        let transcripts = store.find();
        // Claude Code can remove a transcript between the walk and the read.
        fs::remove_file(store.dir.path().join("p/b.jsonl")).expect("the file is there");

        let reading = transcripts.read(|_| {});

        assert_eq!(
            (reading.files, reading.unreadable, reading.entries.len()),
            (2, 1, 2)
        );
    }

    #[test]
    fn a_projects_directory_that_does_not_exist_is_an_error_that_names_it() {
        let store = Store::new();
        let missing = store.dir.path().join("missing");

        let error = Transcripts::find(&missing).expect_err("the directory does not exist");

        assert!(
            error.to_string().contains(&missing.display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn each_file_reports_its_size_and_the_threads_are_at_most_the_processors() {
        let mut store = Store::new();
        for index in 0..200 {
            store = store.with(&format!("p/{index}.jsonl"), &[USER]);
        }
        let transcripts = store.find();
        let seen = Mutex::new((0_u64, HashSet::new()));

        let reading = transcripts.read(|bytes| {
            let mut seen = seen.lock().expect("no reader thread panics");
            seen.0 += bytes;
            seen.1.insert(std::thread::current().id());
        });

        let (bytes, threads) = seen.into_inner().expect("no reader thread panics");
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        assert_eq!((reading.files, transcripts.file_count()), (200, 200));
        assert_eq!(bytes, transcripts.total_bytes());
        assert!(bytes > 0);
        assert!(threads.len() <= processors, "{} threads", threads.len());
    }

    #[test]
    fn a_path_in_a_worktrees_directory_belongs_to_its_repository() {
        for (cwd, project) in [
            ("/code/tools", "tools"),
            ("/code/tools/", "tools"),
            ("/code/tools/src/gsw", "gsw"),
            ("/code/tools-worktrees/issue-8", "tools"),
            ("/code/tools-worktrees/issue-8/src/gsw", "tools"),
            ("/code/a-worktrees/x/b-worktrees/y", "b"),
            // The directory itself is not a path in it.
            ("/code/tools-worktrees", "tools-worktrees"),
            ("/code/-worktrees/x", "x"),
            ("/code/日本語", "日本語"),
            ("/code/café-worktrees/issue-8", "café"),
            ("/", "/"),
        ] {
            assert_eq!(project_name(cwd), project, "{cwd}");
        }
    }

    #[test]
    fn a_working_directory_with_multi_byte_characters_gives_the_project() {
        let reading = Store::new()
            .with(
                "p/a.jsonl",
                &[
                    r#"{"type":"user","timestamp":"2026-12-24T03:28:45Z","cwd":"/code/日本語"}"#,
                    r#"{"type":"user","timestamp":"2026-12-24T03:28:45Z","cwd":"/code/caf\u00e9"}"#,
                ],
            )
            .read();

        let projects: Vec<_> = reading
            .entries
            .iter()
            .filter_map(|entry| entry.project.as_deref())
            .collect();
        assert_eq!(projects, ["日本語", "café"]);
    }
}
