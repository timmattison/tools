//! The hosts that one run shows, from the flags of the command line.
//!
//! The rules here are the rules about more than one flag that clap cannot state
//! with a message of their own. Each message about the number of the hosts tells
//! the limit, and each message tells what to do.

use std::fmt;

use crate::connection::{Destination, Remote};
use crate::matrix::{BandCountError, Bands, MAX_BANDS};

/// The flags that select the hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// Whether the run has `--matrix`.
    pub matrix: bool,
    /// Whether the run has `--local`.
    pub local: bool,
    /// Whether the run has `--wide`.
    pub wide: bool,
    /// One second host for each `--host`, in the order of the command line.
    pub remotes: Vec<Remote>,
}

/// The reason that the flags select no hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionError {
    /// `--local` has no `--matrix` or no `--host` beside it, and the run has no
    /// `--wide`.
    LocalAlone,
    /// `--local` has no `--host` beside it, and the run has `--wide`, which
    /// shows this host already.
    WideWithLocal,
    /// `--wide` has no `--matrix` beside it.
    WideWithoutMatrix,
    /// The flags select more than one host, and the run has `--wide`.
    WideWithMany {
        /// The number of hosts that the flags select.
        count: usize,
    },
    /// `--host` occurs more than one time, and the run has no `--matrix`.
    ManyWithoutMatrix,
    /// One destination occurs more than one time.
    Repeated {
        /// The destination, as the user typed it.
        destination: Destination,
    },
    /// The matrix has fewer bands than the flags select hosts.
    TooMany(BandCountError),
}

impl fmt::Display for SelectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelectionError::LocalAlone => write!(
                f,
                "--local needs --matrix and --host, because it adds this host to the hosts of \
                 --host. The matrix shows from 1 to {MAX_BANDS} hosts. Give both flags, or \
                 remove --local"
            ),
            SelectionError::WideWithLocal => write!(
                f,
                "--local adds this host to the hosts of --host, and --wide shows one host. With \
                 no --host, --wide shows this host. Remove --local"
            ),
            SelectionError::WideWithoutMatrix => write!(
                f,
                "--wide needs --matrix, because it changes the picture of the LED matrix. Give \
                 --matrix <ADDRESS>, or remove --wide"
            ),
            SelectionError::WideWithMany { count } => write!(
                f,
                "--wide shows one host, and the flags select {count}. Each --host counts as one \
                 host, and --local counts as one host. Remove --wide, or remove the other hosts"
            ),
            SelectionError::ManyWithoutMatrix => write!(
                f,
                "--host can occur more than one time only with --matrix, which shows from 1 to \
                 {MAX_BANDS} hosts. Run glance one time for each host, or give --matrix <ADDRESS>"
            ),
            SelectionError::Repeated { destination } => write!(
                f,
                "--host {destination} occurs more than one time. The matrix shows from 1 to \
                 {MAX_BANDS} hosts, and each one is a different host. Give each destination one \
                 time"
            ),
            SelectionError::TooMany(error) => write!(
                f,
                "{error}. Each --host counts as one host, and --local counts as one host. \
                 Remove {} of them",
                error.count.saturating_sub(MAX_BANDS)
            ),
        }
    }
}

impl std::error::Error for SelectionError {}

impl Selection {
    /// Gives the hosts that the run shows, from the top band. `None` is this
    /// host. With `--wide`, the one host has a [wide](Bands::wide) band.
    ///
    /// # Errors
    ///
    /// Returns an error when the flags do not go together, when a destination
    /// occurs more than one time, when there are more than [`MAX_BANDS`] hosts, or
    /// when there is more than one host with `--wide`.
    pub fn hosts(self) -> Result<Bands<Option<Remote>>, SelectionError> {
        // Before the rules of `--local`, because `--wide` needs `--matrix` in
        // each case.
        if self.wide && !self.matrix {
            return Err(SelectionError::WideWithoutMatrix);
        }
        if self.local && (!self.matrix || self.remotes.is_empty()) {
            return Err(if self.wide {
                SelectionError::WideWithLocal
            } else {
                SelectionError::LocalAlone
            });
        }
        if !self.matrix && self.remotes.len() > 1 {
            return Err(SelectionError::ManyWithoutMatrix);
        }
        // Before the number of the hosts, because the removal of the repeats can
        // make the number correct.
        let mut seen: Vec<&Destination> = Vec::new();
        for Remote { destination, .. } in &self.remotes {
            if seen.contains(&destination) {
                return Err(SelectionError::Repeated {
                    destination: destination.clone(),
                });
            }
            seen.push(destination);
        }
        let this_host = (self.local || self.remotes.is_empty()).then_some(None);
        let hosts: Vec<_> = this_host
            .into_iter()
            .chain(self.remotes.into_iter().map(Some))
            .collect();
        if self.wide {
            return match <[_; 1]>::try_from(hosts) {
                Ok([host]) => Ok(Bands::wide(host)),
                Err(hosts) => Err(SelectionError::WideWithMany { count: hosts.len() }),
            };
        }
        Bands::new(hosts).map_err(SelectionError::TooMany)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{HostNaming, RemoteBinary};

    fn remote(destination: &str) -> Remote {
        Remote {
            destination: destination.parse().unwrap(),
            remote_binary: RemoteBinary::default(),
            naming: HostNaming::Destination,
        }
    }

    /// The names of the hosts that the flags select, from the top band. The name
    /// of this host is `(this host)`.
    fn names(matrix: bool, local: bool, hosts: &[&str]) -> Result<Vec<String>, SelectionError> {
        let selection = Selection {
            matrix,
            local,
            wide: false,
            remotes: hosts.iter().map(|host| remote(host)).collect(),
        };
        let name = |host: &Option<Remote>| {
            host.as_ref().map_or("(this host)".to_owned(), |remote| {
                remote.destination.to_string()
            })
        };
        Ok(selection.hosts()?.iter().map(name).collect())
    }

    #[test]
    fn this_host_is_the_top_band_and_each_host_comes_below_in_its_order() {
        let cases: [(bool, &[&str], &[&str]); 6] = [
            (false, &[], &["(this host)"]),
            (false, &["b"], &["b"]),
            (false, &["b", "a"], &["b", "a"]),
            (false, &["c", "a", "b"], &["c", "a", "b"]),
            (true, &["b"], &["(this host)", "b"]),
            (true, &["b", "a"], &["(this host)", "b", "a"]),
        ];
        for (local, hosts, expected) in cases {
            let names = names(true, local, hosts).unwrap();
            assert_eq!(names, expected, "--local {local}, {hosts:?}");
        }
    }

    #[test]
    fn a_run_with_no_matrix_shows_this_host_or_one_other_host() {
        assert_eq!(names(false, false, &[]).unwrap(), ["(this host)"]);
        assert_eq!(names(false, false, &["b"]).unwrap(), ["b"]);
    }

    #[test]
    fn a_host_keeps_its_binary_and_its_naming() {
        let studio = Remote {
            destination: "tim@studio".parse().unwrap(),
            remote_binary: "/opt/glance".parse().unwrap(),
            naming: HostNaming::Reported,
        };
        let selection = Selection {
            matrix: true,
            local: true,
            wide: false,
            remotes: vec![studio.clone()],
        };
        let expected = Bands::new(vec![None, Some(studio)]).unwrap();
        assert_eq!(selection.hosts(), Ok(expected));
    }

    #[test]
    fn a_selection_that_a_matrix_cannot_show_is_refused() {
        let too_many = |count| SelectionError::TooMany(BandCountError { count });
        let repeated = |destination: &str| SelectionError::Repeated {
            destination: destination.parse().unwrap(),
        };
        let cases: [(bool, bool, &[&str], SelectionError); 10] = [
            (true, false, &["a", "b", "c", "d"], too_many(4)),
            (true, true, &["a", "b", "c"], too_many(4)),
            (true, true, &["a", "b", "c", "d"], too_many(5)),
            (true, false, &["a", "a"], repeated("a")),
            // With one `b`, the matrix can show these hosts.
            (true, false, &["a", "b", "c", "b"], repeated("b")),
            (true, true, &[], SelectionError::LocalAlone),
            (false, true, &["a"], SelectionError::LocalAlone),
            (false, true, &[], SelectionError::LocalAlone),
            (false, false, &["a", "b"], SelectionError::ManyWithoutMatrix),
            (false, false, &["a", "a"], SelectionError::ManyWithoutMatrix),
        ];
        for (matrix, local, hosts, expected) in cases {
            let refused = names(matrix, local, hosts);
            assert_eq!(refused, Err(expected), "{matrix} {local} {hosts:?}");
        }
    }

    /// The hosts that the flags select with `--wide`.
    fn wide(
        matrix: bool,
        local: bool,
        hosts: &[&str],
    ) -> Result<Bands<Option<Remote>>, SelectionError> {
        let selection = Selection {
            matrix,
            local,
            wide: true,
            remotes: hosts.iter().map(|host| remote(host)).collect(),
        };
        selection.hosts()
    }

    #[test]
    fn wide_selects_one_wide_band_of_this_host_or_of_one_other_host() {
        assert_eq!(wide(true, false, &[]), Ok(Bands::wide(None)));
        let other = Bands::wide(Some(remote("b")));
        assert_eq!(wide(true, false, &["b"]), Ok(other));
    }

    #[test]
    fn wide_with_more_than_one_host_or_with_no_matrix_is_refused() {
        let many = |count| SelectionError::WideWithMany { count };
        let repeated = SelectionError::Repeated {
            destination: "a".parse().unwrap(),
        };
        let cases: [(bool, bool, &[&str], SelectionError); 8] = [
            (true, false, &["a", "b"], many(2)),
            (true, true, &["a"], many(2)),
            // The limit of `--wide` is lower than the limit of the matrix.
            (true, true, &["a", "b", "c"], many(4)),
            // With one `a`, the matrix can show this host.
            (true, false, &["a", "a"], repeated),
            (false, true, &[], SelectionError::WideWithoutMatrix),
            (false, true, &["a"], SelectionError::WideWithoutMatrix),
            (false, false, &[], SelectionError::WideWithoutMatrix),
            (false, false, &["a"], SelectionError::WideWithoutMatrix),
        ];
        for (matrix, local, hosts, expected) in cases {
            let refused = wide(matrix, local, hosts);
            assert_eq!(refused, Err(expected), "{matrix} {local} {hosts:?}");
        }
    }

    /// `--host` is no next step here, because it selects a second host, and
    /// `--wide` shows one host.
    #[test]
    fn wide_with_local_and_no_host_says_to_remove_only_local() {
        let message = wide(true, true, &[])
            .map_or_else(|error| error.to_string(), |hosts| format!("{hosts:?}"));
        assert!(message.ends_with("Remove --local"), "{message}");
        assert!(!message.contains("Give both flags"), "{message}");
        assert_eq!(wide(true, false, &[]), Ok(Bands::wide(None)));
    }

    #[test]
    fn each_refusal_of_wide_tells_the_problem_and_the_next_step() {
        let many = SelectionError::WideWithMany { count: 3 }.to_string();
        assert!(many.starts_with("--wide shows one host"), "{many}");
        assert!(many.contains("the flags select 3"), "{many}");
        assert!(
            many.ends_with("Remove --wide, or remove the other hosts"),
            "{many}"
        );
        let alone = SelectionError::WideWithoutMatrix.to_string();
        assert!(alone.starts_with("--wide needs --matrix"), "{alone}");
        assert!(
            alone.ends_with("Give --matrix <ADDRESS>, or remove --wide"),
            "{alone}"
        );
    }

    /// Each refusal tells the limit of the matrix and what to do.
    #[test]
    fn each_refusal_of_a_selection_tells_the_limit_and_the_next_step() {
        let cases: [(bool, bool, &[&str], &str, &str); 6] = [
            (
                true,
                false,
                &["a", "b", "c", "d"],
                "4 is not in that range",
                "Remove 1 of them",
            ),
            (
                true,
                true,
                &["a", "b", "c", "d"],
                "--local counts as one host",
                "Remove 2 of them",
            ),
            (
                true,
                false,
                &["tim@m1", "tim@m1"],
                "--host tim@m1 occurs more than one time",
                "Give each destination one time",
            ),
            (
                true,
                true,
                &[],
                "--local needs --matrix and --host",
                "remove --local",
            ),
            (
                false,
                true,
                &["a"],
                "--local needs --matrix and --host",
                "remove --local",
            ),
            (
                false,
                false,
                &["a", "b"],
                "--host can occur more than one time only with --matrix",
                "Run glance one time for each host",
            ),
        ];
        for (matrix, local, hosts, problem, step) in cases {
            let message = names(matrix, local, hosts)
                .map_or_else(|error| error.to_string(), |names| names.join(" "));
            for words in [problem, step, "from 1 to 3 hosts"] {
                assert!(message.contains(words), "{words:?}: {message:?}");
            }
        }
    }
}
