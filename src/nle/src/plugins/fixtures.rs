//! The example plugins for the tests. Cargo builds them one time, and each test
//! installs copies of them in a temporary folder of its own.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use nle_plugins::Host;
use tempfile::TempDir;

pub(crate) mod https;

/// The plugin of each form, the analyzer, the renderer, and the plugin of the
/// sandbox tests.
pub(crate) const EVENT_FORM: &str = "nle-example-filter";
pub(crate) const IN_PLACE_FORM: &str = "nle-example-in-place-filter";
pub(crate) const SPAN_FORM: &str = "nle-example-span-filter";
pub(crate) const ANALYZER: &str = "nle-example-analyzer";
pub(crate) const RENDERER: &str = "nle-example-renderer";
pub(crate) const CONFORMANCE: &str = "nle-conformance-guest";

/// The target that an author builds a plugin for.
const TARGET: &str = "wasm32-wasip2";

/// The root of the workspace. Cargo sets the variable for the test process.
pub(crate) fn workspace_root() -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    Path::new(&package).join("../..")
}

/// The directory of the builds of the plugins. It is fixed, thus a second run
/// builds nothing, and the lock of cargo keeps two runs apart.
fn build_directory() -> PathBuf {
    workspace_root().join("target/nle-example-plugins")
}

/// Builds the plugins in the release profile, with `target` as more arguments
/// of cargo.
pub(crate) fn build(target: &[&str]) {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = childenv::fixture_command(cargo)
        .args(["build", "--locked", "--release"])
        .args(["-p", EVENT_FORM, "-p", IN_PLACE_FORM])
        .args(["-p", SPAN_FORM, "-p", ANALYZER, "-p", RENDERER])
        .args(["-p", CONFORMANCE])
        .args(target)
        .arg("--target-dir")
        .arg(build_directory())
        .current_dir(workspace_root())
        .output()
        .expect("cargo starts");
    assert!(
        output.status.success(),
        "the plugins do not build: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Builds each plugin one time for this process, and gives the directory of the
/// components.
pub(crate) fn components() -> &'static Path {
    static COMPONENTS: LazyLock<PathBuf> = LazyLock::new(|| {
        build(&["--target", TARGET]);
        build_directory().join(TARGET).join("release")
    });
    &COMPONENTS
}

/// The host of the tests. Its cache is beside the builds, and not in the cache
/// directory of the user.
pub(crate) fn host() -> &'static Host {
    static HOST: LazyLock<Host> = LazyLock::new(|| {
        Host::new(Some(&build_directory().join("compiled"))).expect("the host starts")
    });
    &HOST
}

/// A plugin folder, as the author guide tells an author to install it.
pub(crate) fn install(package: &str) -> TempDir {
    let folder = tempfile::tempdir().expect("a temporary folder");
    install_in(package, folder.path());
    folder
}

/// Installs the plugin of `package` in `folder`, and makes the folder when it
/// does not exist.
pub(crate) fn install_in(package: &str, folder: &Path) {
    fs::create_dir_all(folder).expect("the plugin folder");
    fs::copy(manifest_path(package), folder.join("plugin.json")).expect("the manifest");
    fs::copy(component_path(package), folder.join("plugin.wasm")).expect("the component");
}

fn manifest_path(package: &str) -> PathBuf {
    workspace_root()
        .join("src")
        .join(package)
        .join("plugin.json")
}

fn component_path(package: &str) -> PathBuf {
    components().join(format!("{}.wasm", package.replace('-', "_")))
}

/// The manifest of the plugin of `package`.
pub(crate) fn manifest_of(package: &str) -> serde_json::Value {
    let text = fs::read_to_string(manifest_path(package)).expect("the manifest");
    serde_json::from_str(&text).expect("the manifest")
}

/// The component of the plugin of `package`.
pub(crate) fn component_of(package: &str) -> Vec<u8> {
    fs::read(component_path(package)).expect("the component")
}

/// Installs the conformance plugin in `folder` as an analyzer.
pub(crate) fn install_conformance_analyzer_in(folder: &Path) {
    install_conformance_as("analyzer", folder);
}

/// Installs the conformance plugin in `folder` with the type `plugin_type`. Its
/// component is a span filter, an analyzer, and a renderer, and the type in the
/// manifest decides. A renderer asks for the input of the last 0.3 s.
pub(crate) fn install_conformance_as(plugin_type: &str, folder: &Path) {
    install_in(CONFORMANCE, folder);
    edit_manifest(folder, |manifest| {
        manifest["type"] = plugin_type.into();
        if plugin_type == "renderer" {
            manifest["lookback"] = 0.3.into();
        }
    });
}

/// Makes `change` to the manifest of the plugin in `folder`.
pub(crate) fn edit_manifest(folder: &Path, change: impl FnOnce(&mut serde_json::Value)) {
    let path = folder.join("plugin.json");
    let text = fs::read_to_string(&path).expect("the manifest");
    let mut manifest = serde_json::from_str(&text).expect("the manifest");
    change(&mut manifest);
    fs::write(&path, manifest.to_string()).expect("the manifest");
}
