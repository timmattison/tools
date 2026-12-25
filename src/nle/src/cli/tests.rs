use clap::error::ErrorKind;
use clap::CommandFactory;

use super::*;

fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
    Cli::try_parse_from([&["nle"], arguments].concat())
}

fn folders(arguments: &[&str]) -> Vec<PathBuf> {
    parse(arguments)
        .unwrap_or_else(|error| panic!("{error}"))
        .development_folders()
}

#[test]
fn the_editor_has_no_development_folder_with_no_flag() {
    assert_eq!(folders(&[]), [""; 0].map(PathBuf::from));
}

/// The window shows each path, and the watch must not depend on a later change of
/// the current directory.
#[test]
fn each_flag_gives_one_folder_with_its_absolute_path() {
    let here = std::env::current_dir().expect("the current directory");
    assert_eq!(
        folders(&["--plugin-dev", "/build/日本語", "--plugin-dev=dist/grid"]),
        [PathBuf::from("/build/日本語"), here.join("dist/grid")]
    );
}

/// Else the folder has the same plugin name as itself, and it does not load.
#[test]
fn a_folder_that_occurs_two_times_counts_one_time() {
    let here = std::env::current_dir().expect("the current directory");
    let absolute = here.join("dist").display().to_string();
    let flags = ["dist", "/build", "./dist/", &absolute].map(|path| format!("--plugin-dev={path}"));
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    assert_eq!(folders(&flags), [here.join("dist"), "/build".into()]);
}

/// A path with `..` and a link are other names of the same folder. The window shows
/// the first name.
#[test]
fn two_names_of_one_folder_count_one_time() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let dist = root.path().join("dist");
    for folder in [&dist, &root.path().join("x")] {
        std::fs::create_dir(folder).expect("a folder");
    }
    let mut names = vec![dist.clone(), root.path().join("x/../dist")];
    #[cfg(unix)]
    {
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&dist, &link).expect("a link");
        names.push(link);
    }
    let flags: Vec<String> = names
        .iter()
        .map(|name| format!("--plugin-dev={}", name.display()))
        .collect();
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    assert_eq!(folders(&flags), [dist]);
}

#[test]
fn a_flag_with_no_folder_and_an_unknown_argument_are_errors() {
    for (arguments, kind) in [
        (&["--plugin-dev"][..], ErrorKind::InvalidValue),
        (&["--plugin-dev", ""], ErrorKind::InvalidValue),
        (&["recording.json"], ErrorKind::UnknownArgument),
    ] {
        let error = parse(arguments).expect_err("a refusal");
        assert_eq!(error.kind(), kind, "{arguments:?}");
    }
}

#[test]
fn the_help_names_the_flag_and_the_version_names_the_build() {
    let help = Cli::command().render_long_help().to_string();
    for text in [
        "--plugin-dev <DIR>",
        "takes the place of an installed plugin",
    ] {
        assert!(help.contains(text), "no {text} in {help}");
    }
    let version = parse(&["--version"]).expect_err("the version").to_string();
    assert_eq!(version, format!("nle {}\n", version_string!()));
}
