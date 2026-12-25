//! Tests of `ccviz skyline` with the real `sculta`.
//!
//! The root `package.json` pins the version of `sculta`, and `pnpm install` puts
//! the command into `node_modules/.bin`. No test skips when it is not there.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use ccviz::skyline::engine::install_command;
use ccviz::skyline::script::SCULTA_VERSION;
use chrono::NaiveDate;
use serde_json::{json, Value};

use super::{run_within, stderr, stdout, Fixture};

/// The longest wait for `sculta`. It needs about 2 s of processor time for one
/// model.
const SCULTA_TIMEOUT: Duration = testwait::EVENT_BOUND.saturating_mul(5);
/// The first bytes of a PNG file.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The exit code of `sculta` for a check that fails.
const CHECK_FAILED: i32 = 3;

/// The directory of this crate. Cargo sets the variable for the test process.
fn crate_dir() -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .expect("cargo runs the tests")
        .into()
}

/// The root of the repository.
fn root() -> PathBuf {
    crate_dir().join("../..")
}

/// The real command.
fn sculta() -> PathBuf {
    let path = root().join("node_modules/.bin/sculta");
    assert!(
        path.exists(),
        "{} does not exist. To install sculta {SCULTA_VERSION}, run `pnpm install` in the root of \
         the repository.",
        path.display()
    );
    path
}

/// `sculta eval --strict` of `script`, with the model in `model`.
fn evaluate(script: &Path, model: &Path) -> Output {
    let mut command = childenv::fixture_command(sculta());
    command
        .args(["eval", "--strict", "--out"])
        .arg(model)
        .arg(script);
    run_within(&mut command, SCULTA_TIMEOUT)
}

/// A fixture with a different count of messages on the days of 2026. Each fifth
/// day has no message.
fn year_fixture() -> Fixture {
    let fixture = Fixture::new();
    let first = NaiveDate::from_ymd_opt(2026, 1, 1).expect("a date");
    let entries: Vec<String> = first
        .iter_days()
        .zip(0..365)
        .flat_map(|(day, index)| {
            let entry = json!({
                "type": "user",
                "timestamp": format!("{day}T12:00:00Z"),
                "cwd": "/code/tools",
            });
            std::iter::repeat_n(entry.to_string(), index % 5 * (index % 7 + 1))
        })
        .collect();
    let file = fixture.store().join("-code-tools").join("year.jsonl");
    fs::write(file, entries.join("\n")).expect("the transcript");
    fixture
}

#[test]
fn the_real_sculta_makes_the_model_of_a_year() {
    let fixture = year_fixture();
    let files = ["a.glb", "b.stl", "c.png", "d.png"].map(|name| fixture.work().join(name));

    let mut command = fixture.skyline(&["--sculta"]);
    command.arg(sculta());
    for file in &files {
        command.arg("-o").arg(file);
    }
    let output = run_within(&mut command, SCULTA_TIMEOUT);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let [glb, stl, image, second_image] = files
        .map(|file| fs::read(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display())));
    assert!(glb.starts_with(b"glTF"));
    assert!(!stl.is_empty());
    assert!(image.starts_with(PNG_SIGNATURE));
    assert!(second_image.starts_with(PNG_SIGNATURE));
}

#[test]
fn the_check_of_the_script_refuses_a_column_that_does_not_touch_the_base() {
    let fixture = year_fixture();
    let script = fixture.script(&[]);
    let list = "_days = [\n";
    assert_eq!(script.matches(list).count(), 1, "{script}");
    // The lower side of the column is 20 mm above the highest column.
    let column = format!("{list}  box(2.4, 2.4, 5, at=(0, 0, 0), z0=60),\n");
    let floating = script.replace(list, &column);
    let model = fixture.work().join("model.glb");
    let path = fixture.work().join("model.sculta");

    fs::write(&path, script).expect("the script");
    let good = evaluate(&path, &model);
    assert_eq!(good.status.code(), Some(0), "{}", stderr(&good));
    fs::remove_file(&model).expect("the model");

    fs::write(&path, floating).expect("the script");
    let refused = evaluate(&path, &model);

    assert_eq!(refused.status.code(), Some(CHECK_FAILED));
    let message = stderr(&refused);
    assert!(message.contains("not one connected solid"), "{message}");
    assert!(!model.exists());
}

#[test]
fn each_place_names_the_version_of_the_script() {
    let mut command = childenv::fixture_command(sculta());
    let output = run_within(command.arg("--version"), SCULTA_TIMEOUT);
    assert_eq!(stdout(&output).trim(), format!("sculta {SCULTA_VERSION}"));

    let read = |path: PathBuf| fs::read_to_string(&path).expect("a file of the repository");
    let package: Value = serde_json::from_str(&read(root().join("package.json"))).expect("JSON");
    let pin = package.pointer("/devDependencies/sculta-3d");
    assert_eq!(pin.and_then(Value::as_str), Some(SCULTA_VERSION));

    let install = install_command();
    assert!(install.ends_with(&format!("sculta-3d@{SCULTA_VERSION}")));
    let readme = read(crate_dir().join("README.md"));
    assert!(
        readme.contains(&install),
        "no `{install}` in the README of ccviz"
    );
}
