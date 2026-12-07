//! `lg` — the load generator.
//!
//! One daemon runs the CPU load of the whole machine. A caller asks for a
//! number of busy threads, and the daemon runs the max of all requests, not
//! their sum. Thus parallel agents do not overload the machine.
//!
//! The library is empty on a platform that is not unix.

#![cfg(unix)]

pub mod app;
pub mod cli;
pub mod client;
pub mod daemon;
pub mod exit_code;
pub mod ids;
pub mod load;
pub mod place;
pub mod process;
pub mod protocol;
pub mod refusal;
pub mod registry;
pub mod render;
#[cfg(test)]
mod test_support;
pub mod user;
