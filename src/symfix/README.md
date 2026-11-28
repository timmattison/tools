# symfix

- Recursively scans directories for broken symlinks and optionally repairs them. Can prepend a string to, or
  remove a prefix from, a broken symlink target. `--dry-run` prints every planned change and touches nothing.
  Useful after moving directories or restructuring a project.
- To install: `cargo install --git https://github.com/timmattison/tools symfix`

Recursively scans directories for broken symlinks and optionally repairs them by rewriting the symlink target.

A symlink holds its target as text, and the text says nothing about whether the target is there. A tree that moved, an
archive that unpacked somewhere else, or a checkout at a new prefix leaves links that name files which are not there.
`symfix` finds them, and repairs the ones you tell it how to repair.

## Basic Usage

```
symfix                                 # Scan the current directory for broken symlinks
symfix --dir /path/to/scan             # Scan a specific directory
symfix --prepend-to-fix ../            # Repair by prepending "../" to the target
symfix --remove-to-fix /old/path/      # Repair by removing the "/old/path/" prefix from the target
symfix --prepend-to-fix ../ --dry-run  # Print the plan and change nothing
```

## Options

- `-d, --dir <DIR>`: The directory to scan (default: the current directory)
- `--prepend-to-fix <STRING>`: Put this string in front of a broken symlink target
- `--remove-to-fix <STRING>`: Take this string off the front of a broken symlink target
- `-n, --dry-run`: Print every planned change and touch nothing
- `--skip <NAME>`: Do not enter a directory with this name. Repeatable
- `-v, --verbose`: Write the debug lines to standard error
- `-h, --help`: Print the help
- `-V, --version`: Print the version

**The single-dash spellings are gone.** The Go version of this tool accepted `-dir` and `--dir` for the same flag.
The Rust version reads `-dir` as the short flag `-d` carrying the value `ir`, and then refuses the directory that
follows. Every flag now needs two dashes, except the short forms in the list above.

## Examples

Find every broken symlink in the current directory:

```
symfix
```

Find every broken symlink in a specific directory:

```
symfix --dir ~/projects/my-website
```

Repair broken symlinks by prepending a string to the target:

```
symfix --prepend-to-fix ../
```

Repair broken symlinks by removing a prefix from the target:

```
symfix --remove-to-fix /old/path/prefix/
```

Scan a specific directory and repair by prepending:

```
symfix --dir ~/projects/my-website --prepend-to-fix ..
```

See what a repair would do, and change nothing:

```
symfix --prepend-to-fix ../ --dry-run
```

Leave out the directories that hold no source:

```
symfix --skip node_modules --skip .git
```

Scan a directory, repair by prepending, and print the debug lines:

```
symfix --dir ~/projects/my-website --prepend-to-fix .. --verbose
```

## How a repair works

`symfix` builds a new target, checks it, and writes it:

1. It builds the new target as text. `--prepend-to-fix` puts the string in front of the old target.
   `--remove-to-fix` takes the string off the front, and only when the old target starts with it and something is
   left after it.
2. It checks **the exact path the new link will resolve to**. A relative target resolves against the directory that
   holds the link. An absolute target resolves against the root.
3. It writes the new target **as it was built**. A relative target thus stays relative, and a tree you move again
   keeps working.

`--prepend-to-fix` is tried first. `--remove-to-fix` is tried only when the prepend did not repair the link.

The replacement is atomic. `symfix` makes the new link under a name of its own in the same directory and renames it
over the old one, so a run that is killed part way leaves either the old link or the new one, and never no link at all.

## What `symfix` will not repair

A link whose target cannot be resolved **for a reason that is not absence** is reported as an error and left alone.
A directory you cannot traverse and a loop of links that point at each other both land here. `symfix` does not
understand why such a link failed, so it cannot know that a rewrite would be an improvement, and rewriting one would
destroy a link that works for everybody who can read the directory.

A link whose whole target is the string `--remove-to-fix` names is left alone as well. That repair leaves no target
at all, and a link with no target names no file, so it repairs nothing. `symfix` refuses it because the write is the
end of the text: a symlink is the only place that holds its target, and a run that emptied one would take the name of
the missing file away from the user who has to go and find it.
