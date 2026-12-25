pub mod analysis;
pub mod annotation;
mod ansi;
pub mod cli;
pub mod commands;
pub mod editor;
pub mod error;
pub mod export;
pub mod filters;
mod format;
mod json_file;
mod output_file;
pub mod pipeline;
pub mod plugins;
pub mod preview;
mod project;
pub mod renderers;
mod repaint;
pub mod settings;
mod splice;
pub mod timeline;
pub mod types;
mod ui;
pub mod zoom;

use buildinfo::version_string;

/// Run the NLE desktop application.
///
/// It opens the Dioxus desktop window and returns when the user closes it. `cli`
/// is the command line.
pub fn run(cli: &cli::Cli) {
    eprintln!("nle {}", version_string!());

    dioxus::LaunchBuilder::desktop()
        .with_cfg(ui::window_config())
        .with_context(ui::Services::desktop(cli.development_folders()))
        .launch(ui::App);
}
