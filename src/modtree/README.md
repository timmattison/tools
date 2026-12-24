# modtree

A shared Rust library that reads the module tree of a Rust target.

`modtree::holds_test(root)` says whether the target whose root file is `root` holds a test. It starts at
the root file, and it follows each `mod` item to the file that rustc reads for it:

- `name.rs` or `name/mod.rs`, also in an inline module
- the file of a `#[path]` attribute, also in a `cfg_attr`
- a `mod` item in a macro call, for example in `cfg_if!`

It does not evaluate a `cfg`, thus a module for a different platform is part of the tree.

It does not expand a macro. If an argument of a macro names a module or its file (`mod $name;`), the answer is
"test", because nobody knows the file. A wrong "test" is the safe side.

A file that cannot be read, a file that does not parse, and a `mod` item with no file are errors. None of
them means "no test".

## Why

Cargo links a test harness for each binary with `test = true`, also when the binary has no test. The fix is
`test = false`. But when a module of the binary holds a test, `test = false` stops that test, and nothing
reports it. Thus a check must read the whole module tree, and not only `main.rs`.

`workit audit` uses this library for its finding `bin-harness`.

## Usage

```rust
if !modtree::holds_test(Path::new("src/main.rs"))? {
    println!("Set `test = false` for this binary.");
}
```
