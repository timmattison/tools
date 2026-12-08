use buildinfo::version_string;
use clap::Parser;
use repowalker::cleanup::{CleanupArgs, Removals, StartDir, DRY_RUN_END, DRY_RUN_START};
use repowalker::RepoWalker;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::exit;

/// The directories that a run removes, with all that they hold.
const TARGET_DIRS: [&str; 4] = ["node_modules", ".next", ".open-next", ".turbo"];

/// The files that a run removes.
const TARGET_FILES: [&str; 2] = ["pnpm-lock.yaml", "package-lock.json"];

#[derive(Parser)]
#[command(name = "nodenuke")]
#[command(version = version_string!())]
#[command(about = "Remove node_modules directories and lock files")]
struct Cli {
    /// The options that nodenuke shares with rr and cdknuke.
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
    println!("Will delete files: {:?}", TARGET_FILES);
    if cleanup.dry_run {
        println!("{DRY_RUN_START}");
    }

    let removals = collect_removals(&start_dir, cleanup.worktrees, cli.hidden);
    if let Err(e) = removals.apply(cleanup.dry_run, &mut io::stdout(), &mut io::stderr()) {
        eprintln!("Error writing the output: {e}");
        exit(1);
    }

    if cleanup.dry_run {
        println!("{DRY_RUN_END}");
    } else {
        println!("Cleanup complete!");
    }
}

/// Walks `start_dir`, and lists each target directory and each target file.
///
/// The walk removes nothing. A dry run and a real run read the list that it
/// makes, thus a dry run names exactly the paths that a real run removes.
fn collect_removals(start_dir: &Path, worktrees: bool, hidden: bool) -> Removals {
    let mut removals = Removals::new();

    // First pass: the target directories. The walk does not respect
    // gitignore, because a gitignored node_modules or .next is the usual case.
    // It always goes into hidden directories, to find .next, .open-next and
    // .turbo, thus --hidden changes only the second pass. The walk goes into
    // each node_modules that it finds, and the list keeps out each path inside
    // a listed directory.
    let dir_walker = RepoWalker::new(start_dir.to_path_buf())
        .respect_gitignore(false)
        .skip_node_modules(false)
        .skip_worktrees(!worktrees)
        .include_hidden(true);

    for entry in dir_walker.walk_with_ignore() {
        if entry.file_type().is_some_and(|ft| ft.is_dir())
            && is_one_of(entry.file_name(), &TARGET_DIRS)
        {
            removals.add_directory(entry.path());
        }
    }

    // Second pass: the target files. The walk goes into hidden directories
    // only with --hidden.
    let file_walker = RepoWalker::new(start_dir.to_path_buf())
        .respect_gitignore(false)
        .skip_node_modules(true)
        .skip_worktrees(!worktrees)
        .include_hidden(hidden);

    for entry in file_walker.walk_with_ignore() {
        if entry.file_type().is_some_and(|ft| ft.is_file())
            && is_one_of(entry.file_name(), &TARGET_FILES)
        {
            removals.add_file(entry.path());
        }
    }

    removals
}

/// Tells if `file_name` is one of `names`.
fn is_one_of(file_name: &OsStr, names: &[&str]) -> bool {
    file_name.to_str().is_some_and(|name| names.contains(&name))
}
