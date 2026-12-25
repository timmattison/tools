# modtree

A shared Rust library that reads the module tree of a Rust target.

`modtree::holds_test(root)` says whether the target whose root file is `root` holds a test. It starts at
the root file, and it follows each `mod` item to the file that rustc reads for it:

- `name.rs` or `name/mod.rs`, also in an inline module
- the file of a `#[path]` attribute, also in a `cfg_attr`
- a `mod` item in a macro call, for example in `cfg_if!`
- the file of an `include!` with a string literal

It does not evaluate a `cfg`, thus a module for a different platform is part of the tree.

It does not expand a macro. If an argument of a macro names a module (`mod $name;`, `mod $name { … }`) or its
file, the answer is "test", because nobody knows the file. A wrong "test" is the safe side. Each argument of `include!` that is not
one string literal, for example `concat!(env!("OUT_DIR"), "/x.rs")`, also counts as a test. `include_str!` and
`include_bytes!` include no code.

`modtree::files(root)` does the same walk to its end, and gives each file of the tree as an absolute path. The set
does not hold a file whose name only a macro knows.

A file that cannot be read, a file that does not parse, and a `mod` item with no file are errors. None of
them means "no test" or "no more files". A `mod` item or an `include!` in a macro call, for example in `cfg_if!`,
can have no file, and that is not an error. An included file can hold an expression, thus it must only split into tokens.

## Why

Cargo links a test harness for each binary with `test = true`, also when the binary has no test. The fix is
`test = false`. But when a module of the binary holds a test, `test = false` stops that test, and nothing
reports it. Thus a check must read the whole module tree, and not only `main.rs`.

Cargo also gives no warning for a file of a test directory that no `mod` item names. The tests of that file never
run. A guard thus compares the files of the directory with `files`.

`workit audit` uses `holds_test` for its finding `bin-harness`. The guard `repo_guards::test_targets` uses both
functions.

## Usage

```rust
if !modtree::holds_test(Path::new("src/main.rs"))? {
    println!("Set `test = false` for this binary.");
}
```
