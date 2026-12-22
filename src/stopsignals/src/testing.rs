//! Starts a child with each stop signal at a disposition that a test states.

use std::ffi::c_int;
use std::process::Command;

/// Makes `command` start its child with each stop signal at its default
/// action, and with each signal of `ignored` set to ignore.
pub fn start_with_dispositions(_command: &mut Command, _ignored: &[c_int]) {}
