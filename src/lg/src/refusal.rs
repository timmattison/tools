//! The text that lg gives when it refuses the thing at its lock path.
//!
//! A refusal stops each lg command of each user, and lg does not fix the
//! state itself. Thus a person must fix it, and the text gives that person
//! each step: the exact command, the users who can run it, and the order.
//! [`Refusal::text`] makes the text for [`crate::place::holder`] and for
//! [`crate::place::claim`], so a client call and a failed start of the daemon
//! give the same steps.
//!
//! The module reads no file and no process. The caller collects the facts,
//! so a test can give a user that CI does not have.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::ids::{Pid, Uid};
use crate::user;

/// The command name of a daemon of an installed lg. A daemon of a binary with
/// another file name has that file name, which `Refusal::text` takes as a
/// parameter.
pub const DAEMON_COMMAND: &str = "lg";

/// The user that can do each step.
const ROOT: Uid = Uid::new(0);

/// The indent of each command line in the text.
const COMMAND_INDENT: &str = "  ";

/// The command that gives a step root privilege.
const SUDO: &str = "sudo";

/// The last line of a text with no daemon to stop.
const NEXT_COMMAND: &str = "The next lg command makes a new lock file.";

/// The last line of a text that stops a daemon.
const WHILE_DAEMON_RUNS: &str =
    "Do not remove the file while the daemon runs. A second daemon can \
                                 then start, and the load becomes the sum of the two daemons.";

/// The kind of a thing at the lock path that is not a regular file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A directory. `empty` is true when lg found no entry in it.
    Directory {
        /// True when lg found no entry in the directory.
        empty: bool,
    },
    /// A FIFO, also known as a named pipe.
    Fifo,
    /// A Unix socket.
    Socket,
    /// A symbolic link. lg never follows it.
    SymbolicLink,
    /// A block device.
    BlockDevice,
    /// A character device.
    CharacterDevice,
    /// A kind that the other values do not name.
    Other,
}

impl Kind {
    /// Gives the noun for the kind, for the text "it is a ...".
    fn noun(self) -> &'static str {
        match self {
            Self::Directory { .. } => "directory",
            Self::Fifo => "FIFO",
            Self::Socket => "socket",
            Self::SymbolicLink => "symbolic link",
            Self::BlockDevice => "block device",
            Self::CharacterDevice => "character device",
            Self::Other => "special file",
        }
    }

    /// Gives the command that removes a thing of this kind. A directory that
    /// lg did not find empty gets `rm -r`, which also removes an empty one.
    fn removal(self) -> &'static str {
        match self {
            Self::Directory { empty: true } => "rmdir",
            Self::Directory { empty: false } => "rm -r",
            _ => "rm",
        }
    }
}

/// The process that holds the lock of a refused file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockHolder {
    /// The PID of the process.
    pub pid: Pid,
    /// The user of the process.
    pub uid: Uid,
    /// The command name of the process, or `None` when lg cannot read it.
    pub command: Option<String>,
}

impl LockHolder {
    /// Tells if the holder is a daemon of lg. The holder is a daemon when its
    /// command name is [`DAEMON_COMMAND`], or when it is `daemon_command`, the
    /// name of a daemon that the lg of the reader starts. A holder with no
    /// known command name is not a daemon, so the text never tells a person to
    /// stop an unrelated process.
    fn is_daemon(&self, daemon_command: Option<&str>) -> bool {
        self.command
            .as_deref()
            .is_some_and(|name| name == DAEMON_COMMAND || Some(name) == daemon_command)
    }
}

/// Why lg refuses the thing at the lock path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    /// A regular file with more than one name, or with none.
    Links {
        /// The count of the names of the file.
        count: u64,
        /// The process that holds the lock of the file, if one does.
        holder: Option<LockHolder>,
    },
    /// A thing that is not a regular file.
    Kind(Kind),
}

impl Unfit {
    /// Tells if the owner of the directory of lg can do the removal. The
    /// sticky bit of that directory lets its owner remove each entry of it.
    /// But `rm -r` removes each entry in a directory first, and that needs
    /// the right to write in that directory.
    fn dir_owner_can_remove(&self) -> bool {
        !matches!(self, Self::Kind(Kind::Directory { empty: false }))
    }
}

/// The facts of one refusal of the lock path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The lock path.
    pub lock: PathBuf,
    /// The directory of lg, which holds the lock path.
    pub dir: PathBuf,
    /// Why lg refuses the thing at the lock path.
    pub unfit: Unfit,
    /// The owner of the thing at the lock path.
    pub owner: Uid,
    /// The owner of the directory of lg.
    pub dir_owner: Uid,
}

impl Refusal {
    /// Gives the text of the refusal for the user `me`. `name_of` gives the
    /// name of a user.
    ///
    /// The first line tells what lg found. The next lines give each step, in
    /// the order to do them, with its command on a line of its own. A command
    /// starts with `sudo` when `me` cannot do the step. `daemon_command` is
    /// the command name of a daemon that the lg of the reader starts. A holder
    /// with that name, or with the name `lg`, is a daemon of lg.
    #[must_use]
    pub fn text(
        &self,
        me: Uid,
        daemon_command: Option<&str>,
        name_of: &mut dyn FnMut(Uid) -> String,
    ) -> String {
        let lock = self.lock.display();
        let (finding, noun, removal, holder) = match &self.unfit {
            Unfit::Links { count, holder } => (
                format!(
                    "lg refuses {lock}: the file has {count} names, and lg uses a lock file with \
                     one name only."
                ),
                "file",
                "rm",
                Some(holder.as_ref()),
            ),
            Unfit::Kind(kind) => (
                format!(
                    "lg refuses {lock}: it is a {}, not a regular file.",
                    kind.noun()
                ),
                kind.noun(),
                kind.removal(),
                None,
            ),
        };
        let owner = name_of(self.owner);
        let (persons, removers) = if self.unfit.dir_owner_can_remove() {
            let dir = self.dir.display();
            let dir_owner = name_of(self.dir_owner);
            (
                format!(
                    "Its owner ({owner}), the owner of {dir} ({dir_owner}), or root can do this:"
                ),
                vec![self.owner, self.dir_owner],
            )
        } else {
            (
                format!("Its owner ({owner}) or root can do this:"),
                vec![self.owner],
            )
        };
        let path = shellquote::shell_quote(&self.lock.to_string_lossy());
        let remove = step(me, &removers, &format!("{removal} {path}"));
        let mut lines = vec![finding];
        let closing = match holder {
            Some(Some(holder)) if holder.is_daemon(daemon_command) => {
                let user = name_of(holder.uid);
                let pid = holder.pid;
                lines.push(format!(
                    "The daemon of {user} runs as process {pid} and holds the lock. Stop the \
                     daemon first. Its owner ({user}) or root can do this:"
                ));
                lines.push(step(me, &[holder.uid], &format!("kill {pid}")));
                lines.push(format!("Then remove the {noun}. {persons}"));
                WHILE_DAEMON_RUNS
            }
            Some(Some(holder)) => {
                let user = name_of(holder.uid);
                let pid = holder.pid;
                lines.push(match &holder.command {
                    Some(command) => format!(
                        "Process {pid} ({}) of {user} holds the lock. It is not a daemon of lg, \
                         thus do not stop it.",
                        printable(command)
                    ),
                    None => format!(
                        "Process {pid} of {user} holds the lock. lg cannot read its command \
                         name, thus do not stop it."
                    ),
                });
                lines.push(format!("Remove the {noun}. {persons}"));
                NEXT_COMMAND
            }
            Some(None) => {
                lines.push(format!(
                    "No daemon holds the lock. Remove the {noun}. {persons}"
                ));
                NEXT_COMMAND
            }
            None => {
                lines.push(format!("Remove the {noun}. {persons}"));
                NEXT_COMMAND
            }
        };
        lines.push(remove);
        lines.push(closing.to_owned());
        lines.join("\n")
    }

    /// Gives the refusal as an error of the kind
    /// [`io::ErrorKind::InvalidData`], with the text for the user of this
    /// process. [`is_refusal`] finds such an error.
    #[must_use]
    pub fn into_error(self) -> io::Error {
        let text = self.text(
            crate::process::current_uid(),
            crate::process::daemon_command_name().as_deref(),
            &mut user::name_or_number,
        );
        io::Error::new(io::ErrorKind::InvalidData, LockRefusal(text))
    }
}

/// Gives one command line of the text: the indent, then `command`. The
/// command starts with `sudo` when `me` is not root and is not one of the
/// users in `allowed`.
fn step(me: Uid, allowed: &[Uid], command: &str) -> String {
    if me == ROOT || allowed.contains(&me) {
        format!("{COMMAND_INDENT}{command}")
    } else {
        format!("{COMMAND_INDENT}{SUDO} {command}")
    }
}

/// Gives `text` with each control character escaped. A user can name a
/// program as they like, and a terminal acts on a control character that it
/// prints.
fn printable(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                character.escape_default().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// The error that carries the text of a refusal.
#[derive(Debug)]
pub struct LockRefusal(String);

impl fmt::Display for LockRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LockRefusal {}

/// Tells if `error` came from [`Refusal::into_error`].
#[must_use]
pub fn is_refusal(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<LockRefusal>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user that runs lg in most tests.
    const TIM: Uid = Uid::new(501);

    /// A different user.
    const SCYLOS: Uid = Uid::new(502);

    /// A user that owns nothing.
    const NOBODY: Uid = Uid::new(503);

    /// Gives the names of the users of the tests, and the number of each
    /// other user.
    fn name_of(uid: Uid) -> String {
        match uid.get() {
            0 => "root".to_owned(),
            501 => "tim".to_owned(),
            502 => "scylos".to_owned(),
            _ => uid.to_string(),
        }
    }

    /// Gives the text of `refusal` for `me`.
    fn text_for(refusal: &Refusal, me: Uid) -> String {
        refusal.text(me, None, &mut name_of)
    }

    /// A refusal of `/var/tmp/lg/lg.lock`, which `owner` owns, in a
    /// directory that `dir_owner` owns.
    fn refusal(unfit: Unfit, owner: Uid, dir_owner: Uid) -> Refusal {
        Refusal {
            lock: PathBuf::from("/var/tmp/lg/lg.lock"),
            dir: PathBuf::from("/var/tmp/lg"),
            unfit,
            owner,
            dir_owner,
        }
    }

    /// A file with two names and the holder `holder`.
    fn two_names(holder: Option<LockHolder>) -> Unfit {
        Unfit::Links { count: 2, holder }
    }

    /// The holder with the PID `pid`, the user `uid`, and the command
    /// `command`.
    fn holder(pid: i32, uid: Uid, command: Option<&str>) -> Option<LockHolder> {
        Some(LockHolder {
            pid: Pid::new(pid).unwrap(),
            uid,
            command: command.map(str::to_owned),
        })
    }

    /// Gives the command lines of a text, without their indent.
    fn commands(text: &str) -> Vec<&str> {
        text.lines()
            .filter_map(|line| line.strip_prefix(COMMAND_INDENT))
            .collect()
    }

    #[test]
    fn a_file_with_two_names_and_no_holder_gives_the_rm_step() {
        let text = text_for(&refusal(two_names(None), TIM, TIM), TIM);
        assert_eq!(
            text,
            "lg refuses /var/tmp/lg/lg.lock: the file has 2 names, and lg uses a lock file with \
             one name only.\n\
             No daemon holds the lock. Remove the file. Its owner (tim), the owner of \
             /var/tmp/lg (tim), or root can do this:\n  \
             rm '/var/tmp/lg/lg.lock'\n\
             The next lg command makes a new lock file."
        );
    }

    #[test]
    fn a_daemon_that_holds_the_lock_is_stopped_before_the_file_is_removed() {
        let unfit = two_names(holder(4321, SCYLOS, Some("lg")));
        let text = text_for(&refusal(unfit, TIM, TIM), TIM);
        assert_eq!(
            text,
            "lg refuses /var/tmp/lg/lg.lock: the file has 2 names, and lg uses a lock file with \
             one name only.\n\
             The daemon of scylos runs as process 4321 and holds the lock. Stop the daemon \
             first. Its owner (scylos) or root can do this:\n  \
             sudo kill 4321\n\
             Then remove the file. Its owner (tim), the owner of /var/tmp/lg (tim), or root can \
             do this:\n  \
             rm '/var/tmp/lg/lg.lock'\n\
             Do not remove the file while the daemon runs. A second daemon can then start, and \
             the load becomes the sum of the two daemons."
        );
    }

    #[test]
    fn a_holder_with_the_command_name_of_a_daemon_of_this_lg_is_stopped_first() {
        let unfit = two_names(holder(4321, SCYLOS, Some("lg-dev")));
        let text = refusal(unfit, TIM, TIM).text(TIM, Some("lg-dev"), &mut name_of);
        assert!(
            text.contains(
                "The daemon of scylos runs as process 4321 and holds the lock. Stop the daemon \
                 first."
            ),
            "{text}"
        );
        assert_eq!(
            commands(&text),
            ["sudo kill 4321", "rm '/var/tmp/lg/lg.lock'"],
            "{text}"
        );
    }

    #[test]
    fn a_holder_with_another_command_name_than_this_lg_is_never_stopped() {
        for own in [Some("lg"), None] {
            let unfit = two_names(holder(4321, SCYLOS, Some("lg-dev")));
            let text = refusal(unfit, TIM, TIM).text(TIM, own, &mut name_of);
            assert_eq!(commands(&text), ["rm '/var/tmp/lg/lg.lock'"], "{text}");
            assert!(text.contains("It is not a daemon of lg"), "{text}");
        }
    }

    #[test]
    fn a_holder_that_is_not_a_daemon_of_lg_is_named_and_never_stopped() {
        let unfit = two_names(holder(77, SCYLOS, Some("sqlite3")));
        let text = text_for(&refusal(unfit, SCYLOS, TIM), NOBODY);
        assert_eq!(
            text,
            "lg refuses /var/tmp/lg/lg.lock: the file has 2 names, and lg uses a lock file with \
             one name only.\n\
             Process 77 (sqlite3) of scylos holds the lock. It is not a daemon of lg, thus do \
             not stop it.\n\
             Remove the file. Its owner (scylos), the owner of /var/tmp/lg (tim), or root can do \
             this:\n  \
             sudo rm '/var/tmp/lg/lg.lock'\n\
             The next lg command makes a new lock file."
        );
    }

    #[test]
    fn a_holder_with_no_known_command_name_is_never_stopped() {
        let unfit = two_names(holder(77, SCYLOS, None));
        let text = text_for(&refusal(unfit, TIM, TIM), TIM);
        assert!(
            text.contains(
                "\nProcess 77 of scylos holds the lock. lg cannot read its command name, thus \
                 do not stop it.\n"
            ),
            "{text}"
        );
        assert_eq!(commands(&text), ["rm '/var/tmp/lg/lg.lock'"], "{text}");
    }

    #[test]
    fn a_control_character_in_the_command_name_is_escaped() {
        let unfit = two_names(holder(77, SCYLOS, Some("x\u{1b}[2Jy")));
        let text = text_for(&refusal(unfit, TIM, TIM), TIM);
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(
            text.contains("Process 77 (x\\u{1b}[2Jy) of scylos"),
            "{text}"
        );
    }

    #[test]
    fn the_text_gives_the_count_of_the_names() {
        let unfit = Unfit::Links {
            count: 3,
            holder: None,
        };
        let text = text_for(&refusal(unfit, TIM, TIM), TIM);
        assert!(text.contains(": the file has 3 names, "), "{text}");
    }

    #[test]
    fn each_kind_is_named_and_gets_its_removal_command() {
        let all = "Its owner (tim), the owner of /var/tmp/lg (tim), or root";
        let cases = [
            (Kind::Fifo, "FIFO", "rm", all),
            (Kind::Socket, "socket", "rm", all),
            (Kind::SymbolicLink, "symbolic link", "rm", all),
            (Kind::BlockDevice, "block device", "rm", all),
            (Kind::CharacterDevice, "character device", "rm", all),
            (Kind::Other, "special file", "rm", all),
            (Kind::Directory { empty: true }, "directory", "rmdir", all),
            (
                Kind::Directory { empty: false },
                "directory",
                "rm -r",
                "Its owner (tim) or root",
            ),
        ];
        for (kind, noun, removal, persons) in cases {
            let text = text_for(&refusal(Unfit::Kind(kind), TIM, TIM), TIM);
            assert_eq!(
                text,
                format!(
                    "lg refuses /var/tmp/lg/lg.lock: it is a {noun}, not a regular file.\n\
                     Remove the {noun}. {persons} can do this:\n  \
                     {removal} '/var/tmp/lg/lg.lock'\n\
                     The next lg command makes a new lock file."
                ),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_user_that_owns_neither_the_file_nor_the_directory_gets_sudo() {
        let text = text_for(&refusal(two_names(None), SCYLOS, TIM), NOBODY);
        assert_eq!(commands(&text), ["sudo rm '/var/tmp/lg/lg.lock'"], "{text}");
    }

    /// The directory has the sticky bit, thus its owner can remove a file of
    /// a different user.
    #[test]
    fn the_owner_of_the_directory_removes_the_file_with_no_sudo() {
        let text = text_for(&refusal(two_names(None), SCYLOS, TIM), TIM);
        assert_eq!(commands(&text), ["rm '/var/tmp/lg/lg.lock'"], "{text}");
    }

    /// The sticky bit lets the owner of the directory of lg remove an entry
    /// of it, but `rm -r` also removes each entry in the directory at the
    /// lock path, and that needs the right to write in that directory.
    #[test]
    fn the_owner_of_the_directory_of_lg_removes_a_directory_with_entries_with_sudo() {
        let full = Unfit::Kind(Kind::Directory { empty: false });
        let text = text_for(&refusal(full, SCYLOS, TIM), TIM);
        assert!(
            text.contains("\nRemove the directory. Its owner (scylos) or root can do this:\n"),
            "{text}"
        );
        assert_eq!(
            commands(&text),
            ["sudo rm -r '/var/tmp/lg/lg.lock'"],
            "{text}"
        );
        let empty = Unfit::Kind(Kind::Directory { empty: true });
        let text = text_for(&refusal(empty, SCYLOS, TIM), TIM);
        assert_eq!(commands(&text), ["rmdir '/var/tmp/lg/lg.lock'"], "{text}");
    }

    #[test]
    fn the_owner_of_the_daemon_stops_it_with_no_sudo_and_removes_the_file_with_sudo() {
        let unfit = two_names(holder(4321, SCYLOS, Some("lg")));
        let text = text_for(&refusal(unfit, TIM, TIM), SCYLOS);
        assert_eq!(
            commands(&text),
            ["kill 4321", "sudo rm '/var/tmp/lg/lg.lock'"],
            "{text}"
        );
    }

    #[test]
    fn root_needs_no_sudo_for_any_step() {
        let unfit = two_names(holder(4321, SCYLOS, Some("lg")));
        let text = text_for(&refusal(unfit, SCYLOS, TIM), ROOT);
        assert_eq!(
            commands(&text),
            ["kill 4321", "rm '/var/tmp/lg/lg.lock'"],
            "{text}"
        );
    }

    #[test]
    fn a_path_with_a_space_and_a_quote_is_one_word_of_the_command() {
        let refusal = Refusal {
            lock: PathBuf::from("/tmp/a b/it's/lg.lock"),
            dir: PathBuf::from("/tmp/a b/it's"),
            unfit: two_names(None),
            owner: TIM,
            dir_owner: TIM,
        };
        let text = text_for(&refusal, TIM);
        assert_eq!(
            commands(&text),
            [r"rm '/tmp/a b/it'\''s/lg.lock'"],
            "{text}"
        );
    }

    #[test]
    fn the_error_of_a_refusal_has_its_kind_and_is_found_as_a_refusal() {
        let error = refusal(two_names(None), TIM, TIM).into_error();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(is_refusal(&error));
        assert!(
            error
                .to_string()
                .starts_with("lg refuses /var/tmp/lg/lg.lock: the file has 2 names"),
            "{error}"
        );
        assert!(!is_refusal(&io::Error::from(io::ErrorKind::InvalidData)));
    }
}
