//! Mutation test of the clippy ban on a direct registration of a signal.
//!
//! `clippy.toml` bans the functions of `signal-hook` and of `tokio` that
//! register a signal. It also bans `stopsignals::iterator`, because a call site
//! that starts its own thread after the registration is a copy of
//! `read_in_thread` with the wrong order. A site that needs a banned call, for
//! example to read a signal that is not a stop signal, states its exemption.
//! This test builds a small workspace on disk, runs the real clippy on it, and
//! checks which files the ban reports. The module [`support`] holds the code
//! that does this.
//!
//! One module file calls each banned function by its full path. More files hold
//! the other syntactic forms: an import, an alias, a function that is a value,
//! and the type alias `Signals`. Two files are the negative half: an exempt call
//! and a clean file.
//!
//! The fixture holds stand-in crates that are named `signal-hook`, `tokio` and
//! `stopsignals`. Clippy matches a banned path by the name of the crate and the
//! path of the item, so the stand-ins are enough. Each `#[expect]` in the
//! workspace proves that the path is also the path of the real crate, because
//! clippy refuses an expectation that nothing fulfills.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use crate::support::{expected_bans, Form, Package, METHODS_LINT};

/// The stand-in crates, with each banned function at its real path.
const PACKAGES: &[Package] = &[
    Package {
        directory: "signal-hook",
        name: "signal-hook",
        dependency: "signal-hook",
        source: r"
pub mod iterator {
    pub struct SignalsInfo<E>(pub E);
    pub type Signals = SignalsInfo<()>;
    impl<E: Default> SignalsInfo<E> {
        pub fn new(_signals: [i32; 1]) -> Result<Self, String> {
            Ok(Self(E::default()))
        }
    }
}
pub mod flag {
    pub fn register(_signal: i32) {}
    pub fn register_usize(_signal: i32) {}
    pub fn register_conditional_shutdown(_signal: i32) {}
    pub fn register_conditional_default(_signal: i32) {}
}
",
    },
    Package {
        directory: "tokio",
        name: "tokio",
        dependency: "tokio",
        source: r"
pub mod signal {
    pub async fn ctrl_c() {}
    pub mod unix {
        pub fn signal(_kind: i32) {}
    }
}
",
    },
    Package {
        directory: "stopsignals",
        name: "stopsignals",
        dependency: "stopsignals",
        source: r"
pub fn iterator() {}
",
    },
];

/// Each module file of the fixture, the lint that the ban must raise on it, and
/// its source. A `None` lint means that the file must raise nothing.
const FORMS: &[Form] = &[
    (
        "signals_info.rs",
        Some(METHODS_LINT),
        "pub fn a() {\n    let _ = signal_hook::iterator::SignalsInfo::<()>::new([1]);\n}\n",
    ),
    (
        "signals_alias_of_the_crate.rs",
        Some(METHODS_LINT),
        "use signal_hook::iterator::Signals;\n\npub fn b() {\n    let _ = Signals::new([1]);\n}\n",
    ),
    (
        "flag_register.rs",
        Some(METHODS_LINT),
        "pub fn c() {\n    signal_hook::flag::register(1);\n}\n",
    ),
    (
        "flag_register_usize.rs",
        Some(METHODS_LINT),
        "pub fn d() {\n    signal_hook::flag::register_usize(1);\n}\n",
    ),
    (
        "flag_register_conditional_shutdown.rs",
        Some(METHODS_LINT),
        "pub fn e() {\n    signal_hook::flag::register_conditional_shutdown(1);\n}\n",
    ),
    (
        "flag_register_conditional_default.rs",
        Some(METHODS_LINT),
        "pub fn f() {\n    signal_hook::flag::register_conditional_default(1);\n}\n",
    ),
    (
        "tokio_ctrl_c.rs",
        Some(METHODS_LINT),
        "pub async fn g() {\n    tokio::signal::ctrl_c().await;\n}\n",
    ),
    (
        "tokio_unix_signal.rs",
        Some(METHODS_LINT),
        "pub fn h() {\n    tokio::signal::unix::signal(1);\n}\n",
    ),
    (
        "stopsignals_iterator.rs",
        Some(METHODS_LINT),
        "pub fn n() {\n    stopsignals::iterator();\n}\n",
    ),
    (
        "imported.rs",
        Some(METHODS_LINT),
        "use signal_hook::flag::register;\n\npub fn i() {\n    register(1);\n}\n",
    ),
    (
        "aliased.rs",
        Some(METHODS_LINT),
        "use tokio::signal::unix::signal as listen;\n\npub fn j() {\n    listen(1);\n}\n",
    ),
    (
        "as_a_value.rs",
        Some(METHODS_LINT),
        "pub fn k() {\n    [1].into_iter().for_each(signal_hook::flag::register);\n}\n",
    ),
    (
        "exempt.rs",
        None,
        "#[expect(clippy::disallowed_methods, reason = \"the fixture of an exemption\")]\npub fn l() {\n    signal_hook::flag::register(28);\n}\n",
    ),
    ("clean.rs", None, "pub fn m() -> u32 {\n    7\n}\n"),
];

/// Runs clippy on the fixture one time for all of the tests.
fn ban_diagnostics() -> &'static BTreeSet<(String, String)> {
    static RESULT: OnceLock<BTreeSet<(String, String)>> = OnceLock::new();
    RESULT.get_or_init(|| crate::support::run_clippy(PACKAGES, FORMS))
}

#[test]
fn clippy_bans_each_function_that_registers_a_signal_in_each_syntactic_form() {
    let found = ban_diagnostics();
    let expected = expected_bans(FORMS);
    let missed: BTreeSet<_> = expected.difference(found).collect();
    assert!(missed.is_empty(), "the ban missed {missed:#?}");
}

/// The exempt file and the clean file raise nothing.
#[test]
fn clippy_raises_no_ban_diagnostic_on_a_different_file() {
    let expected = expected_bans(FORMS);
    let stray: BTreeSet<_> = ban_diagnostics().difference(&expected).collect();
    assert!(stray.is_empty(), "the ban flagged {stray:#?}");
}
