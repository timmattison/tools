use buildinfo::version_string;
use clap::Parser;
use repowalker::cleanup::{CleanupArgs, Removals, StartDir, DRY_RUN_END, DRY_RUN_START};
use repowalker::RepoWalker;
use std::io;
use std::path::Path;
use std::process::exit;

/// The directories that a run removes, with all that they hold.
const TARGET_DIRS: [&str; 1] = ["cdk.out"];

#[derive(Parser)]
#[command(name = "cdknuke")]
#[command(version = version_string!())]
#[command(about = "Remove cdk.out directories from AWS CDK projects")]
struct Cli {
    /// The options that cdknuke shares with rr and nodenuke.
    #[command(flatten)]
    cleanup: CleanupArgs,

    #[arg(long, help = "Include hidden directories in the search")]
    hidden: bool,
}

fn main() {
    let cli = Cli::parse();
    let cleanup = &cli.cleanup;

    let start_dir = cleanup.start_dir().unwrap_or_else(|e| {
        eprintln!("Error getting current directory: {}", e);
        exit(1);
    });
    if let StartDir::RepositoryRoot(repo_root) = &start_dir {
        println!(
            "Found git repository, changing to root: {}",
            repo_root.display()
        );
    }
    let start_dir = start_dir.into_path();

    println!("Starting to scan from: {}", start_dir.display());
    println!("Will delete directories: {:?}", TARGET_DIRS);
    if cleanup.dry_run {
        println!("{DRY_RUN_START}");
    }

    let removals = collect_removals(&start_dir, cleanup.worktrees, cli.hidden);
    if removals.is_empty() {
        println!("No cdk.out directories found.");
    } else if let Err(e) = removals.apply(cleanup.dry_run, &mut io::stdout(), &mut io::stderr()) {
        eprintln!("Error writing the output: {e}");
        exit(1);
    }

    // A dry run always closes with the shared line, as rr and nodenuke do.
    if cleanup.dry_run {
        println!("{DRY_RUN_END}");
    } else if !removals.is_empty() {
        println!("Cleanup complete!");
    }
}

/// Walks `start_dir`, and lists each target directory.
///
/// The walk removes nothing. A dry run and a real run read the list that it
/// makes, thus a dry run names exactly the paths that a real run removes. The
/// walk does not respect gitignore, because a gitignored `cdk.out` is the
/// usual case. It goes into each `cdk.out` that it finds, and the list keeps
/// out each path inside a listed directory.
fn collect_removals(start_dir: &Path, worktrees: bool, hidden: bool) -> Removals {
    let mut removals = Removals::new();

    let dir_walker = RepoWalker::new(start_dir.to_path_buf())
        .respect_gitignore(false)
        .skip_node_modules(true)
        .skip_worktrees(!worktrees)
        .include_hidden(hidden);

    for entry in dir_walker.walk_with_ignore() {
        let is_target = entry
            .file_name()
            .to_str()
            .is_some_and(|name| TARGET_DIRS.contains(&name));
        if is_target && entry.file_type().is_some_and(|ft| ft.is_dir()) {
            removals.add_directory(entry.path());
        }
    }

    removals
}
