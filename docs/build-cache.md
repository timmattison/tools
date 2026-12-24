# Build Cache

Cargo compiles a crate again when one of its inputs changes. `mbx`, the build cache of the build machines, shares a compiled crate between worktrees when all inputs are the same. This file holds the rule that keeps both of them fast in this repository, the exceptions, and the measurements.

## The rule

**No input of a compilation names the commit, the branch, or the checkout.** An input that names one of them makes cargo compile the crate, and each crate above it, again.

The output of a build script is such an input. Thus a package has no build script, unless [Recorded exceptions](#recorded-exceptions) holds an entry for it.

A compile-time read of a path of the checkout, for example `env!("CARGO_MANIFEST_DIR")`, is such an input too. One entry permits [two variables in integration tests](#integration-tests-a-compile-time-read-of-a-path-that-cargo-sets).

When a build misses the cache, read the exceptions and [the other misses](#misses-with-a-different-cause) first. A miss that this file does not name is a defect. Make an issue for it.

## The guards

- `repo_guards::build_scripts` (`src/repo-guards/src/build_scripts.rs`) reads the targets of `cargo metadata`. It refuses a build script in a package that `ALLOWED_BUILD_SCRIPTS` does not name. It also refuses an entry of that list whose package has no build script, and an entry with no record in this file.
- `src/repo-guards/tests/build_scripts.rs` builds `buildinfo` in a fixture repository. The output of its build script must be the same at two commits and in two checkouts in a dev build. A release build must name the commit.

## Recorded exceptions

Tim approves each exception. Remove an entry in the commit that removes its pattern. The entry of a build script has its heading in the form ``### `<package>`: <pattern>``, and the guard compares that heading with the entry of `ALLOWED_BUILD_SCRIPTS`.

### `buildinfo`: a build script stamps the commit of a release build

- **Pattern:** the output of the build script names the commit, and it names files of `.git`. This applies to a release build only. A dev build and a test build get the fixed stamp `(dev, unknown)`.
- **Reason:** `--version` of an installed tool must name the commit of its build, so that a bug report names an exact binary. The commit is not in the source, thus only a build script can read it.
- **Cost:** after each commit, a release build compiles `buildinfo` again, and then each target above it. A release build of `dirhash` and `uuidplz` in a second worktree at a different commit had 74 hits and 4 misses: the build script of `buildinfo`, its library, and the two programs. 91 packages depend on `buildinfo`.
- **Limit:** only a build whose profile inherits from `release` reads git. The hooks, CI, and `cargo test` make dev builds.
- **Decision:** issue #968, 2026-12-23, Tim.
- **Guard entry:** `ALLOWED_BUILD_SCRIPTS` in `src/repo-guards/src/build_scripts.rs`.

### `msgs`: a build script names the checkout

- **Pattern:** the output of `tauri_build::build()` holds the absolute path of `tauri.conf.json` and of the permission files.
- **Reason:** `tauri::generate_context!()` needs `OUT_DIR`, and cargo sets `OUT_DIR` only for a package with a build script. Without the script, the compilation stops with `OUT_DIR env var is not set, do you have a build script?`. The macro also reads the permission files that `tauri_build` writes there.
- **Cost:** two targets compile again in each new worktree: the program `msgs` and its unit tests. `generate_context!()` writes files into `OUT_DIR` during the compilation, thus `mbx` does not store the result (`compiler input was modified during compilation`). The two compilations took 8.3 s and 5.8 s on a loaded machine.
- **Limit:** no other package depends on `msgs`.
- **Decision:** issue #968, 2026-12-23, Tim.
- **Guard entry:** `ALLOWED_BUILD_SCRIPTS` in `src/repo-guards/src/build_scripts.rs`.

### Integration tests: a compile-time read of a path that cargo sets

- **Pattern:** an integration test reads `env!("CARGO_BIN_EXE_<name>")` or `env!("CARGO_TARGET_TMPDIR")`. Each value is a path below the target directory, and each checkout has its own target directory.
- **Reason:** cargo sets `CARGO_TARGET_TMPDIR` only for the compilation, thus a test cannot read it at run time. With cargo 1.98.0, a test can read `CARGO_BIN_EXE_<name>` at run time. The decision keeps the compile-time form, which the black-box tests use. That form stops the compilation when the program does not exist.
- **Cost:** 151 targets compile and link again in each new worktree. 118 of them read only `CARGO_BIN_EXE_<name>`, 17 also read `CARGO_TARGET_TMPDIR`, and 16 also read `CARGO_MANIFEST_DIR` ([the table](#misses-with-a-different-cause)).
- **Limit:** cargo sets the two variables only for integration tests and benchmarks, and no crate depends on such a target. Thus no other target misses. The exception does not include `CARGO_MANIFEST_DIR`, which issue #972 removes.
- **Decision:** issue #968, 2026-12-23, Tim.
- **Guard entry:** none. No guard reads these two variables.

## Measurements

The measurements are from 2026-12-23 on the host 99-ts, with `mbx` 2.5.1-lfl.2 and a new `MBX_CACHE_DIR`. Each build ran in a new worktree, and each pair of worktrees was at two different commits with the same source of the tools.

| Build | Stamp | Hits | Misses | Misses that the stamp causes |
| --- | --- | --- | --- | --- |
| `cargo build -p dirhash -p uuidplz`, second worktree | before issue #968 | 74 | 4 | 4 |
| the same build, second worktree | after issue #968 | 78 | 0 | 0 |
| `cargo test --no-run` for `buildinfo` and the 91 packages that depend on it, new worktree at a commit that the cache did not see | after issue #968 | 1,674 | 177 | 0 |

`mbx explain --last` named `BUILD_GIT_HASH`, or the artifact of `buildinfo`, for three of the four misses of the first row. The fourth is the build script of `buildinfo`. `mbx` gave no cause for it, and it is a hit in the second row, where only the stamp is different. For the 177 misses of the last row, `mbx explain --last` named neither of the two.

### Misses with a different cause

The 177 misses of the last row have these causes:

| Misses | Input that differs | Targets |
| --- | --- | --- |
| 118 | `CARGO_BIN_EXE_<name>` | integration tests that start their program |
| 17 | `CARGO_BIN_EXE_<name>` and `CARGO_TARGET_TMPDIR` | integration tests |
| 16 | `CARGO_BIN_EXE_<name>` and `CARGO_MANIFEST_DIR` | integration tests |
| 7 | `CARGO_MANIFEST_DIR` | tests of `krt`, `crap`, `msgs` and other tools (issue #972) |
| 10 | `OUT_DIR`, `ISLE_DIR` or `DEBUG_OUTPUT_DIR` in `cranelift-assembler-x64`, `cranelift-codegen` and `wasmtime-internal-component-macro` | those three crates, and the seven crates of `cranelift` and `wasmtime` above them |
| 7 | the artifact of `wasmtime` | `nle-plugins` and six targets of `nle`, which are above `wasmtime`. Two of the tests also read `CARGO_MANIFEST_DIR` |
| 2 | `mbx` gives no cause | the build scripts of `tauri` and `cranelift-assembler-x64` |

Seven more compilations show `unconsulted`, which means that `mbx` did not look for them. The stamp causes none of them:

- Two are the targets of `msgs`, which is a recorded exception.
- Five are `alsa-sys` and the crates above it: `alsa`, `cpal`, `rodio`, and the tests of `safeboard`. The build script of `alsa-sys` gives `/usr/lib/x86_64-linux-gnu` as a search path. `mbx` reads the libraries of that directory, and it stops at the broken link `libopenjpip.so` of this host.

The first three rows are the 151 targets of [a recorded exception](#integration-tests-a-compile-time-read-of-a-path-that-cargo-sets). From 2026-12-21 to 2026-12-23, the cargo config of 99-ts set `MBX_CACHE_LINKS=0`, which keeps programs and test programs out of the cache. These targets then compiled again with or without that input. The config does not have that setting now, thus the inputs of the table are the cause of these misses.

### Repeat the measurement

1. Make two new worktrees at two commits.
2. Make a file `links.toml` with `[env]` and `MBX_CACHE_LINKS = { value = "1", force = true }`. If a host sets `0`, `mbx` does not look for a program, and the probe proves nothing about it.
3. Set `MBX_CACHE_DIR` to a new directory, and set `MBX_EVENTS_MAX_SIZE=1GiB`. With the default size, the record stops before the end of a large build.
4. Run `cargo --config <path>/links.toml test --no-run --locked -p <crate> …` in the first worktree, and then in the second one.
5. Run `mbx explain --last` in the second worktree.
6. Remove the worktrees and the cache directory.
