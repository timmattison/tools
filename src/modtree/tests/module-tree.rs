//! `holds_test` follows each `mod` item of a target, and finds each form of a
//! test. `files` follows the same items, and gives each file.
//!
//! Each case writes its own tree into its own temporary directory.

use std::fs;

use modtree::{files, holds_test, Error};
use tempfile::TempDir;

/// The body of a file with one test.
const TEST: &str = "#[test]\nfn works() {}\n";

/// Writes `files` below a new directory.
fn tree(files: &[(&str, &str)]) -> TempDir {
    let temp = TempDir::new().expect("a temporary directory is created");
    for (path, content) in files {
        let path = temp.path().join(path);
        fs::create_dir_all(path.parent().expect("the file has a parent"))
            .expect("the directory of the file is created");
        fs::write(path, content).expect("the file is written");
    }
    temp
}

/// Writes `files` below a new directory, and asks if its `main.rs` holds a test.
fn ask(files: &[(&str, &str)]) -> Result<bool, Error> {
    holds_test(&tree(files).path().join("main.rs"))
}

/// Writes `content` below a new directory, and gives the files of the module
/// tree of its `main.rs`, relative to that directory and sorted as text.
fn reached(content: &[(&str, &str)]) -> Vec<String> {
    let temp = tree(content);
    let root = temp.path().canonicalize().expect("the directory is there");
    let mut reached: Vec<String> = files(&root.join("main.rs"))
        .expect("the tree is complete")
        .iter()
        .map(|file| {
            file.strip_prefix(&root)
                .unwrap_or_else(|_| panic!("{} is not below {}", file.display(), root.display()))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    reached.sort();
    reached
}

/// Asserts that the tree `files` holds a test.
fn assert_test(case: &str, files: &[(&str, &str)]) {
    assert!(
        ask(files).unwrap_or_else(|error| panic!("{case}: {error}")),
        "{case}: the test was not found"
    );
}

/// Asserts that the tree `files` holds no test.
fn assert_no_test(case: &str, files: &[(&str, &str)]) {
    assert!(
        !ask(files).unwrap_or_else(|error| panic!("{case}: {error}")),
        "{case}: the tree holds no test"
    );
}

#[test]
fn each_form_of_a_test_in_the_root_file_is_a_test() {
    for source in [
        TEST,
        "#!/usr/bin/env run-cargo-script\n#[test] fn works() {}",
        "#[cfg(test)] mod tests { #[test] fn works() {} }",
        "#[tokio::test] async fn works() {}",
        "#[tokio::test(flavor = \"current_thread\")] async fn works() {}",
        "#[test_case::test_case(1)] fn works(_: u8) {}",
        "#[rstest] fn works() {}",
        "#[wasm_bindgen_test] fn works() {}",
        "#[gtest] fn works() {}",
        "#[test_strategy::proptest] fn works(_: u8) {}",
        "#[cfg_attr(not(miri), test)] fn works() {}",
        "proptest! { #[test] fn works(_ in 0..1) {} }",
        "macro_rules! make { ($n:ident) => { #[test] fn $n() {} } }",
    ] {
        assert_test(source, &[("main.rs", source)]);
    }
}

#[test]
fn text_that_only_names_a_test_is_not_a_test() {
    for source in [
        "fn main() {}",
        "// #[test]\nfn main() {}",
        "/// #[test]\nfn main() {}",
        "const TEXT: &str = \"#[test]\";",
        "#[cfg(test)] fn helper() {}",
        "#[cfg_attr(test, allow(dead_code))] fn helper() {}",
        "fn test() {}",
    ] {
        assert_no_test(source, &[("main.rs", source)]);
    }
}

#[test]
fn a_test_in_a_module_file_is_found_where_rustc_reads_the_module() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("a file beside the root", &[("main.rs", "mod a;"), ("a.rs", TEST)]),
        ("a mod.rs", &[("main.rs", "mod a;"), ("a/mod.rs", TEST)]),
        (
            "a child of a file",
            &[("main.rs", "mod a;"), ("a.rs", "pub(crate) mod b;"), ("a/b.rs", TEST)],
        ),
        (
            "a child of a mod.rs",
            &[("main.rs", "mod a;"), ("a/mod.rs", "mod b;"), ("a/b.rs", TEST)],
        ),
        (
            "a file in an inline module",
            &[("main.rs", "mod a { mod b; }"), ("a/b.rs", TEST)],
        ),
        (
            "a file in an inline module of a file",
            &[("main.rs", "mod a;"), ("a.rs", "mod b { mod c; }"), ("a/b/c.rs", TEST)],
        ),
        (
            "a path attribute",
            &[("main.rs", "#[path = \"other/x.rs\"] mod a;"), ("other/x.rs", TEST)],
        ),
        (
            "a path attribute in a file starts at the directory of the file",
            &[("main.rs", "mod a;"), ("a.rs", "#[path = \"x.rs\"] mod b;"), ("x.rs", TEST)],
        ),
        (
            "a child of a file that a path attribute names",
            &[
                ("main.rs", "#[path = \"other/x.rs\"] mod a;"),
                ("other/x.rs", "mod b;"),
                ("other/b.rs", TEST),
            ],
        ),
        (
            "a path attribute in an inline module of a file",
            &[
                ("main.rs", "mod a;"),
                ("a.rs", "mod b { #[path = \"x.rs\"] mod c; }"),
                ("a/b/x.rs", TEST),
            ],
        ),
        (
            "a path attribute on an inline module names its directory",
            &[("main.rs", "#[path = \"dir\"] mod a { mod b; }"), ("dir/b.rs", TEST)],
        ),
        (
            "a conditional path attribute",
            &[
                ("main.rs", "#[cfg_attr(unix, path = \"u.rs\")] #[cfg_attr(windows, path = \"w.rs\")] mod a;"),
                ("u.rs", ""),
                ("w.rs", TEST),
            ],
        ),
        (
            "a conditional path attribute on an inline module, with the test in its own directory",
            &[
                ("main.rs", "#[cfg_attr(windows, path = \"win\")] mod a { mod b; }"),
                ("win/b.rs", ""),
                ("a/b.rs", TEST),
            ],
        ),
        (
            "two conditional path attributes on an inline module",
            &[
                ("main.rs", "#[cfg_attr(unix, path = \"u\")] #[cfg_attr(windows, path = \"w\")] mod a { mod b; }"),
                ("u/b.rs", ""),
                ("w/b.rs", TEST),
            ],
        ),
        (
            "a path attribute in an inline module with a conditional path",
            &[
                ("main.rs", "#[cfg_attr(windows, path = \"win\")] mod a { #[path = \"x.rs\"] mod b; }"),
                ("win/x.rs", ""),
                ("a/x.rs", TEST),
            ],
        ),
        (
            "a mod item in a macro call",
            &[("main.rs", "cfg_if! { if #[cfg(unix)] { mod a; } }"), ("a.rs", TEST)],
        ),
        ("a raw identifier", &[("main.rs", "mod r#type;"), ("type.rs", TEST)]),
    ];
    for (case, files) in cases {
        assert_test(case, files);
    }
}

#[test]
fn a_module_that_a_macro_argument_names_counts_as_a_test() {
    // The walk does not expand a macro, thus it does not know the file.
    for source in [
        "macro_rules! mods { ($($m:ident),*) => { $(mod $m;)* } } mods!(a);",
        "macro_rules! m { ($p:literal) => { #[path = $p] mod b; } } m!(\"x.rs\");",
        "macro_rules! m { ($m:ident) => { mod $m { mod checks; } } } m!(a);",
    ] {
        assert_test(
            source,
            &[
                ("main.rs", source),
                ("a.rs", TEST),
                ("x.rs", TEST),
                ("a/checks.rs", TEST),
            ],
        );
    }
    assert_no_test("quote", &[("main.rs", "fn f() { quote! { mod #name; } }")]);
}

#[test]
fn a_file_that_no_mod_item_names_is_not_part_of_the_tree() {
    assert_no_test(
        "an orphan",
        &[("main.rs", "mod a;"), ("a.rs", ""), ("b.rs", TEST)],
    );
}

#[test]
fn a_cycle_of_path_attributes_ends() {
    assert_no_test(
        "a cycle",
        &[
            ("main.rs", "#[path = \"a.rs\"] mod a;"),
            ("a.rs", "#[path = \"a.rs\"] mod a;"),
        ],
    );
}

#[test]
fn a_file_that_does_not_parse_is_an_error_with_its_line() {
    let error = ask(&[("main.rs", "mod a;"), ("a.rs", "fn a() {}\nfn {\n}")])
        .expect_err("the file does not parse");
    let Error::Parse { path, line, .. } = &error else {
        panic!("a parse error, not {error:?}");
    };
    assert!(path.ends_with("a.rs"), "{error}");
    assert_eq!(*line, 2, "{error}");
}

#[test]
fn a_module_with_no_file_is_an_error() {
    let error = ask(&[("main.rs", "mod gone;")]).expect_err("no file holds the module");
    assert!(
        matches!(&error, Error::MissingModule { module, .. } if module == "gone"),
        "{error:?}"
    );
}

#[test]
fn a_module_with_no_file_in_a_macro_call_is_not_an_error() {
    // The tokens of a macro are text that the macro can write anywhere.
    assert_no_test("quote", &[("main.rs", "fn f() { quote! { mod gone; } }")]);
}

#[test]
fn a_root_file_that_is_not_there_is_an_error() {
    assert!(matches!(ask(&[]), Err(Error::Read { .. })));
}

#[test]
fn a_test_in_an_included_file_is_found() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        (
            "an included file",
            &[("main.rs", "include!(\"tests.rs\");"), ("tests.rs", TEST)],
        ),
        (
            "a module of an included file starts at the directory of that file",
            &[
                ("main.rs", "include!(\"sub/tests.rs\");"),
                ("sub/tests.rs", "mod b;"),
                ("sub/b.rs", TEST),
            ],
        ),
        (
            "a full path, braces, and a trailing comma",
            &[
                ("main.rs", "std::include! { \"tests.rs\", }"),
                ("tests.rs", TEST),
            ],
        ),
        (
            "a raw string literal",
            &[("main.rs", "include![r\"tests.rs\"];"), ("tests.rs", TEST)],
        ),
        (
            "a path starts at the directory of the file with the call",
            &[
                ("main.rs", "mod a;"),
                ("a/mod.rs", "include!(\"x.rs\");"),
                ("a/x.rs", TEST),
            ],
        ),
        (
            "a file that is a module too reads its modules in both directories",
            &[
                ("main.rs", "include!(\"a.rs\"); mod a;"),
                ("a.rs", "mod b;"),
                ("b.rs", TEST),
                ("a/b.rs", ""),
            ],
        ),
    ];
    for (case, files) in cases {
        assert_test(case, files);
    }
}

#[test]
fn an_included_file_with_no_known_name_counts_as_a_test() {
    // Nobody knows the file without a build.
    for source in [
        "include!(concat!(env!(\"OUT_DIR\"), \"/x.rs\"));",
        "macro_rules! m { ($file:literal) => { include!($file); } }",
    ] {
        assert_test(source, &[("main.rs", source)]);
    }
}

#[test]
fn an_included_file_can_hold_an_expression() {
    assert_no_test(
        "an expression",
        &[
            ("main.rs", "const T: [u8; 2] = include!(\"table.in\");"),
            ("table.in", "[1, 2]"),
        ],
    );
}

#[test]
fn an_included_file_that_has_no_tokens_is_an_error_with_its_line() {
    let error = ask(&[
        ("main.rs", "const T: &str = include!(\"table.in\");"),
        ("table.in", "[1,\n\"open]"),
    ])
    .expect_err("the file has no tokens");
    let Error::Parse { path, line, .. } = &error else {
        panic!("a parse error, not {error:?}");
    };
    assert!(path.ends_with("table.in"), "{error}");
    assert_eq!(*line, 2, "{error}");
}

#[test]
fn a_missing_included_file_is_an_error() {
    let error = ask(&[("main.rs", "include!(\"gone.rs\");")]).expect_err("no file is there");
    assert!(
        matches!(&error, Error::Read { path, .. } if path.ends_with("gone.rs")),
        "{error:?}"
    );
}

#[test]
fn a_missing_included_file_in_a_macro_call_is_not_an_error() {
    // The tokens of a macro are text that the macro can write anywhere.
    assert_no_test(
        "quote",
        &[("main.rs", "fn f() { quote! { include!(\"gone.rs\"); } }")],
    );
}

#[test]
fn a_file_that_is_included_as_data_is_not_part_of_the_tree() {
    for source in [
        "const T: &str = include_str!(\"tests.rs\");",
        "const T: &[u8] = include_bytes!(\"tests.rs\");",
    ] {
        assert_no_test(source, &[("main.rs", source), ("tests.rs", TEST)]);
    }
}

#[test]
fn a_cycle_of_included_files_ends() {
    assert_no_test(
        "a cycle",
        &[
            ("main.rs", "include!(\"a.rs\");"),
            ("a.rs", "include!(\"a.rs\");"),
        ],
    );
}

#[test]
fn the_files_of_a_tree_are_each_file_that_a_mod_item_or_an_include_reaches() {
    let found = reached(&[
        (
            "main.rs",
            "mod a; mod b; include!(\"c.in\"); #[path = \"b/../d-e.rs\"] mod d;",
        ),
        ("a.rs", "mod inner;"),
        ("a/inner.rs", ""),
        ("b/mod.rs", ""),
        ("c.in", ""),
        ("orphan.rs", ""),
        ("a/orphan.rs", ""),
        ("d-e.rs", ""),
    ]);
    assert_eq!(
        found,
        [
            "a.rs",
            "a/inner.rs",
            "b/mod.rs",
            "c.in",
            "d-e.rs",
            "main.rs"
        ]
    );
}

#[test]
fn a_test_does_not_stop_the_walk_that_gives_the_files() {
    let found = reached(&[
        ("main.rs", "#[test] fn works() {}\nmod a;"),
        ("a.rs", "macro_rules! m { ($name:ident) => { mod $name; } }\ninclude!(concat!(\"x\", \".rs\"));\nmod b;"),
        ("a/b.rs", TEST),
    ]);
    assert_eq!(found, ["a.rs", "a/b.rs", "main.rs"]);
}

#[test]
fn the_files_of_a_tree_with_a_missing_module_are_an_error() {
    let temp = tree(&[("main.rs", "#[test] fn works() {}\nmod gone;")]);
    let error = files(&temp.path().join("main.rs")).expect_err("no file holds the module");
    assert!(
        matches!(&error, Error::MissingModule { module, .. } if module == "gone"),
        "{error:?}"
    );
}
