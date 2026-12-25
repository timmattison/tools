//! Tests for the manifest of a plugin.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};

use super::*;

/// A manifest that obeys each rule.
fn valid() -> Value {
    json!({
        "name": "my-filter",
        "version": "1.0.0",
        "type": "filter",
        "description": "Does something cool to your recording",
        "entry": "./plugin.wasm",
    })
}

/// The text of the valid manifest with one field set to `value`.
fn with(field: &str, value: impl Into<Value>) -> String {
    let mut manifest = valid();
    manifest
        .as_object_mut()
        .unwrap()
        .insert(field.to_owned(), value.into());
    manifest.to_string()
}

/// Makes sure that `text` is refused, that the error names `field`, and that
/// the message holds `next_step`.
fn assert_refused(text: &str, field: &str, next_step: &str) {
    let error = Manifest::parse(text).expect_err(text);
    assert_eq!(error.field(), Some(field), "{text}: {error}");
    let message = error.to_string();
    assert!(message.contains(next_step), "{text}: {message}");
}

#[test]
fn a_valid_manifest_gives_its_fields() {
    let manifest = Manifest::parse(&valid().to_string()).unwrap();
    assert_eq!(manifest.name().as_str(), "my-filter");
    assert_eq!(manifest.name().to_string(), "my-filter");
    assert_eq!(manifest.version(), &semver::Version::new(1, 0, 0));
    assert_eq!(manifest.plugin_type(), PluginType::Filter);
    assert_eq!(
        manifest.description(),
        "Does something cool to your recording"
    );
}

#[test]
fn a_name_of_the_permitted_characters_is_valid() {
    let longest = "a".repeat(64);
    for name in ["a", "a1", "a-", "my-filter-2", longest.as_str()] {
        let manifest = Manifest::parse(&with("name", name)).expect(name);
        assert_eq!(manifest.name().as_str(), name);
    }
}

#[test]
fn a_name_that_breaks_the_rule_is_refused() {
    let too_long = "a".repeat(65);
    for name in [
        "",
        "1filter",
        "-filter",
        "My-filter",
        "myFilter",
        "my_filter",
        "my filter",
        "café",
        too_long.as_str(),
    ] {
        assert_refused(
            &with("name", name),
            "name",
            "Use 1 to 64 characters of `a-z`, `0-9`, and `-`, and start with a letter.",
        );
    }
}

#[test]
fn a_semver_version_is_valid() {
    for version in ["0.0.1", "12.3.4", "1.0.0-rc.1", "1.0.0+build.5"] {
        let manifest = Manifest::parse(&with("version", version)).expect(version);
        assert_eq!(manifest.version().to_string(), version);
    }
}

#[test]
fn a_version_that_is_not_semver_is_refused() {
    for version in ["", "1", "1.0", "v1.0.0", "1.0.0.0", "01.0.0"] {
        assert_refused(
            &with("version", version),
            "version",
            "Write a semver version, for example \"1.0.0\".",
        );
    }
}

#[test]
fn each_of_the_five_types_is_valid() {
    let cases = [
        ("filter", PluginType::Filter),
        ("in-place-filter", PluginType::InPlaceFilter),
        ("span-filter", PluginType::SpanFilter),
        ("analyzer", PluginType::Analyzer),
        ("renderer", PluginType::Renderer),
    ];
    for (name, expected) in cases {
        let manifest = Manifest::parse(&with("type", name)).expect(name);
        assert_eq!(manifest.plugin_type(), expected, "{name}");
        assert_eq!(expected.as_str(), name);
        assert_eq!(expected.to_string(), name);
    }
}

#[test]
fn a_type_that_is_not_known_is_refused_with_the_list_of_types() {
    for name in ["", "Filter", "span_filter", "exporter"] {
        assert_refused(
            &with("type", name),
            "type",
            "Use one of `filter`, `in-place-filter`, `span-filter`, `analyzer`, `renderer`.",
        );
    }
}

#[test]
fn a_description_of_one_line_comes_back_unchanged() {
    for description in ["x", "  padded  ", "日本語 🎉 café"] {
        let manifest = Manifest::parse(&with("description", description)).expect(description);
        assert_eq!(manifest.description(), description);
    }
}

#[test]
fn a_description_with_no_visible_character_is_refused() {
    for description in ["", " ", "\t \u{3000}", "\u{200b}", "\u{feff}", "\0"] {
        assert_refused(
            &with("description", description),
            "description",
            "Write one line that tells what the plugin does.",
        );
    }
}

#[test]
fn a_description_with_a_line_break_is_refused() {
    for line_break in [
        '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
    ] {
        for description in [
            format!("one{line_break}two"),
            format!("one{line_break}"),
            format!("{line_break}two"),
        ] {
            assert_refused(
                &with("description", description),
                "description",
                "Write the description on one line.",
            );
        }
    }
}

#[test]
fn a_description_with_a_control_character_is_refused() {
    for description in ["ok\u{1b}[2J", "a\0b", "a\ttab", "a\u{7f}", "\u{9b}2J"] {
        assert_refused(
            &with("description", description),
            "description",
            "Remove it.",
        );
    }
}

/// The text of the valid manifest with one field written as the raw JSON
/// `raw`. A `raw` text can hold a value that [`Value`] cannot hold.
fn with_raw(field: &str, raw: &str) -> String {
    let mut manifest = valid();
    manifest.as_object_mut().unwrap().remove(field);
    let rest = manifest.to_string();
    let rest = rest.strip_prefix('{').unwrap();
    format!("{{{}:{raw},{rest}", Value::from(field))
}

#[test]
fn a_field_that_is_not_known_is_refused_with_the_list_of_fields() {
    assert_refused(
        &with("homepage", "https://example.com"),
        "homepage",
        "The permitted fields are `name`, `version`, `type`, `description`, `entry`, `options`, `lookback`.",
    );
}

#[test]
fn a_typo_in_a_field_name_reports_the_typo_and_not_the_absent_field() {
    let text = valid().to_string().replace("\"version\"", "\"verison\"");
    assert_refused(&text, "verison", "Remove it, or correct its name.");
}

#[test]
fn an_absent_field_is_refused() {
    for field in ["name", "version", "type", "description", "entry"] {
        let mut manifest = valid();
        manifest.as_object_mut().unwrap().remove(field);
        assert_refused(&manifest.to_string(), field, "is absent. Add it: write ");
    }
}

#[test]
fn a_duplicate_field_is_refused() {
    for field in ["name", "version", "type", "description", "entry"] {
        let mut manifest = valid();
        let text = manifest.to_string();
        let value = manifest.as_object_mut().unwrap().remove(field).unwrap();
        let text = format!(
            "{{{}:{value},{}",
            Value::from(field),
            text.strip_prefix('{').unwrap()
        );
        assert_refused(
            &text,
            field,
            "occurs two times. Remove all but one of them.",
        );
    }
}

#[test]
fn a_field_of_the_wrong_json_type_is_refused() {
    let cases = [
        (json!(null), "is null. Write a string."),
        (json!(true), "is a boolean. Write a string."),
        (json!(3), "is a number. Write a string."),
        (json!(["a"]), "is an array. Write a string."),
        (json!({"a": "b"}), "is an object. Write a string."),
    ];
    for field in ["name", "version", "type", "description", "entry"] {
        for (value, next_step) in &cases {
            assert_refused(&with(field, value.clone()), field, next_step);
        }
    }
}

#[test]
fn a_value_that_json_cannot_hold_names_its_field() {
    for field in ["name", "description", "entry", "lookback"] {
        for raw in ["1e999", "[1e999]", "\"\\ud800\""] {
            assert_refused(
                &with_raw(field, raw),
                field,
                "Use numbers in the range of a 64-bit float, and valid Unicode text.",
            );
        }
    }
}

#[test]
fn a_text_that_is_not_one_json_object_is_refused() {
    let trailing = format!("{} x", valid());
    for text in [
        "",
        "{",
        "not json",
        "[]",
        "3",
        "\"a\"",
        "null",
        "{\"name\": tru}",
        trailing.as_str(),
    ] {
        let error = Manifest::parse(text).expect_err(text);
        assert!(matches!(error, ManifestError::Json(_)), "{text:?}: {error}");
        assert_eq!(error.field(), None, "{text:?}");
        let message = error.to_string();
        assert!(
            message.contains("Write one valid JSON object in the file."),
            "{text:?}: {message}"
        );
    }
}

/// The text of the valid manifest of a renderer with `lookback` set.
fn renderer_with_lookback(lookback: impl Into<Value>) -> String {
    let mut manifest: Value = serde_json::from_str(&with("type", "renderer")).unwrap();
    manifest
        .as_object_mut()
        .unwrap()
        .insert("lookback".to_owned(), lookback.into());
    manifest.to_string()
}

#[test]
fn an_absent_lookback_is_zero() {
    for plugin_type in ["filter", "renderer"] {
        let manifest = Manifest::parse(&with("type", plugin_type)).unwrap();
        assert_eq!(manifest.lookback_seconds(), 0.0, "{plugin_type}");
    }
}

#[test]
fn a_renderer_gets_its_lookback() {
    for (lookback, expected) in [(json!(0), 0.0), (json!(3), 3.0), (json!(2.5), 2.5)] {
        let manifest = Manifest::parse(&renderer_with_lookback(lookback)).unwrap();
        assert_eq!(manifest.lookback_seconds(), expected);
    }
}

#[test]
fn a_lookback_that_is_not_a_number_of_seconds_is_refused() {
    let cases = [
        (json!(null), "is null. Write a number"),
        (json!("3"), "is a string. Write a number"),
        (json!(true), "is a boolean. Write a number"),
        (json!([3]), "is an array. Write a number"),
        (json!(-1), "is below zero. Write 0 or a larger number"),
        (json!(-0.001), "is below zero. Write 0 or a larger number"),
    ];
    for (lookback, next_step) in cases {
        assert_refused(&renderer_with_lookback(lookback), "lookback", next_step);
    }
}

#[test]
fn a_lookback_on_a_type_that_is_not_a_renderer_is_refused() {
    for plugin_type in ["filter", "in-place-filter", "span-filter", "analyzer"] {
        for lookback in [0, 3] {
            let mut manifest: Value = serde_json::from_str(&with("type", plugin_type)).unwrap();
            manifest
                .as_object_mut()
                .unwrap()
                .insert("lookback".to_owned(), lookback.into());
            assert_refused(
                &manifest.to_string(),
                "lookback",
                "is only for a renderer. Remove it",
            );
        }
    }
}

#[test]
fn a_relative_entry_inside_the_folder_is_valid() {
    for entry in [
        "plugin.wasm",
        "./plugin.wasm",
        "build/plugin.wasm",
        "a..b/..plugin",
    ] {
        Manifest::parse(&with("entry", entry)).expect(entry);
    }
}

#[test]
fn an_absolute_entry_is_refused() {
    for entry in ["/plugin.wasm", "/", "//server/plugin.wasm"] {
        assert_refused(
            &with("entry", entry),
            "entry",
            "Write a path relative to the plugin folder",
        );
    }
}

#[test]
fn an_entry_with_a_parent_part_is_refused() {
    for entry in ["..", "../plugin.wasm", "a/../b.wasm", "a/..", "./../p.wasm"] {
        assert_refused(&with("entry", entry), "entry", "Remove each `..` part");
    }
}

#[test]
fn an_entry_that_names_no_file_is_refused() {
    for entry in ["", ".", "./", "./.", "p.wasm/", "p.wasm//", "p.wasm/."] {
        assert_refused(
            &with("entry", entry),
            "entry",
            "Write the relative path of the component",
        );
    }
}

/// A URL drops a tab and a line break, thus `..` with a tab becomes `..` in the
/// URL of an install.
#[test]
fn an_entry_with_a_control_character_is_refused() {
    for entry in [
        "..\t/x.wasm",
        "..\n/x.wasm",
        ".\r./x.wasm",
        "a\nb.wasm",
        "p\0.wasm",
        "a\u{7f}b.wasm",
        "a\u{9b}b.wasm",
    ] {
        assert_refused(&with("entry", entry), "entry", "Remove it.");
    }
}

/// Windows reads `C:` as a drive, thus a join with such a part leaves the
/// folder. The parser refuses it on each platform.
#[test]
fn an_entry_with_a_colon_is_refused() {
    for entry in [
        "./C:/x.wasm",
        "C:/x.wasm",
        "C:x.wasm",
        "dist/C:/x.wasm",
        "plugin.wasm:x",
        "https://evil.example/x.wasm",
    ] {
        assert_refused(&with("entry", entry), "entry", "Remove each `:`");
    }
}

/// Makes the folder `folder` with a manifest that has the entry `entry`.
fn plugin_folder(folder: &Path, entry: &str) {
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join(Manifest::FILE_NAME), with("entry", entry)).unwrap();
}

/// Makes sure that `folder` is refused for its `entry`, with `next_step`.
fn assert_entry_refused(folder: &Path, next_step: &str) {
    let error = PluginFolder::open(folder)
        .and_then(|plugin| plugin.component())
        .expect_err(next_step);
    assert_eq!(error.field(), Some("entry"), "{error}");
    let message = error.to_string();
    assert!(message.contains(next_step), "{message}");
}

#[test]
fn a_plugin_folder_gives_the_manifest_and_the_canonical_component() {
    let root = tempfile::tempdir().unwrap();
    plugin_folder(root.path(), "./build/plugin.wasm");
    fs::create_dir(root.path().join("build")).unwrap();
    fs::write(root.path().join("build/plugin.wasm"), "component").unwrap();

    let plugin = PluginFolder::open(root.path()).unwrap();

    assert_eq!(plugin.manifest().name().as_str(), "my-filter");
    assert_eq!(
        plugin.component().unwrap(),
        root.path()
            .canonicalize()
            .unwrap()
            .join("build/plugin.wasm")
    );
}

#[test]
fn a_folder_with_no_manifest_cannot_be_read() {
    let root = tempfile::tempdir().unwrap();
    let error = PluginFolder::open(root.path()).unwrap_err();
    assert!(matches!(error, ManifestError::Read { .. }), "{error}");
    assert_eq!(error.field(), None);
    let message = error.to_string();
    assert!(message.contains("No such file"), "{message}");
    assert!(message.contains("Make sure that"), "{message}");
}

#[test]
fn the_parts_of_the_entry_are_the_names_of_its_path() {
    let parts = |entry: &str| -> Vec<String> {
        let manifest = Manifest::parse(&with("entry", entry)).expect("a valid entry");
        manifest.entry_parts().map(ToOwned::to_owned).collect()
    };
    assert_eq!(parts("plugin.wasm"), ["plugin.wasm"]);
    assert_eq!(parts("./plugin.wasm"), ["plugin.wasm"]);
    assert_eq!(parts("dist/./日本/a b.wasm"), ["dist", "日本", "a b.wasm"]);
}

#[test]
fn a_manifest_that_is_not_utf8_cannot_be_read() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join(Manifest::FILE_NAME), [0xff, 0xfe]).unwrap();
    let error = PluginFolder::open(root.path()).unwrap_err();
    assert!(matches!(error, ManifestError::Read { .. }), "{error}");
    assert!(error.to_string().contains("UTF-8"), "{error}");
}

/// The text of a valid manifest, with spaces at its end to make `length` bytes.
fn manifest_of_length(length: usize) -> String {
    let mut text = with("entry", "plugin.wasm");
    text.push_str(&" ".repeat(length - text.len()));
    text
}

#[test]
fn a_manifest_over_the_size_limit_is_refused() {
    let limit = usize::try_from(Manifest::MAX_BYTES).unwrap();
    let root = tempfile::tempdir().unwrap();
    plugin_folder(root.path(), "plugin.wasm");
    fs::write(root.path().join("plugin.wasm"), "component").unwrap();
    let file = root.path().join(Manifest::FILE_NAME);

    fs::write(&file, manifest_of_length(limit)).unwrap();
    PluginFolder::open(root.path()).expect("a manifest at the limit is valid");

    fs::write(&file, manifest_of_length(limit + 1)).unwrap();
    let error = PluginFolder::open(root.path()).expect_err("one byte over the limit");
    assert!(matches!(error, ManifestError::Size { .. }), "{error}");
    let message = error.to_string();
    assert!(message.contains("more than 65536 bytes"), "{message}");
    assert!(message.contains("Make the file smaller"), "{message}");
}

/// A directory is the special file that each system has. A FIFO takes the same
/// path, and an open of a FIFO waits for a writer.
#[test]
fn a_manifest_that_is_not_a_regular_file_is_refused() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join(Manifest::FILE_NAME)).unwrap();
    let error = PluginFolder::open(root.path()).unwrap_err();
    assert!(matches!(error, ManifestError::Read { .. }), "{error}");
    assert!(error.to_string().contains("not a regular file"), "{error}");
}

/// The time that the open of a folder with a FIFO can take. It only catches a hang.
#[cfg(unix)]
const OPEN_LIMIT: std::time::Duration = testwait::EVENT_BOUND;

#[cfg(unix)]
#[test]
fn a_manifest_that_is_a_fifo_does_not_stop_the_open() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(Manifest::FILE_NAME);
    let made = childenv::fixture_command("mkfifo")
        .arg(&file)
        .status()
        .expect("mkfifo starts");
    assert!(made.success());

    let (sender, answer) = std::sync::mpsc::channel();
    let folder = root.path().to_path_buf();
    // The thread is not joined. A failed test leaves it at the open of the FIFO.
    std::thread::spawn(move || {
        sender.send(PluginFolder::open(&folder).map(drop)).ok();
    });
    let error = answer
        .recv_timeout(OPEN_LIMIT)
        .expect("the open must not wait for a writer")
        .expect_err("a FIFO is not a manifest");
    assert!(error.to_string().contains("not a regular file"), "{error}");
}

#[test]
fn a_folder_with_a_bad_manifest_gives_the_error_of_the_field() {
    let root = tempfile::tempdir().unwrap();
    plugin_folder(root.path(), "../plugin.wasm");
    assert_entry_refused(root.path(), "Remove each `..` part");
}

#[test]
fn an_entry_that_does_not_exist_is_refused() {
    let root = tempfile::tempdir().unwrap();
    plugin_folder(root.path(), "plugin.wasm");
    assert_entry_refused(root.path(), "No such file");
    assert_entry_refused(root.path(), "Put the component at that path");
}

#[test]
fn an_entry_that_is_not_a_file_is_refused() {
    let root = tempfile::tempdir().unwrap();
    plugin_folder(root.path(), "plugin.wasm");
    fs::create_dir(root.path().join("plugin.wasm")).unwrap();
    assert_entry_refused(root.path(), "is not a regular file");
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    /// What a refused link tells the author.
    const LEAVES: &str = "leaves the plugin folder. Put the component inside the folder";

    #[test]
    fn a_link_to_a_file_outside_the_folder_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("plugin");
        plugin_folder(&folder, "plugin.wasm");
        fs::write(root.path().join("outside.wasm"), "component").unwrap();
        symlink("../outside.wasm", folder.join("plugin.wasm")).unwrap();
        assert_entry_refused(&folder, LEAVES);
    }

    #[test]
    fn a_linked_directory_that_leaves_the_folder_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("plugin");
        plugin_folder(&folder, "build/plugin.wasm");
        // The name of this folder starts with the name of the plugin folder.
        let outside = root.path().join("plugin-outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("plugin.wasm"), "component").unwrap();
        symlink(&outside, folder.join("build")).unwrap();
        assert_entry_refused(&folder, LEAVES);
    }

    #[test]
    fn a_link_that_stays_in_the_folder_is_valid() {
        let root = tempfile::tempdir().unwrap();
        plugin_folder(root.path(), "plugin.wasm");
        fs::write(root.path().join("real.wasm"), "component").unwrap();
        symlink("real.wasm", root.path().join("plugin.wasm")).unwrap();
        let plugin = PluginFolder::open(root.path()).unwrap();
        assert_eq!(
            plugin.component().unwrap(),
            root.path().canonicalize().unwrap().join("real.wasm")
        );
    }

    #[test]
    fn a_folder_that_is_reached_through_a_link_is_valid() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("plugin");
        plugin_folder(&folder, "plugin.wasm");
        fs::write(folder.join("plugin.wasm"), "component").unwrap();
        let link = root.path().join("linked");
        symlink(&folder, &link).unwrap();
        let plugin = PluginFolder::open(&link).unwrap();
        assert_eq!(
            plugin.component().unwrap(),
            folder.canonicalize().unwrap().join("plugin.wasm")
        );
    }
}
