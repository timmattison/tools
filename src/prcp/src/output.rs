//! The macros that write to the terminal and never stop the run.
//!
//! `println!` and `eprintln!` panic when the write fails. A closed terminal
//! makes each write fail, and a run that its parent protects from the hangup
//! must still complete the copy and the move. So these macros ignore the
//! result of the write. The crate root denies the lints `clippy::print_stdout`
//! and `clippy::print_stderr`, so the panicking macros do not come back.

/// Write one line to standard output. A failed write has no effect.
macro_rules! out_line {
    ($($argument:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($argument)*);
    }};
}

/// Write one line to standard error. A failed write has no effect.
macro_rules! err_line {
    ($($argument:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($argument)*);
    }};
}

/// Write to standard error with no end of line, for a question. A failed write
/// has no effect.
macro_rules! err_text {
    ($($argument:tt)*) => {{
        use std::io::Write as _;
        let _ = write!(std::io::stderr(), $($argument)*);
    }};
}

pub(crate) use {err_line, err_text, out_line};
