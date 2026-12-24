//! The reader of the Claude Code transcripts.
//!
//! [`Transcripts::find`] walks the projects directory, and
//! [`Transcripts::read`] reads each file that it found, on one thread for each
//! processor. A file or a line that the reader cannot read never stops a run.
//! The reader counts it, and it continues.
//!
//! An [`Entry`] holds the time, names, and numbers. It never holds the text of
//! a prompt, of an answer, or of a tool call, thus no view can show that text.
//! A [`FileEvent`] holds the path of the file of a call, and nothing else of
//! the input of that call.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use claude_transcript::Record;
use rayon::prelude::*;
use serde_json::value::RawValue;
use walkdir::WalkDir;

/// The extension of a transcript.
const TRANSCRIPT_EXTENSION: &str = "jsonl";
/// The end of the name of a directory that holds the worktrees of a repository.
const WORKTREES_SUFFIX: &str = "-worktrees";

const KEY_TYPE: &str = "type";
const KEY_TIMESTAMP: &str = "timestamp";
const KEY_MESSAGE: &str = "message";
const KEY_ID: &str = "id";
const KEY_MODEL: &str = "model";
const KEY_USAGE: &str = "usage";
const KEY_INPUT_TOKENS: &str = "input_tokens";
const KEY_OUTPUT_TOKENS: &str = "output_tokens";
const KEY_CONTENT: &str = "content";
const KEY_NAME: &str = "name";
const KEY_INPUT: &str = "input";
const KEY_FILE_PATH: &str = "file_path";
const KEY_NOTEBOOK_PATH: &str = "notebook_path";
const KEY_SESSION_ID: &str = "sessionId";
const KEY_AGENT_ID: &str = "agentId";
const KEY_IS_SIDECHAIN: &str = "isSidechain";
const TYPE_USER: &str = "user";
const TYPE_ASSISTANT: &str = "assistant";
const TYPE_TOOL_USE: &str = "tool_use";
const TOOL_READ: &str = "Read";
const TOOL_EDIT: &str = "Edit";
const TOOL_WRITE: &str = "Write";
const TOOL_MULTI_EDIT: &str = "MultiEdit";
const TOOL_NOTEBOOK_EDIT: &str = "NotebookEdit";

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
    /// and each of these lines holds the same ID. A line can hold the usage of
    /// an answer that was not complete, thus the largest usage is the correct
    /// one.
    pub message_id: Option<Box<str>>,
    /// `message.model`.
    pub model: Option<Arc<str>>,
    /// `message.usage.input_tokens`, or 0.
    pub input_tokens: u64,
    /// `message.usage.output_tokens`, or 0.
    pub output_tokens: u64,
    /// Each `tool_use` item with a `name`, in file order.
    pub tools: Vec<ToolCall>,
}

/// One `tool_use` item of an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The `id` of the item. A copy of a session repeats it.
    pub id: Option<Box<str>>,
    /// The `name` of the tool.
    pub name: Arc<str>,
}

/// One call of a tool that reads or changes a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEvent {
    /// The time of the entry.
    pub time: DateTime<Utc>,
    /// `sessionId` of the entry.
    pub session: Arc<str>,
    /// `agentId` of the entry. Only an entry of a subagent has one.
    pub agent: Option<Arc<str>>,
    /// `isSidechain` of the entry is `true`. A missing value or a wrong type is
    /// `false`.
    pub is_sidechain: bool,
    /// The working directory of the entry.
    pub cwd: Arc<str>,
    /// The path as the call holds it, with no change.
    pub path: Box<str>,
    /// What the call does with the file.
    pub kind: FileEventKind,
    /// `id` of the `tool_use` item. A copy of a session repeats it.
    pub call_id: Option<Box<str>>,
}

/// What a call does with a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEventKind {
    /// The call reads the file.
    Read,
    /// The call changes the file.
    Change,
}

/// What [`Transcripts::read`] learned.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// The entries, in the order of the paths of their files and then in file
    /// order.
    pub entries: Vec<Entry>,
    /// The calls on files, in the order of the paths of their files and then in
    /// file order.
    pub file_events: Vec<FileEvent>,
    /// The count of the files that the reader read to their end.
    pub files: usize,
    /// The count of the files and the directories that the reader could not
    /// read.
    pub unreadable: usize,
    /// The count of the lines that are not a JSON object, and of the entries of
    /// the type `user` or `assistant` with a `timestamp` that is not a time.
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
    source: io::Error,
}

impl Transcripts {
    /// Finds each `.jsonl` file below `projects_dir`, at each depth. The
    /// transcripts of the subagents are below the directory of their session.
    ///
    /// The walk goes through a symbolic link. A transcript with two routes is in
    /// the result one time. A directory below `projects_dir` that it cannot list
    /// adds 1 to [`Reading::unreadable`].
    ///
    /// # Errors
    ///
    /// Returns a [`FindError`] when `projects_dir` itself cannot be listed, for
    /// example because it does not exist.
    pub fn find(projects_dir: &Path) -> Result<Self, FindError> {
        std::fs::read_dir(projects_dir).map_err(|source| FindError {
            path: projects_dir.to_path_buf(),
            source,
        })?;
        let mut found = Self {
            files: Vec::new(),
            unreadable: 0,
        };
        let walk = WalkDir::new(projects_dir)
            .follow_links(true)
            .sort_by_file_name();
        // The canonical path of each transcript that the result holds.
        let mut seen = HashSet::new();
        for item in walk {
            let file = item.map_err(io::Error::from).and_then(|item| {
                let is_transcript = item.file_type().is_file()
                    && item
                        .path()
                        .extension()
                        .is_some_and(|extension| extension == TRANSCRIPT_EXTENSION);
                if !is_transcript || !seen.insert(std::fs::canonicalize(item.path())?) {
                    return Ok(None);
                }
                let bytes = item.metadata()?.len();
                Ok(Some(TranscriptFile {
                    path: item.into_path(),
                    bytes,
                }))
            });
            match file {
                Ok(file) => found.files.extend(file),
                Err(_) => found.unreadable += 1,
            }
        }
        Ok(found)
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
    pub fn read(&self, on_file: impl Fn(u64) + Sync) -> Reading {
        // The global pool of rayon has one thread for each processor.
        let files: Vec<FileReading> = self
            .files
            .par_iter()
            .map(|file| {
                let reading = read_file(&file.path);
                on_file(file.bytes);
                reading
            })
            .collect();

        let mut reading = Reading {
            unreadable: self.unreadable,
            ..Reading::default()
        };
        for file in files {
            reading.entries.extend(file.entries);
            reading.file_events.extend(file.file_events);
            reading.skipped_lines += file.skipped_lines;
            if file.complete {
                reading.files += 1;
            } else {
                reading.unreadable += 1;
            }
        }
        reading
    }
}

/// What one transcript gave.
#[derive(Default)]
struct FileReading {
    entries: Vec<Entry>,
    file_events: Vec<FileEvent>,
    skipped_lines: usize,
    /// Whether the reader read the file to its end.
    complete: bool,
}

/// Reads one transcript.
fn read_file(path: &Path) -> FileReading {
    match File::open(path) {
        Ok(file) => read_lines(BufReader::new(file)),
        Err(_) => FileReading::default(),
    }
}

/// Reads the lines of one transcript. The entries before a fault stay in the
/// result.
fn read_lines(mut file: impl BufRead) -> FileReading {
    let mut reading = FileReading::default();
    let mut names = Names::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        match file.read_until(b'\n', &mut line) {
            Ok(0) => {
                reading.complete = true;
                return reading;
            }
            Ok(_) => match read_line(&line, &mut names) {
                Line::Used(entry, file_events) => {
                    reading.entries.push(entry);
                    reading.file_events.extend(file_events);
                }
                Line::NotUsed => {}
                Line::Faulty => reading.skipped_lines += 1,
            },
            Err(_) => return reading,
        }
    }
}

/// The names of one transcript. Each name is in memory one time, because a
/// transcript repeats its project and its model on each line.
#[derive(Default)]
struct Names(HashSet<Arc<str>>);

impl Names {
    fn shared(&mut self, name: &str) -> Arc<str> {
        if let Some(shared) = self.0.get(name) {
            return Arc::clone(shared);
        }
        let shared: Arc<str> = name.into();
        self.0.insert(Arc::clone(&shared));
        shared
    }
}

/// What the reader does with one line.
enum Line {
    /// The line is an entry of the pictures, with its calls on files.
    Used(Entry, Vec<FileEvent>),
    /// The line is correct, but it is not an entry of the pictures.
    NotUsed,
    /// The reader cannot use the line.
    Faulty,
}

/// Reads one line of a transcript.
fn read_line(line: &[u8], names: &mut Names) -> Line {
    if line.trim_ascii().is_empty() {
        return Line::NotUsed;
    }
    let Some(record) = Record::parse(line) else {
        return Line::Faulty;
    };
    let is_answer = match record.get::<String>(KEY_TYPE).as_deref() {
        Some(TYPE_USER) => false,
        Some(TYPE_ASSISTANT) => true,
        _ => return Line::NotUsed,
    };
    if !record.has_key(KEY_TIMESTAMP) {
        return Line::NotUsed;
    }
    let Some(time) = record
        .get::<String>(KEY_TIMESTAMP)
        .and_then(|text| DateTime::parse_from_rfc3339(&text).ok())
    else {
        return Line::Faulty;
    };
    let time = time.to_utc();
    let cwd = record.cwd();
    let project = cwd.as_deref().map(|cwd| names.shared(project_name(cwd)));
    let (role, file_calls) = if is_answer {
        let (answer, file_calls) = read_answer(&record, names);
        (Role::Assistant(answer), file_calls)
    } else {
        (Role::User, Vec::new())
    };
    let file_events = file_events(&record, time, cwd.as_deref(), file_calls, names);
    Line::Used(
        Entry {
            time,
            project,
            role,
        },
        file_events,
    )
}

/// The events of the calls on files of one entry.
///
/// An entry with no `cwd` or with no string `sessionId` gives no event, because
/// nobody can tell its project or its session.
fn file_events(
    entry: &Record<'_>,
    time: DateTime<Utc>,
    cwd: Option<&str>,
    calls: Vec<FileCall>,
    names: &mut Names,
) -> Vec<FileEvent> {
    if calls.is_empty() {
        return Vec::new();
    }
    let (Some(cwd), Some(session)) = (cwd, entry.get::<String>(KEY_SESSION_ID)) else {
        return Vec::new();
    };
    let cwd = names.shared(cwd);
    let session = names.shared(&session);
    let agent = entry
        .get::<String>(KEY_AGENT_ID)
        .map(|agent| names.shared(&agent));
    let is_sidechain = entry.get::<bool>(KEY_IS_SIDECHAIN) == Some(true);
    calls
        .into_iter()
        .map(|call| FileEvent {
            time,
            session: Arc::clone(&session),
            agent: agent.clone(),
            is_sidechain,
            cwd: Arc::clone(&cwd),
            path: call.path,
            kind: call.kind,
            call_id: call.call_id,
        })
        .collect()
}

/// The facts of one call on a file that only its `tool_use` item holds.
struct FileCall {
    path: Box<str>,
    kind: FileEventKind,
    call_id: Option<Box<str>>,
}

/// What the tool `name` does with a file. `None` for each tool that is not one
/// of the file tools.
fn file_event_kind(name: &str) -> Option<FileEventKind> {
    match name {
        TOOL_READ => Some(FileEventKind::Read),
        TOOL_EDIT | TOOL_WRITE | TOOL_MULTI_EDIT | TOOL_NOTEBOOK_EDIT => {
            Some(FileEventKind::Change)
        }
        _ => None,
    }
}

/// The path that the input of a `tool_use` item names. An empty path is no path.
fn file_path(item: &Record<'_>) -> Option<Box<str>> {
    let input = object(item, KEY_INPUT)?;
    input
        .get::<String>(KEY_FILE_PATH)
        .or_else(|| input.get::<String>(KEY_NOTEBOOK_PATH))
        .filter(|path| !path.is_empty())
        .map(String::into_boxed_str)
}

/// Reads the `message` of an entry of the type `assistant`, and the calls on
/// files that its content holds.
///
/// Each field stands alone. A field that is missing, or that has a wrong type,
/// does not cost the other fields.
fn read_answer(entry: &Record<'_>, names: &mut Names) -> (Answer, Vec<FileCall>) {
    let Some(message) = object(entry, KEY_MESSAGE) else {
        return (Answer::default(), Vec::new());
    };
    let usage = object(&message, KEY_USAGE);
    let tokens = |key| {
        usage
            .as_ref()
            .and_then(|usage| usage.get::<u64>(key))
            .unwrap_or(0)
    };
    // The content of an answer is an array. Each other form holds no tool call.
    let content: Vec<&RawValue> = message
        .raw(KEY_CONTENT)
        .and_then(|content| serde_json::from_str(content.get()).ok())
        .unwrap_or_default();
    let mut file_calls = Vec::new();
    let tools = content
        .into_iter()
        .filter_map(|item| Record::parse(item.get().as_bytes()))
        .filter(|item| item.get::<String>(KEY_TYPE).as_deref() == Some(TYPE_TOOL_USE))
        .filter_map(|item| {
            let name = item.get::<String>(KEY_NAME)?;
            let id = item.get::<String>(KEY_ID).map(String::into_boxed_str);
            let file = file_event_kind(&name).and_then(|kind| Some((kind, file_path(&item)?)));
            if let Some((kind, path)) = file {
                file_calls.push(FileCall {
                    path,
                    kind,
                    call_id: id.clone(),
                });
            }
            Some(ToolCall {
                id,
                name: names.shared(&name),
            })
        })
        .collect();
    let answer = Answer {
        message_id: message.get::<String>(KEY_ID).map(String::into_boxed_str),
        model: message
            .get::<String>(KEY_MODEL)
            .map(|model| names.shared(&model)),
        input_tokens: tokens(KEY_INPUT_TOKENS),
        output_tokens: tokens(KEY_OUTPUT_TOKENS),
        tools,
    };
    (answer, file_calls)
}

/// The object that `record` holds as the value of `key`.
fn object<'a>(record: &Record<'a>, key: &str) -> Option<Record<'a>> {
    Record::parse(record.raw(key)?.get().as_bytes())
}

/// The project that a working directory belongs to.
///
/// `nwt` puts the worktrees of the repository `X` into `X-worktrees/`. Thus a
/// path in `X-worktrees/` belongs to `X`, at each depth, and the innermost such
/// directory counts. Each other path belongs to its last component.
#[must_use]
pub fn project_name(cwd: &str) -> &str {
    let mut components =
        Path::new(cwd)
            .components()
            .rev()
            .filter_map(|component| match component {
                Component::Normal(name) => name.to_str(),
                _ => None,
            });
    let Some(last) = components.next() else {
        return cwd;
    };
    components
        .find_map(repository_of_worktrees_dir)
        .unwrap_or(last)
}

/// The repository `X` of a directory with the name `X-worktrees`. `None` for
/// each other name, also for `-worktrees` alone.
pub(crate) fn repository_of_worktrees_dir(name: &str) -> Option<&str> {
    name.strip_suffix(WORKTREES_SUFFIX)
        .filter(|repository| !repository.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use std::io::Read;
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
    const ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-12-24T03:28:46Z","cwd":"/code/tools","message":{"id":"msg_1","model":"claude-opus-5-5","usage":{"input_tokens":3,"output_tokens":40,"cache_read_input_tokens":500},"content":[{"type":"text","text":"an answer"},{"type":"tool_use","id":"toolu_1","name":"Read","input":{}},{"type":"tool_use","name":"Bash","input":{}}]}}"#;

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
                        tools: vec![
                            ToolCall {
                                id: Some("toolu_1".into()),
                                name: "Read".into(),
                            },
                            ToolCall {
                                id: None,
                                name: "Bash".into(),
                            },
                        ],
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
    fn a_line_that_is_not_utf8_costs_only_that_line() {
        let bytes = [USER.as_bytes(), &[0xff], USER.as_bytes()].join(&b'\n');

        let reading = read_lines(bytes.as_slice());

        assert_eq!(
            (
                reading.entries.len(),
                reading.skipped_lines,
                reading.complete
            ),
            (2, 1, true)
        );
    }

    /// A reader that always gives an error.
    struct Fault;

    impl io::Read for Fault {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("a fault"))
        }
    }

    #[test]
    fn the_entries_before_a_fault_in_the_read_stay() {
        let text = format!("{USER}\n");

        let reading = read_lines(BufReader::new(text.as_bytes().chain(Fault)));

        assert_eq!(
            (
                reading.entries.len(),
                reading.skipped_lines,
                reading.complete
            ),
            (1, 0, false)
        );
    }

    #[test]
    fn a_wrong_type_inside_a_message_costs_only_that_field() {
        let line = r#"{"type":"assistant","timestamp":"2026-12-24T03:28:46Z","cwd":7,"message":{"id":"msg_1","model":null,"usage":{"input_tokens":-3,"output_tokens":18446744073709551615},"content":[{"type":"tool_use","name":5},{"type":"tool_use","id":7,"name":"Bash"},"text"]}}"#;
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
                    tools: vec![ToolCall {
                        id: None,
                        name: "Bash".into(),
                    }],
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

    #[cfg(unix)]
    #[test]
    fn a_fault_in_the_walk_is_counted_and_the_run_continues() {
        let store = Store::new().with("p/a.jsonl", &[USER]);
        std::os::unix::fs::symlink(
            store.dir.path().join("missing"),
            store.dir.path().join("p/broken.jsonl"),
        )
        .expect("the link");

        let reading = store.read();

        assert_eq!((reading.files, reading.unreadable), (1, 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_transcript_with_two_routes_counts_one_time() {
        use std::os::unix::fs::symlink;

        let store = Store::new()
            .with("old/a.jsonl", &[USER, ASSISTANT])
            .with("old/b.jsonl", &[USER]);
        let outside = Store::new().with("d.jsonl", &[USER]);
        let root = store.dir.path();
        symlink(root.join("old"), root.join("new")).expect("the link to a directory");
        symlink(root.join("old/a.jsonl"), root.join("old/c.jsonl")).expect("the link to a file");
        symlink(outside.dir.path(), root.join("outside")).expect("the link out of the store");

        let reading = store.read();

        assert_eq!(
            (reading.files, reading.unreadable, reading.entries.len()),
            (3, 0, 4)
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

    /// An entry of the type `assistant` with one `tool_use` item for each of
    /// `calls`, which holds the name of the tool and the JSON of its input.
    fn calls_line(head: &str, calls: &[(&str, &str)]) -> String {
        let content: Vec<String> = calls
            .iter()
            .enumerate()
            .map(|(index, (name, input))| {
                format!(
                    r#"{{"type":"tool_use","id":"toolu_{index}","name":"{name}","input":{input}}}"#
                )
            })
            .collect();
        format!(
            r#"{{"type":"assistant","timestamp":"2026-12-24T03:28:46Z",{head},"message":{{"content":[{}]}}}}"#,
            content.join(",")
        )
    }

    /// The fields of a main entry that a file event needs.
    const HEAD: &str = r#""sessionId":"s1","cwd":"/code/tools""#;

    /// Reads one transcript with one line.
    fn read_line_of(head: &str, calls: &[(&str, &str)]) -> Reading {
        Store::new()
            .with("p/a.jsonl", &[&calls_line(head, calls)])
            .read()
    }

    /// The event of the call `index` of a main entry with [`HEAD`].
    fn event(index: usize, path: &str, kind: FileEventKind) -> FileEvent {
        FileEvent {
            time: time("2026-12-24T03:28:46Z"),
            session: "s1".into(),
            agent: None,
            is_sidechain: false,
            cwd: "/code/tools".into(),
            path: path.into(),
            kind,
            call_id: Some(format!("toolu_{index}").into()),
        }
    }

    #[test]
    fn each_of_the_five_file_tools_gives_one_event_with_its_kind() {
        for (tool, kind) in [
            ("Read", FileEventKind::Read),
            ("Edit", FileEventKind::Change),
            ("Write", FileEventKind::Change),
            ("MultiEdit", FileEventKind::Change),
            ("NotebookEdit", FileEventKind::Change),
        ] {
            let reading = read_line_of(HEAD, &[(tool, r#"{"file_path":"/code/tools/a.rs"}"#)]);

            assert_eq!(
                reading.file_events,
                [event(0, "/code/tools/a.rs", kind)],
                "{tool}"
            );
        }
    }

    #[test]
    fn another_tool_with_a_file_path_gives_no_event() {
        let input = r#"{"file_path":"/code/tools/a.rs"}"#;

        let reading = read_line_of(HEAD, &[("Bash", input), ("read", input), ("Read", input)]);

        assert_eq!(
            reading.file_events,
            [event(2, "/code/tools/a.rs", FileEventKind::Read)]
        );
    }

    #[test]
    fn a_call_with_no_usable_path_gives_no_event_and_stays_a_tool_call() {
        for input in [
            "{}",
            r#"{"file_path":7}"#,
            r#"{"file_path":""}"#,
            r#"{"file_path":null,"notebook_path":[]}"#,
            r#""/code/tools/a.rs""#,
            r#"["/code/tools/a.rs"]"#,
            "null",
        ] {
            let reading = read_line_of(HEAD, &[("Read", input), ("Edit", r#"{"file_path":"b"}"#)]);

            assert_eq!(
                reading.file_events,
                [event(1, "b", FileEventKind::Change)],
                "{input}"
            );
            let tools = match &reading.entries.first().expect("an entry").role {
                Role::Assistant(answer) => answer.tools.len(),
                Role::User => 0,
            };
            assert_eq!(tools, 2, "{input}");
        }
    }

    #[test]
    fn the_notebook_path_is_the_path_when_the_file_path_is_not_a_string() {
        let reading = read_line_of(
            HEAD,
            &[
                ("NotebookEdit", r#"{"notebook_path":"a.ipynb"}"#),
                (
                    "NotebookEdit",
                    r#"{"file_path":7,"notebook_path":"b.ipynb"}"#,
                ),
                (
                    "NotebookEdit",
                    r#"{"file_path":"c.ipynb","notebook_path":"d.ipynb"}"#,
                ),
            ],
        );

        assert_eq!(
            reading.file_events,
            [
                event(0, "a.ipynb", FileEventKind::Change),
                event(1, "b.ipynb", FileEventKind::Change),
                event(2, "c.ipynb", FileEventKind::Change),
            ]
        );
    }

    #[test]
    fn two_calls_of_one_entry_give_two_events_in_their_order() {
        let reading = read_line_of(
            HEAD,
            &[
                ("Write", r#"{"file_path":"z"}"#),
                ("Read", r#"{"file_path":"a"}"#),
            ],
        );

        assert_eq!(
            reading.file_events,
            [
                event(0, "z", FileEventKind::Change),
                event(1, "a", FileEventKind::Read),
            ]
        );
    }

    #[test]
    fn the_events_are_in_the_order_of_the_paths_of_the_files_and_then_in_file_order() {
        let line =
            |path: &str| calls_line(HEAD, &[("Read", &format!(r#"{{"file_path":"{path}"}}"#))]);

        let reading = Store::new()
            .with("p/b.jsonl", &[&line("third")])
            .with("p/a.jsonl", &[&line("first"), &line("second")])
            .read();

        let paths: Vec<_> = reading
            .file_events
            .iter()
            .map(|event| &*event.path)
            .collect();
        assert_eq!(paths, ["first", "second", "third"]);
    }

    #[test]
    fn the_entry_of_a_subagent_gives_the_sidechain_flag_and_the_agent() {
        for (fields, is_sidechain, agent) in [
            (r#""isSidechain":true,"agentId":"a1""#, true, Some("a1")),
            (r#""isSidechain":true"#, true, None),
            (r#""isSidechain":false"#, false, None),
            (r#""isSidechain":"true","agentId":7"#, false, None),
        ] {
            let reading = read_line_of(
                &format!("{HEAD},{fields}"),
                &[("Read", r#"{"file_path":"a"}"#)],
            );

            let facts: Vec<_> = reading
                .file_events
                .iter()
                .map(|event| (event.is_sidechain, event.agent.as_deref()))
                .collect();
            assert_eq!(facts, [(is_sidechain, agent)], "{fields}");
        }
    }

    #[test]
    fn an_entry_with_no_working_directory_or_no_session_gives_no_event() {
        for head in [
            r#""sessionId":"s1""#,
            r#""sessionId":"s1","cwd":7"#,
            r#""sessionId":"s1","cwd":"""#,
            r#""cwd":"/code/tools""#,
            r#""sessionId":7,"cwd":"/code/tools""#,
        ] {
            let reading = read_line_of(head, &[("Read", r#"{"file_path":"a"}"#)]);

            assert_eq!(
                (reading.entries.len(), reading.file_events.len()),
                (1, 0),
                "{head}"
            );
        }
    }

    #[test]
    fn a_path_with_multi_byte_characters_passes_with_no_change() {
        let path = "/code/tools/日本語/café.rs";

        let reading = read_line_of(HEAD, &[("Read", &format!(r#"{{"file_path":"{path}"}}"#))]);

        assert_eq!(reading.file_events, [event(0, path, FileEventKind::Read)]);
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
