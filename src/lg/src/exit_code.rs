//! The exit codes of lg.
//!
//! A script reads the exit code, not the text, so each code has one name and
//! one meaning. `--help` lists them from [`help_section`], which builds its
//! text from these constants, so the numbers in the help never differ from the
//! numbers that lg returns.

/// Success. For a request: the load is now exactly the count of this request.
pub const SUCCESS: u8 = 0;

/// An error. lg changed nothing.
pub const ERROR: u8 = 1;

/// A usage error. clap returns it for a command line that it cannot parse.
pub const USAGE: u8 = 2;

/// lg kept the request, but the load is higher, because a different request
/// asks for more.
pub const LOAD_IS_HIGHER: u8 = 3;

/// The heading of the section of `--help` that lists the exit codes.
const HELP_HEADING: &str = "Exit codes:";

/// Each exit code and its meaning, in the order that `--help` lists them.
const MEANINGS: [(u8, &str); 4] = [
    (
        SUCCESS,
        "success. For a request: the load is now the count of this request",
    ),
    (ERROR, "an error. lg changed nothing"),
    (USAGE, "a usage error"),
    (
        LOAD_IS_HIGHER,
        "lg kept the request, but a different request asks for more load",
    ),
];

/// Gives the exit code of a request. `load` is the count that runs now, and
/// `cores` is the count of the request. The code is [`LOAD_IS_HIGHER`] when
/// the load is above the count of the request, and [`SUCCESS`] when it is not.
#[must_use]
pub fn for_request(load: u32, cores: u32) -> u8 {
    if load > cores {
        LOAD_IS_HIGHER
    } else {
        SUCCESS
    }
}

/// Gives the section of `--help` that lists the exit codes: a heading, then
/// one line for each code with its number and its meaning.
#[must_use]
pub fn help_section() -> String {
    MEANINGS
        .iter()
        .fold(HELP_HEADING.to_owned(), |mut section, (code, meaning)| {
            section.push_str(&format!("\n  {code}  {meaning}"));
            section
        })
}

#[cfg(test)]
mod tests {
    use super::{for_request, help_section, LOAD_IS_HIGHER, SUCCESS};

    #[test]
    fn a_request_succeeds_when_the_load_is_not_above_its_count() {
        assert_eq!(for_request(2, 2), SUCCESS);
        assert_eq!(for_request(1, 2), SUCCESS);
    }

    #[test]
    fn a_request_gives_load_is_higher_when_the_load_is_above_its_count() {
        assert_eq!(for_request(2, 1), LOAD_IS_HIGHER);
    }

    #[test]
    fn the_help_section_lists_each_code_with_its_meaning() {
        assert_eq!(
            help_section(),
            "Exit codes:\n\
             \x20 0  success. For a request: the load is now the count of this request\n\
             \x20 1  an error. lg changed nothing\n\
             \x20 2  a usage error\n\
             \x20 3  lg kept the request, but a different request asks for more load"
        );
    }
}
