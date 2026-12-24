//! The project of a replay: the directory that it shows, and the file events
//! that belong to it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::reader::{FileEvent, FileEventKind};

/// The name of the node that holds each file outside the project.
pub const OUTSIDE: &str = "(outside)";

/// The directory that a replay shows.
#[derive(Debug, Clone)]
pub struct Project {
    roots: Vec<PathBuf>,
}

/// One dot of the replay: a session, or one subagent of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Actor {
    /// The session.
    pub session: Arc<str>,
    /// The subagent. `None` for the main agent of the session.
    pub subagent: Option<Subagent>,
}

/// A subagent. It holds the agent ID. The ID is `None` for an old transcript
/// whose sidechain entries have no `agentId`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Subagent(pub Option<Arc<str>>);

/// One call on a file of the project, as the replay shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The time of the call.
    pub time: DateTime<Utc>,
    /// Who made the call.
    pub actor: Actor,
    /// The path below the project, or a path below [`OUTSIDE`].
    pub path: String,
    /// What the call does with the file.
    pub kind: FileEventKind,
}

impl Project {
    /// `names` are the absolute paths of the one directory, for example the path
    /// that the user gave and the path with no symbolic link in it.
    #[must_use]
    pub fn new(names: impl IntoIterator<Item = PathBuf>) -> Self {
        Self { roots: Vec::new() }
    }

    /// The path of `path` below the project, with `/` between the components.
    /// `None` when it is outside. `""` for the project itself.
    #[must_use]
    pub fn relative(&self, path: &Path) -> Option<String> {
        None
    }

    /// The activities of the project, in the order of time.
    #[must_use]
    pub fn activities(
        &self,
        events: &[FileEvent],
        resolve: impl Fn(&Path) -> PathBuf,
    ) -> Vec<Activity> {
        Vec::new()
    }
}

/// Follows the symbolic links of the longest part of `path` that exists.
#[must_use]
pub fn resolve_links(path: &Path) -> PathBuf {
    PathBuf::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(names: &[&str]) -> Project {
        Project::new(names.iter().map(PathBuf::from))
    }

    /// The project of most tests.
    fn tools() -> Project {
        project(&["/code/tools"])
    }

    fn relative(project: &Project, path: &str) -> Option<String> {
        project.relative(Path::new(path))
    }

    fn time(second: u32) -> DateTime<Utc> {
        format!("2026-12-24T03:28:{second:02}Z")
            .parse()
            .expect("a time")
    }

    /// A read by the main agent of the session `s1`.
    fn event(cwd: &str, path: &str) -> FileEvent {
        FileEvent {
            time: time(0),
            session: "s1".into(),
            agent: None,
            is_sidechain: false,
            cwd: cwd.into(),
            path: path.into(),
            kind: FileEventKind::Read,
            call_id: None,
        }
    }

    fn activities(project: &Project, events: &[FileEvent]) -> Vec<Activity> {
        project.activities(events, Path::to_path_buf)
    }

    /// The paths of the activities of [`tools`].
    fn paths(events: &[FileEvent]) -> Vec<String> {
        activities(&tools(), events)
            .into_iter()
            .map(|activity| activity.path)
            .collect()
    }

    #[test]
    fn a_path_below_the_project_is_relative_to_it() {
        assert_eq!(
            relative(&tools(), "/code/tools/src/a.rs").as_deref(),
            Some("src/a.rs")
        );
    }

    #[test]
    fn the_project_itself_is_the_empty_path() {
        assert_eq!(relative(&tools(), "/code/tools").as_deref(), Some(""));
        assert_eq!(relative(&tools(), "/code/tools/").as_deref(), Some(""));
    }

    #[test]
    fn a_sibling_and_a_parent_are_outside_the_project() {
        for path in ["/code/tools2/x", "/code", "/x", "code/tools/x"] {
            assert_eq!(relative(&tools(), path), None, "{path}");
        }
    }

    #[test]
    fn the_dot_components_go_before_the_compare() {
        for (path, expected) in [
            ("/code/tools/./src/../a.rs", Some("a.rs")),
            ("/code/x/../tools/a.rs", Some("a.rs")),
            ("/../../code/tools/a.rs", Some("a.rs")),
            ("/code/tools/../secret/x", None),
        ] {
            assert_eq!(relative(&tools(), path).as_deref(), expected, "{path}");
        }
        let dotted = project(&["/code/x/.././tools"]);
        assert_eq!(relative(&dotted, "/code/tools/a").as_deref(), Some("a"));
    }

    #[test]
    fn a_path_that_leaves_the_project_shows_only_its_file_name() {
        let events = [
            event("/code/tools", "/code/tools/../secret/x"),
            event("/code/tools", "../secret/x"),
        ];

        let paths = paths(&events);

        assert_eq!(paths, ["(outside)/x", "(outside)/x"]);
    }

    #[test]
    fn a_path_outside_with_no_file_name_is_the_outside_node() {
        assert_eq!(paths(&[event("/code/tools", "/")]), ["(outside)"]);
    }

    #[test]
    fn a_path_in_each_form_of_worktree_belongs_to_the_repository() {
        for path in [
            "/code/tools-worktrees/issue-8/src/x.rs",
            "/code/tools/.claude/worktrees/agent-1/src/x.rs",
            "/code/tools-worktrees/a/.claude/worktrees/b/src/x.rs",
            "/code/tools/.claude/worktrees/b/.claude/worktrees/c/src/x.rs",
        ] {
            assert_eq!(
                relative(&tools(), path).as_deref(),
                Some("src/x.rs"),
                "{path}"
            );
        }
        assert_eq!(
            relative(&tools(), "/code/tools-worktrees/issue-8").as_deref(),
            Some("")
        );
    }

    #[test]
    fn a_worktrees_directory_with_no_name_below_it_is_outside_the_project() {
        assert_eq!(relative(&tools(), "/code/tools-worktrees"), None);
        assert_eq!(
            paths(&[event("/code/tools-worktrees", "/code/tools/a")]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_worktrees_directory_inside_the_project_keeps_its_name() {
        assert_eq!(
            relative(&tools(), "/code/tools/docs/foo-worktrees/a.md").as_deref(),
            Some("docs/foo-worktrees/a.md")
        );
    }

    #[test]
    fn a_project_that_is_given_as_a_worktree_is_its_repository() {
        for name in [
            "/code/tools-worktrees/a",
            "/code/tools/.claude/worktrees/a",
            "/code/tools-worktrees/a/.claude/worktrees/b",
        ] {
            assert_eq!(
                relative(&project(&[name]), "/code/tools/src/x").as_deref(),
                Some("src/x"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_subdirectory_of_a_worktree_is_that_subdirectory_of_the_repository() {
        let src = project(&["/code/tools-worktrees/a/src"]);

        assert_eq!(relative(&src, "/code/tools/src/x").as_deref(), Some("x"));
        assert_eq!(
            relative(&src, "/code/tools/.claude/worktrees/b/src/x").as_deref(),
            Some("x")
        );
        assert_eq!(relative(&src, "/code/tools/README.md"), None);
    }

    #[test]
    fn each_name_of_the_project_counts() {
        let two = project(&["/home/u/code/tools", "/volumes/disk/tools"]);

        for path in ["/home/u/code/tools/a", "/volumes/disk/tools/a"] {
            assert_eq!(relative(&two, path).as_deref(), Some("a"), "{path}");
        }
    }

    #[test]
    fn a_project_holds_each_of_its_roots_one_time() {
        let two = project(&["/code/tools", "/code/tools/", "/code/tools-worktrees/a"]);

        assert_eq!(two.roots, [PathBuf::from("/code/tools")]);
    }

    #[test]
    fn only_a_session_with_its_working_directory_in_the_project_belongs_to_it() {
        let events = [
            event("/code/other", "/code/tools/other"),
            event("/code", "/code/tools/parent"),
            event("/code/tools/src", "/code/tools/below"),
            event("/code/tools-worktrees/a", "/code/tools/worktree"),
            event("/code/tools/../other", "/code/tools/dots"),
        ];

        assert_eq!(paths(&events), ["below", "worktree"]);
    }

    #[test]
    fn a_relative_path_starts_at_the_working_directory() {
        let events = [
            event("/code/tools/src", "a.rs"),
            event("/code/tools-worktrees/w/src", "./b.rs"),
        ];

        assert_eq!(paths(&events), ["src/a.rs", "src/b.rs"]);
    }

    #[test]
    fn a_path_in_a_home_directory_is_outside_the_project() {
        for (path, expected) in [("~/secret/x.md", "(outside)/x.md"), ("~", "(outside)/~")] {
            assert_eq!(paths(&[event("/code/tools", path)]), [expected], "{path}");
        }
    }

    #[test]
    fn a_path_with_multi_byte_characters_stays_as_it_is() {
        let events = [
            event("/code/tools", "/code/tools/日本語/café.rs"),
            event("/code/tools", "/code/秘密/café.rs"),
        ];

        assert_eq!(paths(&events), ["日本語/café.rs", "(outside)/café.rs"]);
    }

    #[test]
    fn a_path_through_a_symbolic_link_is_inside_the_project() {
        let events = [event("/code/tools", "/home/u/code/tools/a")];

        let activities = tools().activities(&events, |path| {
            path.strip_prefix("/home/u")
                .map_or_else(|_| path.to_path_buf(), |rest| Path::new("/").join(rest))
        });

        let paths: Vec<_> = activities.iter().map(|activity| &*activity.path).collect();
        assert_eq!(paths, ["a"]);
    }

    #[test]
    fn a_copy_of_a_call_counts_one_time_and_the_earliest_one_counts() {
        let copy = |second, path: &str| FileEvent {
            time: time(second),
            call_id: Some("toolu_1".into()),
            ..event("/code/tools", path)
        };
        let events = [copy(2, "late"), copy(1, "first"), copy(1, "second")];

        assert_eq!(paths(&events), ["first"]);
    }

    #[test]
    fn a_copy_outside_the_project_does_not_hide_the_call_of_the_project() {
        let copy = |second, cwd: &str| FileEvent {
            time: time(second),
            call_id: Some("toolu_1".into()),
            ..event(cwd, "a")
        };
        let events = [copy(1, "/code/other"), copy(2, "/code/tools")];

        assert_eq!(paths(&events), ["a"]);
    }

    #[test]
    fn each_call_with_no_id_counts() {
        let events = [event("/code/tools", "a"), event("/code/tools", "a")];

        assert_eq!(paths(&events), ["a", "a"]);
    }

    #[test]
    fn the_activities_are_in_the_order_of_time_and_keep_their_order_at_one_time() {
        let at = |second, path: &str| FileEvent {
            time: time(second),
            ..event("/code/tools", path)
        };
        let events = [at(3, "d"), at(1, "b"), at(1, "c"), at(0, "a")];

        assert_eq!(paths(&events), ["a", "b", "c", "d"]);
    }

    #[test]
    fn an_activity_keeps_the_time_the_kind_and_the_session_of_its_event() {
        let change = FileEvent {
            time: time(7),
            kind: FileEventKind::Change,
            ..event("/code/tools", "a")
        };

        assert_eq!(
            activities(&tools(), &[change]),
            [Activity {
                time: time(7),
                actor: Actor {
                    session: "s1".into(),
                    subagent: None,
                },
                path: "a".into(),
                kind: FileEventKind::Change,
            }]
        );
    }

    #[test]
    fn the_main_agent_and_each_subagent_are_different_actors() {
        let by = |is_sidechain, agent: Option<&str>| FileEvent {
            is_sidechain,
            agent: agent.map(Into::into),
            ..event("/code/tools", "a")
        };
        let events = [
            by(false, None),
            by(false, Some("a0")),
            by(true, Some("a1")),
            by(true, Some("a2")),
            by(true, None),
        ];

        let subagents: Vec<_> = activities(&tools(), &events)
            .into_iter()
            .map(|activity| activity.actor.subagent)
            .collect();

        assert_eq!(
            subagents,
            [
                None,
                None,
                Some(Subagent(Some("a1".into()))),
                Some(Subagent(Some("a2".into()))),
                Some(Subagent(None)),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_links_of_the_part_that_exists_are_followed() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dir.path().canonicalize().expect("the directory exists");
        std::fs::create_dir(root.join("real")).expect("the folder");
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).expect("the link");

        assert_eq!(
            resolve_links(&root.join("link/gone/café.rs")),
            root.join("real/gone/café.rs")
        );
        assert_eq!(
            resolve_links(&root.join("link")).as_os_str(),
            root.join("real").as_os_str()
        );
        assert_eq!(
            resolve_links(Path::new("no-such-name/x")),
            Path::new("no-such-name/x")
        );
    }
}
