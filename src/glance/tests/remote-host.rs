#![deny(unsafe_code)]
//! The check of a real second host through `ssh`, a Mac or a Linux host.
//!
//! No hook and no CI job runs this test, and the repository holds no host
//! name. Run it by hand, with the SSH destination and the path of `glance` on
//! that host:
//!
//! ```text
//! GLANCE_REMOTE_DESTINATION=<destination> \
//! GLANCE_REMOTE_BINARY='~/glance-branch/bin/glance' \
//!   cargo test -p glance --test remote-host -- --ignored --nocapture
//! ```
//!
//! The test prints each sample with `<host>` in place of the host name, so its
//! output can go into an issue comment as it is.

use glance::connection::{Connection, Destination, Event, RemoteBinary, SSH_PROGRAM};
use glance::host::{HostName, UNKNOWN_HOST};
use glance::interval::Interval;
use glance::text::sample_json;
use std::path::Path;
use std::time::Duration;

/// The variable that holds the SSH destination of the host.
const DESTINATION_VARIABLE: &str = "GLANCE_REMOTE_DESTINATION";

/// The variable that holds the path of `glance` on the host.
const BINARY_VARIABLE: &str = "GLANCE_REMOTE_BINARY";

/// The number of samples that the test expects.
const SAMPLES: usize = 3;

/// The longest wait for one event. The first one includes the SSH handshake.
const EVENT_WAIT: Duration = Duration::from_secs(30);

/// The name that the printed lines show in place of the host name.
const HIDDEN_HOST: &str = "<host>";

/// The value of the variable `name`, or a panic that tells what to set.
fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!(
            "{name} is not set. Set {DESTINATION_VARIABLE} to the SSH destination of the host \
             and {BINARY_VARIABLE} to the path of glance there, then run the test again."
        )
    })
}

#[test]
#[ignore = "needs a real host through ssh: set GLANCE_REMOTE_DESTINATION and GLANCE_REMOTE_BINARY"]
fn a_real_host_gives_three_samples() {
    let destination: Destination = required(DESTINATION_VARIABLE)
        .parse()
        .expect("the destination is valid");
    let binary: RemoteBinary = required(BINARY_VARIABLE)
        .parse()
        .expect("the remote binary is valid");
    let connection = Connection::start(
        Path::new(SSH_PROGRAM),
        &destination,
        Interval::DEFAULT,
        &binary,
    )
    .expect("ssh starts");
    let hidden = HostName::from_raw(HIDDEN_HOST.as_bytes());
    let mut samples = 0;
    while samples < SAMPLES {
        match connection.receiver().recv_timeout(EVENT_WAIT) {
            Ok(Event::Sample { host, sample }) => {
                assert_ne!(host.as_str(), UNKNOWN_HOST, "the host has no name");
                println!("{}", sample_json(&hidden, &sample));
                samples += 1;
            }
            Ok(Event::ReadError { reason, .. }) => {
                panic!("the host gave an error line: {reason}");
            }
            Ok(Event::Ended { reason }) => panic!("the connection ended: {reason}"),
            Err(error) => panic!("no event within {EVENT_WAIT:?}: {error}"),
        }
    }
}
