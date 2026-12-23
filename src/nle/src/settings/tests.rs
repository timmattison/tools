use std::fs;

use super::*;

/// The limits that a test writes. Each one differs from its default.
const OTHER: [&str; 3] = ["2048", "25", "900"];

fn limits([memory, fuel, deadline]: [&str; 3]) -> Result<PluginLimits, String> {
    PluginLimits::from_text(memory, fuel, deadline)
}

#[test]
fn the_default_limits_are_the_defaults_of_the_host() {
    assert_eq!(Limits::from(PluginLimits::default()), Limits::default());
}

#[test]
fn the_text_of_each_field_gives_its_own_limit() {
    let limits = limits([" 2048 ", "25", "900"]).expect("three limits");
    assert_eq!(
        Limits::from(limits),
        Limits {
            memory_bytes: 2048 * 1024 * 1024,
            fuel: 25_000_000_000,
            deadline: Duration::from_secs(900),
        }
    );
}

#[test]
fn a_limit_outside_its_range_is_refused_with_the_name_and_the_range() {
    let fields = [
        ("memory", PluginLimits::MEMORY_MIB),
        ("work", PluginLimits::FUEL_BILLIONS),
        ("time", PluginLimits::DEADLINE_SECONDS),
    ];
    for (index, (name, range)) in fields.into_iter().enumerate() {
        let with = |text: &str| {
            let mut texts = OTHER;
            texts[index] = text;
            limits(texts)
        };
        let (least, most) = (range.start().to_string(), range.end().to_string());
        for text in [&least, &most] {
            with(text).unwrap_or_else(|error| panic!("{name} {text}: {error}"));
        }
        let over = (range.end() + 1).to_string();
        for text in [
            "0",
            over.as_str(),
            "-1",
            "1.5",
            "",
            "日本",
            "99999999999999999999",
        ] {
            let error = with(text).expect_err(text);
            assert!(error.contains(name), "{error}");
            assert!(
                error.contains(&format!("from {least} to {most}")),
                "{error}"
            );
        }
    }
}

#[test]
fn the_largest_limits_make_limits_of_the_host() {
    let texts = [
        PluginLimits::MEMORY_MIB,
        PluginLimits::FUEL_BILLIONS,
        PluginLimits::DEADLINE_SECONDS,
    ]
    .map(|range| range.end().to_string());
    let largest = limits(texts.each_ref().map(String::as_str)).expect("the largest limits");
    assert_eq!(Limits::from(largest).fuel, 1_000_000_000_000_000);
}

#[test]
fn a_file_that_does_not_exist_gives_the_defaults() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let settings = Settings::load(&directory.path().join("settings.json")).expect("the defaults");
    assert_eq!(settings, Settings::default());
}

#[test]
fn a_save_makes_the_directory_and_a_load_gives_the_settings_back() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("nle").join("settings.json");
    let settings = Settings {
        plugin_limits: limits(OTHER).expect("three limits"),
    };
    settings.save(&path).expect("a save");
    assert_eq!(Settings::load(&path).expect("a load"), settings);
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("the file")).expect("JSON");
    assert_eq!(
        json,
        serde_json::json!({"plugin_limits": {
            "memory_mib": 2048, "fuel_billions": 25, "deadline_seconds": 900,
        }})
    );
}

#[test]
fn an_absent_field_of_the_file_has_its_default() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("settings.json");
    fs::write(&path, r#"{"plugin_limits": {"memory_mib": 2048}}"#).expect("the file");
    let settings = Settings::load(&path).expect("a load");
    assert_eq!(
        settings.plugin_limits,
        limits(["2048", "10", "300"]).unwrap()
    );
}

#[test]
fn a_file_that_breaks_a_rule_is_refused_with_its_path_and_the_next_step() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let path = directory.path().join("settings.json");
    for (text, fact) in [
        ("", "empty"),
        ("{", "parse"),
        (r#"{"plugin_limit": {}}"#, "plugin_limit"),
        (r#"{"plugin_limits": {"memory": 1}}"#, "memory"),
        (r#"{"plugin_limits": {"memory_mib": 0}}"#, "from 1 to 65536"),
        (
            r#"{"plugin_limits": {"deadline_seconds": 86401}}"#,
            "from 1 to 86400",
        ),
    ] {
        fs::write(&path, text).expect("the file");
        let error = Settings::load(&path).expect_err(text).to_string();
        assert!(error.contains(fact), "{error}");
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(error.contains("Correct the file, or delete it"), "{error}");
        assert!(!error.contains("recording"), "{error}");
    }
}

#[test]
fn a_save_that_fails_names_the_file() {
    let directory = tempfile::tempdir().expect("a temporary folder");
    let file = directory.path().join("nle");
    fs::write(&file, "a file, and not a directory").expect("the file");
    let path = file.join("settings.json");
    let error = Settings::default().save(&path).expect_err("no directory");
    let error = error.to_string();
    assert!(error.contains(&path.display().to_string()), "{error}");
    assert!(!error.contains("recording"), "{error}");
}

#[test]
fn the_settings_file_is_below_the_configuration_directory_of_the_user() {
    let config = dirs::config_dir().expect("a configuration directory");
    assert_eq!(
        Settings::path(),
        Some(config.join("nle").join("settings.json"))
    );
}
