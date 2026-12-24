//! One host that a run shows: where its samples come from, and its view.
//!
//! The status item and the matrix both use a [`LiveHost`]. Each one owns its
//! source and its [`View`], so a sample of one host cannot reach the view of a
//! different host. [`KernelInput`] and [`RemoteInput`] hold the rules that change
//! the view.

use std::fmt;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Instant;

#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::connection::SSH_PROGRAM;
use crate::connection::{Feed, Remote};
use crate::host::HostName;
use crate::interval::Interval;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use crate::reader::Reader;
use crate::sample::Reading;
use crate::text::Origin;
use crate::view::{KernelInput, RemoteInput, View};

/// The kernel of this host.
pub trait Kernel {
    /// The reason that a read failed.
    type Error: fmt::Display;

    /// Reads the kernel one time.
    ///
    /// # Errors
    ///
    /// Returns the reason when the read fails.
    fn read(&self) -> Result<Reading, Self::Error>;

    /// The short name of this host.
    fn host_name(&self) -> &HostName;
}

/// Where the samples of a host come from.
#[derive(Debug)]
enum Source<K> {
    /// The kernel of this host.
    Kernel {
        /// The reader of the kernel.
        kernel: K,
        /// The rules that turn each reading into a sample.
        input: KernelInput,
    },
    /// A second host, through one `ssh` connection at a time.
    Remote {
        /// The connection that starts again after each end.
        feed: Feed,
        /// The rules that apply each event, and name the host.
        input: RemoteInput,
    },
}

/// One host that a run shows, with its samples and its last error.
///
/// The samples stay across a failure and across a new connection. A drop stops
/// the connection of a second host.
#[derive(Debug)]
pub struct LiveHost<K> {
    source: Source<K>,
    view: View,
}

impl<K: Kernel> LiveHost<K> {
    /// This host, whose view holds `capacity` samples.
    #[must_use]
    pub fn local(kernel: K, capacity: NonZeroUsize) -> LiveHost<K> {
        LiveHost {
            source: Source::Kernel {
                kernel,
                input: KernelInput::new(),
            },
            view: View::new(capacity),
        }
    }

    /// The second host `remote`, whose view holds `capacity` samples. `program`
    /// starts each connection, and the first update starts the first one.
    #[must_use]
    pub fn remote(
        program: impl Into<PathBuf>,
        remote: Remote,
        interval: Interval,
        capacity: NonZeroUsize,
    ) -> LiveHost<K> {
        LiveHost {
            source: Source::Remote {
                input: RemoteInput::new(remote.destination.as_str().to_owned(), remote.naming),
                feed: Feed::new(program, remote, interval),
            },
            view: View::new(capacity),
        }
    }

    /// Gets what the host gave since the last update, and applies it to the view.
    ///
    /// This host gives one read of the kernel. A second host gives each event of
    /// its connection, and a connection that is due at the time `now` starts.
    pub fn update(&mut self, now: Instant) {
        match &mut self.source {
            Source::Kernel { kernel, input } => input.apply(kernel.read(), &mut self.view),
            Source::Remote { feed, input } => {
                for event in feed.poll(now) {
                    input.apply(event, &mut self.view);
                }
            }
        }
    }

    /// The samples and the last error of the host.
    #[must_use]
    pub fn view(&self) -> &View {
        &self.view
    }

    /// The host that the values come from, with the name that the charts show.
    #[must_use]
    pub fn origin(&self) -> Origin<'_> {
        match &self.source {
            Source::Kernel { kernel, .. } => Origin {
                host: kernel.host_name().as_str(),
                destination: None,
            },
            Source::Remote { input, .. } => input.origin(),
        }
    }

    /// Stops the connection of a second host. This host has nothing to stop.
    pub fn stop(&mut self) {
        if let Source::Remote { feed, .. } = &mut self.source {
            feed.stop();
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl LiveHost<Reader> {
    /// The second host `remote` through `ssh`, or this host when `remote` is
    /// `None`. The view holds `capacity` samples.
    #[must_use]
    pub fn open(
        remote: Option<Remote>,
        interval: Interval,
        capacity: NonZeroUsize,
    ) -> LiveHost<Reader> {
        match remote {
            Some(remote) => LiveHost::remote(SSH_PROGRAM, remote, interval, capacity),
            None => LiveHost::local(Reader::new(), capacity),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::Ticks;
    use crate::load::Load;
    use crate::sample::Sample;
    use std::cell::RefCell;
    use std::num::NonZeroU32;

    /// The number of samples that the views of the tests hold.
    const CAPACITY: NonZeroUsize = NonZeroUsize::MIN.saturating_add(3);

    /// A kernel whose reads obey a script. The last read is the next one.
    struct Script {
        name: HostName,
        reads: RefCell<Vec<Result<Reading, &'static str>>>,
    }

    impl Kernel for Script {
        type Error = &'static str;

        fn read(&self) -> Result<Reading, &'static str> {
            self.reads.borrow_mut().pop().expect("the script has it")
        }

        fn host_name(&self) -> &HostName {
            &self.name
        }
    }

    fn reading(user: u32, idle: u32) -> Reading {
        Reading {
            ticks: Ticks {
                user,
                idle,
                ..Ticks::default()
            },
            pressure_level: 1,
            free_percent: 60,
            load: Load::new(0.5, NonZeroU32::MIN).unwrap(),
        }
    }

    #[test]
    fn each_update_of_this_host_applies_one_read_of_the_kernel() {
        let mut host = LiveHost::local(
            Script {
                name: HostName::from_raw(b"studio.local"),
                reads: RefCell::new(vec![
                    Err("cannot read x: y"),
                    Ok(reading(30, 70)),
                    Ok(reading(0, 0)),
                ]),
            },
            CAPACITY,
        );
        let now = Instant::now();
        host.update(now);
        assert!(host.view().history().is_empty());
        host.update(now);
        let sample = Sample::between(&reading(0, 0), &reading(30, 70));
        assert_eq!(host.view().history().newest(), Some(sample));
        assert_eq!(host.view().error(), None);
        host.update(now);
        assert_eq!(host.view().error(), Some("cannot read x: y"));
        assert_eq!(host.view().history().len(), 1);
        let origin = host.origin();
        assert_eq!((origin.host, origin.destination), ("studio", None));
    }
}
