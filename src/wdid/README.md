# wdid (what do i do)

Count which tools of this workspace you really use. `wdid` reads the whole shell history through atuin. It gives each tool a use count, the date of the first use and of the last use, and the way you ran it. It also lists the tools that you never used, and the tools that you stopped using.

`wdid defs` gives a second report: one row for each alias and each function of your shell. See [wdid defs: the aliases and the functions](#wdid-defs-the-aliases-and-the-functions).

`atuin stats` cannot answer this question. It ranks the first word of each command. A tool that you run through an alias (`wtm`), through a function (`wt`), after a pipe, or after `sudo` has no count under its own name. `wdid` parses each command line, finds each word in command position, and follows aliases and functions down to the tool.

## How it reads the history

`wdid` runs one command:

```bash
atuin search --filter-mode global --include-duplicates --print0 --timezone +0 \
  --format '{time}\t{exit}\t{host}\t{user}\t{command}' ''
```

It does not use `atuin history list`. That command obeys `filter_mode` of your atuin config, and a config with `filter_mode = "session"` gives one row. The search above always gives every row. The times are in UTC.

`wdid` reads the aliases and the functions from your interactive shell (`$SHELL`, zsh or bash). It starts `$SHELL -i -c` with a script that prints them between two unique markers, so text from your startup files does no damage. The shell has 30 seconds. `--no-shell` skips this step. zsh starts with a temporary `ZDOTDIR` that records the file of each alias, and your startup files run as before (see [The origin and my definitions](#the-origin-and-my-definitions)).

## What counts

- A tool name in command position: the first word of a command, a word after `|`, `&&`, `||`, `;` or `&`, a word in a subshell, a brace group, `if`, `for`, `while`, `until` or `case`, and a word in a `$(...)` or backtick substitution or in `<(...)`.
- A word that follows a wrapper: `sudo`, `doas`, `time`, `nice`, `nohup`, `env`, `command`, `exec`, `noglob`, `builtin`, `caffeinate`, `xargs`, `watch`, `timeout` and `gtimeout`. `wdid` skips the options of the wrapper and their arguments (`sudo -u root`, `env -u NAME`, `nice -n 10`), the assignments of `env` and `sudo` (`env FOO=1`), and the duration of `timeout`. `command -v tool` is a lookup and does not count. A wrapper that is not in this list makes a count too low, never too high.
- An alias, as the shell expands it. `wtm` with `alias wtm='wt --main'` counts for `wt`. A zsh global alias counts in every position, thus `ls PH` with `alias -g PH='| prhash'` counts for `prhash`. A zsh suffix alias counts for a command word with its suffix, thus `README.md` with `alias -s md=glow` counts for `glow`. The report shows the alias in the column `Through an alias or a function`, and it shows a suffix alias as `*.md`.
- A function, through its body, to any depth. A function that calls `cwt` gives `cwt` a use through that function. An autoloaded zsh function counts too, because `wdid` loads its body first with `autoload +X`, which runs nothing. A function whose name starts with `_` (a completion function) stays unloaded.
- A path in a `bin` directory. `~/.cargo/bin/prcp` is a use of `prcp`. A path anywhere else is not a use: each crate directory has the name of its tool, and zsh changes into a directory that you type alone, so `src/prcp` is a `cd`.
- `cargo run --bin <tool>` and `cargo run -p <tool>` count as a development run. The report shows them in the column `Dev runs`. They are not uses, and they do not change the first use or the last use. A path with a `target` directory (`./target/release/prcp`) is a development run as well.

## What does not count

- Quoted text. `git commit -m "fix prcp"` does not use `prcp`.
- A row with exit code 127. The shell did not find the command.
- A line that does not parse. `wdid` does not guess. The report counts these rows, and `wdid --unparsed` lists them, with the number of rows for each command. It also lists the functions whose body did not parse, and the alias lines that did not parse.
- Uses by scripts and by agents. atuin records only what you type in an interactive shell. A tool that a script runs for you has no count here.

## Basic Usage

```bash
wdid
wdid --json
wdid --since 2026-01-01
wdid --unparsed
wdid --repo ~/code/tools --no-shell
cd ~ && wdid   # the workspace that the installed wdid came from
wdid defs      # the aliases and the functions, in any directory
```

## Options

- `--repo <PATH>`: The cargo workspace to report on. The workspace must have a `Cargo.toml`. Without this option, `wdid` uses the git work tree of the current directory when that work tree has a `Cargo.toml`, else the workspace that the installed `wdid` came from. See [The workspace](#the-workspace).
- `--since <YYYY-MM-DD>`: Count only the rows from this date on. A row on this date counts. The report says how many rows it left out.
- `--json`: Print the whole report as one JSON document. It conflicts with `--unparsed`.
- `--unparsed`: Print the commands that `wdid` could not parse, one line for each (`<rows>`, a tab, the command), the functions that it could not parse, and the alias lines that it could not parse, one line for each. Print no report. In the `--json` document, `shell.unparsed_aliases` is a list of those alias lines.
- `--no-shell`: Do not start your shell. Aliases and functions then do not count.
- `--new-days <DAYS>`: A tool that never ran is new when it is younger than this. Defaults to 90.
- `--idle-days <DAYS>`: A tool is idle when its last use is older than this. Defaults to 180.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

These options are for the tools report. `wdid defs` has its own options (see [wdid defs](#wdid-defs-the-aliases-and-the-functions)).

The table fits `COLUMNS` when that variable is set, else the width of the terminal. An error prints `wdid: <reason>` on standard error and exits 1. A usage error exits 2.

## The workspace

`wdid` finds the cargo workspace to report on in this order:

1. `--repo <path>`. If the path is not a cargo workspace, `wdid` stops with an error.
2. The git work tree of the current directory, when its top has a `Cargo.toml`. In a worktree of a different cargo workspace, `wdid` reports on that workspace.
3. The workspace that the installed `wdid` came from. Thus `wdid` runs in any directory, for example `~`.
4. An error. It says why step 2 failed, it gives the reason that step 3 failed, and it names `--repo`.

For step 3, `wdid` reads the record of its own install in `.crates2.json`. `cargo install` keeps that file in its install root: `$CARGO_INSTALL_ROOT`, else `$CARGO_HOME`, else `~/.cargo`.

- A `git+` record comes from `cargo install --git`. It names the repository and the full commit: `wdid 0.1.0 (git+https://github.com/timmattison/tools#12baa4168146b6018d38dbe4f8cace7ed5b4081b)`. cargo keeps a checkout of that commit in `$CARGO_HOME/git/checkouts/<repository name>-<hash>/<short commit>`. The hash is internal to cargo, thus `wdid` looks in each directory under `checkouts` whose name starts with the repository name and `-`. It uses a checkout only when `git rev-parse HEAD` in that checkout gives the full commit of the record. The checkout holds the full history, thus the added dates of the tools are correct.
- A `path+file` record comes from `cargo install --path`. It names the crate directory. `wdid` uses the cargo workspace that holds that directory, as `cargo locate-project --workspace` gives it.

Step 3 fails when there is no record, when the record names another source (for example the registry), when no checkout of the commit exists, when the checkout is at a different commit, or when the crate directory of a `path+file` record no longer exists. `cargo cache --autoclean` removes the checkouts. To get the checkout back, install `wdid` again. Or name the workspace with `--repo`.

The report names the workspace and the step that found it. The text report ends with a line such as this one:

```text
Workspace: /Users/me/.cargo/git/checkouts/tools-dda63c64534664e9/12baa41 (the source of the installed wdid, commit 12baa41)
```

The `--json` document ends with a `workspace` block. `found_by` is `repo_flag`, `work_tree`, `installed_git`, or `installed_path`. An `installed_git` block also holds `url` and `commit`. An `installed_path` block also holds `crate_dir`.

```json
"workspace": {
  "root": "/Users/me/.cargo/git/checkouts/tools-dda63c64534664e9/12baa41",
  "found_by": "installed_git",
  "url": "https://github.com/timmattison/tools",
  "commit": "12baa4168146b6018d38dbe4f8cace7ed5b4081b"
}
```

## The three groups

After the table, `wdid` prints three groups, with one tool on each line:

- **Never used, old.** No use, and the tool was added `--new-days` days ago or more. A tool with an unknown age is old. These are the candidates to delete.
- **Never used, new.** No use, and the tool was added less than `--new-days` days ago. It has had no time yet. The group shows the date of each tool.
- **Idle.** The tool has uses, and the last use is older than `--idle-days` days. The group shows the uses and the date of the last use.

The date that a tool was added is the date of the oldest commit that touches its crate directory. A use before that date still counts, because the tool can have existed in another form before.

## The column `Notes`

- `not installed`: `cargo install --list` does not list the binary. A tool that is not installed has no uses for that reason.
- `<path> runs first`: another program with the same name comes first in `PATH`, so the tool does not run when you type its name. On one Mac, `/usr/bin/aa` (Apple Archive) comes before `~/.cargo/bin/aa`.
- `not on PATH`: the tool is installed, but no directory of `PATH` holds it.

`wdid` compares `PATH` with the directory where `cargo install` puts binaries. That directory is `$CARGO_INSTALL_ROOT/bin`, else `$CARGO_HOME/bin`, else `~/.cargo/bin`. `wdid` does not read `install.root` from the cargo config file.

## Example

An excerpt of a real run on 2026-10-14, against 347,212 rows of history:

```text
┌────────────────────────┬───────┬───────┬───────────────────────────────────────┬──────────┬────────────┬────────────┬────────────┬────────────────────────┐
│ Tool                   ┆  Uses ┆ Typed ┆ Through an alias or a function        ┆ Dev runs ┆ First use  ┆ Last use   ┆ Added      ┆ Notes                  │
╞════════════════════════╪═══════╪═══════╪═══════════════════════════════════════╪══════════╪════════════╪════════════╪════════════╪════════════════════════╡
│ cwt                    ┆ 7,003 ┆    32 ┆ wtm 3,068, wt 3,035, wtf 727, wtb 141 ┆        0 ┆ 2026-01-08 ┆ 2026-10-14 ┆ 2026-01-08 ┆                        │
│ gsw                    ┆ 4,073 ┆ 4,073 ┆                                       ┆        0 ┆ 2026-05-14 ┆ 2026-10-14 ┆ 2026-05-14 ┆                        │
│ nwt                    ┆ 2,094 ┆ 1,031 ┆ si 1,063                              ┆        0 ┆ 2025-12-17 ┆ 2026-10-14 ┆ 2025-12-17 ┆                        │
│ gitnuke                ┆ 1,710 ┆ 1,549 ┆ gitclean 161                          ┆        0 ┆ 2026-04-14 ┆ 2026-10-14 ┆ 2026-07-30 ┆                        │
│ ic                     ┆   363 ┆   363 ┆                                       ┆      225 ┆ 2025-06-01 ┆ 2026-10-09 ┆ 2025-06-01 ┆                        │
│ update-aws-credentials ┆   218 ┆   218 ┆                                       ┆        0 ┆ 2024-03-05 ┆ 2025-11-13 ┆ 2025-06-01 ┆                        │
│ aa                     ┆    26 ┆    26 ┆                                       ┆        0 ┆ 2025-09-17 ┆ 2026-07-30 ┆ 2025-09-17 ┆ /usr/bin/aa runs first │
│ goup                   ┆     0 ┆     0 ┆                                       ┆        0 ┆ -          ┆ -          ┆ 2025-08-26 ┆                        │
└────────────────────────┴───────┴───────┴───────────────────────────────────────┴──────────┴────────────┴────────────┴────────────┴────────────────────────┘

Never used, old (added 90 or more days ago):
  goup
  htmlboard
  sirn
Never used, new (added less than 90 days ago):
  faulte (added 2026-09-18)
  occ (added 2026-08-14)
Idle (no use in the last 180 days):
  update-aws-credentials (218 uses, last use 2025-11-13)
  repotidy (105 uses, last use 2025-05-15)

History: 347,212 rows. 4,385 not counted (exit 127). 13 did not parse (wdid --unparsed prints them).
Shell: 276 aliases, 1,267 functions (24 did not parse).
```

The excerpt leaves out rows of the table and entries of the groups. The run was before `wdid` named its workspace, thus it has no `Workspace:` line. `si` is a shell function that runs `nwt -b <branch>`, so each `si` is a use of `nwt`.

## wdid defs: the aliases and the functions

`wdid defs` reports on each alias and each function of your interactive shell. Use it to find the definitions that you use, the definitions that you can remove, and the definitions that you forgot. The tools report shows an alias or a function only through a tool of the workspace that it runs. `wdid defs` shows each of your definitions, also an alias that runs `git` and a definition with zero uses.

A definition that the shell runs without a typed name, for example a `precmd` hook or the function of a widget that a key starts, gets the state "runs without typing" with its reason. It does not show in "Never used, old" or "Never used, new". See [What runs without typing](#what-runs-without-typing).

The report ends with the duplicates and the shadows: aliases with the same value, an alias and a function that do the same thing, an alias that your startup files define more than one time, an alias that hides a function, and a definition that hides a program. Each finding gives the use count of each name, so that you can choose which name to keep. See [Duplicates and shadows](#duplicates-and-shadows).

Each definition gets its origin: the file that defined it. By default, the text report shows only your own definitions. A shell with oh-my-zsh has hundreds of aliases and functions from its plugins and its `lib` files, and those are not yours. `--all` shows each definition, and groups the others by the file that defined them.

Each of your definitions also gets its added date: the date of the oldest commit that adds it to its file. A definition that you added last week and did not use yet goes into "Never used, new". It does not go into "Never used, old" with the definitions that you forgot two years ago. See [The added date](#the-added-date).

`wdid defs` reads the history and the shell definitions as the tools report does. It needs no cargo workspace, and it starts no `cargo` process. It starts `git` only to read the history of the files that defined your definitions. Thus it runs in any directory.

```bash
wdid defs
wdid defs --all
wdid defs --json
wdid defs --since 2026-01-01 --idle-days 90
wdid defs --new-days 30
```

### What counts

- A typed alias or a typed function. A zsh global alias counts in each word position where zsh expands it. A zsh suffix alias counts with its marker as its name (`*.md`).
- An alias at the start of the value of an alias. With `alias wtf='wt -f'` and `alias wt=cwt`, a typed `wtf` is a typed use of `wtf` and a use of `wt` through `wtf`.
- A function that a function calls, to any depth. With `myf() { helper "$@" }`, a typed `myf` is a typed use of `myf` and a use of `helper` through `myf`. The walk visits each function one time, thus a cycle stops.
- A function that an alias calls. With `alias g='myf --x'`, a typed `g` is a use of `myf` through `g`.

A use through other definitions names the definition that you typed. With `a` that calls `b` and `b` that calls `c`, a typed `a` gives `c` a use through `a`.

### What does not count

- An alias in the body of a function. zsh and bash expand each alias in a function body when they read the definition. Thus the body that `wdid` gets holds the value of the alias, not its name, and the alias gets no use from the function.
- A name in quoted text, a row with exit code 127, and a line that does not parse, as in the tools report.
- A function whose name starts with `_`. The completion system makes these functions by the hundred, and nobody types them. Only `--all` shows them. A call through such a function still counts: with `f() { _helper }` and `_helper() { g }`, a typed `f` is a use of `g` through `f`.

### What runs without typing

zsh and bash run some definitions when nobody types their names. The history has no row for these runs. Thus `wdid` asks the shell for each such start. Each definition that a start reaches gets the state "runs without typing" and its reasons. Such a definition does not show in "Never used, old", in "Never used, new", or in "Idle", whatever its uses. Its typed uses still count in the table.

The starts of zsh:

- **A hook function.** The functions `precmd`, `preexec`, `chpwd`, `periodic`, `zshaddhistory`, and `zshexit`, and each name in the arrays `precmd_functions` thru `zshexit_functions`. `add-zsh-hook` fills these arrays. The reason is the hook, for example `precmd hook`.
- **A trap function.** `TRAPINT`, `TRAPEXIT`, and each other `TRAP` name of a signal in `$signals`. The reason is the signal, for example `INT trap`. A function such as `TRAPPED` is not a trap, because `PED` is not a signal.
- **The handler of a command that zsh does not find**, `command_not_found_handler`. The reason is `command not found`.
- **The function of a widget that a key starts.** `zle -lL` gives the function of each widget, and `bindkey -M <keymap> -L` gives the keys of each keymap. The reason is the widget and its keys, for example `widget atuin-search, key ^R`. A key in two keymaps is one key. The space key shows as `" "`.
- **The function of a special widget**, which zle runs at an event of its own: `zle-line-init`, `zle-line-finish`, `zle-keymap-select`, `zle-isearch-exit`, `zle-isearch-update`, `zle-line-pre-redraw`, and `zle-history-line-set`. A widget that `add-zle-hook-widget` adds to one of them runs at the same event. The reason is the special widget, for example `widget zle-line-init`.

The starts of bash:

- **`PROMPT_COMMAND`**, a text or an array. The reason is `PROMPT_COMMAND`.
- **The code of a trap**, from `trap -p`. The reason is the signal without `SIG`, for example `EXIT trap`. `wdid` lists the traps before it removes the `DEBUG` trap for its own script.
- **The command of a `bind -x` key**, from `bind -X`. The reason is the key, for example `bind -x, key \C-x\C-r`. bash has `bind -X` from version 4.3 on. The bash of macOS is 3.2, thus it gives no key.

`wdid` reads the code of a bash start as a typed line. Each function and each alias that the code names runs, also a function that such an alias calls.

Each function that a start runs passes its reason to each function that it calls, to any depth. The reason then names the definition that the start runs, for example `precmd hook, through omz_termsupport_precmd`. The walk visits each function one time, thus a cycle stops. A function whose name starts with `_` passes its reason too, also when the report does not show it.

A widget function that no key starts gets the reason `widget, no key`. Only a typed `zle` call or `execute-named-cmd` starts it. Thus it keeps the state that its uses give, and it can show in "Never used, old" or in "Never used, new" with that reason.

`wdid` does not find these starts:

- A function in a prompt string, for example `$(git_prompt_info)` in `PROMPT` with `prompt_subst`.
- A zsh trap that `trap 'code' SIGNAL` sets. Only a `TRAP` function counts in zsh.
- The bash function `command_not_found_handle`.

The groups of a run with a `precmd` hook, its callee, a widget with a key, and a widget with no key:

```text
Never used, old (added 90 or more days ago):
  lonelyfn (function, widget, no key)
Never used, new (added less than 90 days ago): none
Idle (no use in the last 180 days): none
Runs without typing:
  precmd (function, precmd hook)
  prompt_helper (function, precmd hook, through precmd)
  searchfn (function, widget history-search, key ^R)
```

### The origin and my definitions

The origin of an alias is `file:line`. The origin of a function is its file.

- **A zsh function.** zsh keeps the file of each function in `$functions_source`. A function from an `eval` gets the file that holds the `eval`. A function from `source <(…)` gets `/dev/fd/N` on macOS and `/proc/self/fd/N` on Linux. `wdid` loads each autoloaded function first, and a loaded function gets its file too. For a function whose name starts with `_`, `autoload -Ur` finds the file and loads no body.
- **A zsh alias.** zsh keeps no origin for an alias. Thus `wdid` starts zsh with `ZDOTDIR` set to a new temporary directory. The `.zshenv` of that directory defines a shell function named `alias`. For each definition, the function records the file and the line of the call (`$funcfiletrace`), and then it runs `builtin alias "$@"`. Then the file sets `ZDOTDIR` back to its value in your environment, or removes it when your environment has none, and it sources your real `.zshenv`. zsh then reads your other startup files from your real `ZDOTDIR`, also when your `.zshenv` changes `ZDOTDIR`. Before `wdid` lists the aliases, it removes the function. The temporary directory has a unique name, and `wdid` removes it after the run, also after an error or a timeout.
- **An alias from `builtin alias`.** This command goes around the function, thus its origin is unknown.
- **bash.** `shopt -s extdebug` and `declare -F` give the file of each function. bash keeps no origin for an alias, thus the origin of each bash alias is unknown.

An origin that is not an absolute path is unknown, for example `(eval)`, or `environment` for a bash function from the environment.

A definition is mine when its origin is unknown, when its file is under `$ZSH_CUSTOM`, or when its file is under `$HOME` and not under the oh-my-zsh directory (`$ZSH`). `wdid` reads `HOME`, `ZSH`, and `ZSH_CUSTOM` from the shell, after your startup files ran. Thus:

- A definition in `~/.zshrc`, in a file under `$HOME` that `~/.zshrc` sources, or in `$ZSH_CUSTOM` is mine.
- A definition that an `eval` in `~/.zshrc` makes is mine, for example a function from `eval "$(tsm shell-init)"`. Your file chose to run it.
- A definition with an unknown origin is mine, so that the default report never hides it. zsh itself defines the aliases `run-help` and `which-command`, which have no file.
- A definition from `$ZSH`, from `/usr/share/zsh`, from `/dev/fd` or `/proc/self/fd`, or from a different file outside `$HOME` is not mine. A definition from `source <(tsm shell-init)` is in `/dev/fd` on macOS and in `/proc/self/fd` on Linux, thus it is not mine.

### The added date

The added date of a definition is the date of the oldest commit that adds a line that defines its name to its origin file. Only your definitions get an added date. Each other definition shows `unknown`.

`wdid` reads the history of each origin file one time, with its full diff (`git log --follow --patch`). It finds each added line that defines a name:

- An alias line starts with `alias`, then options such as `-g` and `-s`, then one or more `name=value` words. Each such word defines a name, thus `alias gs='git status' gd='git diff'` defines `gs` and `gd`. A word with no `=` defines nothing. The words end at the first operator or comment, thus `alias s1=x; s2=y` defines only `s1`. Blanks at the start of the line do not count. With `-s`, each name is a suffix alias (`*.md`). The quotes in a name do not count, thus `alias 'll=ls -l'` defines `ll`. The shell expands an unquoted brace list first, thus `alias -s {md,txt}=glow` defines `*.md` and `*.txt`. A name that holds an expansion, a glob, or a sequence such as `{1..3}` defines nothing. The value of a line that opens a quote and does not close it goes on to the next line, and the read closes the quote at the end of the line. Thus `alias a=1 b='x` defines `a` and `b`. When a different construct stays open, only the text up to the first `=` counts. Thus `alias x="$(date` defines `x`.
- A function line is `name()`, `name ()`, or `function name`. A line that starts with `alias` and defines no alias can still be a function line, thus `alias () {` defines the function `alias`.

An alias and a function with the same name each get the date of their own line. The three kinds of alias share their dates, thus an alias that becomes a global alias keeps its date. When the history adds a name two times, for example after a removal, the oldest commit gives the date. `--follow` reads the history through each rename of the file.

Each origin file gets the history of the first source that applies:

1. **yadm.** The file is under `$HOME`, and yadm tracks it. `yadm introspect repo` gives the git directory of yadm. `git` runs with that git directory and with `$HOME` as the work tree.
2. **A yadm alternate.** The file is under `$HOME`, yadm does not track it, and yadm tracks one or more files `<file>##<condition>`. For example, yadm renders `~/.zshrc` from `~/.zshrc##template.default`, and only the template is tracked. `wdid` reads the history of each tracked alternate, and the oldest date of a name wins. A template and its rendered file have different line numbers, thus `wdid` matches the text of each line, not its number.
3. **A git work tree.** `git` runs in the directory of the file and finds its repository there. When the file is a symbolic link, `git` runs in the directory of the file that the link names. Thus a `~/.zshrc` that links into a dotfiles repository gets the dates of that repository.

If `yadm` is not installed, or if it fails, `wdid` skips the first two sources. A file that no source tracks gives no added date, for example a file outside each repository or a definition from `/dev/fd`. Some definitions have no added date for a different reason:

- A definition with an unknown origin has no file.
- A definition that an `eval` makes has no line that defines it in its file.
- A definition that is not yours gets no added date.

The report shows `unknown` for each of them. When such a definition never ran, it goes into "Never used, old", so that it never looks new by mistake.

`wdid` starts one `git log` for each origin file of your definitions, not one for each definition. A file with two tracked yadm alternates costs one `git log` for each alternate. When an origin file is under `$HOME`, `wdid` also starts one `yadm introspect repo` and one `git ls-files` for the whole run. Each `git` process sheds the inherited git environment before `wdid` names its git directory. Thus a `GIT_DIR` that a git hook exports does not redirect the read.

### The report

Three header lines start the report. The first line gives the history rows, the rows with exit code 127, and the rows that did not parse. The second line gives the shell, the number of aliases, and the number of functions. The third line gives the number of my definitions and the number of the others.

The table has one row for each of my definitions, the most used first:

- `Name`: the name. A suffix alias has its marker (`*.md`).
- `Kind`: `alias`, `global alias`, `suffix alias`, or `function`.
- `Uses`: the typed uses plus the uses through other definitions.
- `Typed`: the uses where you typed the name.
- `Through`: the definitions that gave the other uses, each with its count. When `COLUMNS` or the terminal gives a width, a cell longer than 30 columns wraps. With no width, the cell is one line.
- `First use` and `Last use`: the dates of the first and the last counted use.
- `Added`: the added date, or `unknown`. See [The added date](#the-added-date).
- `Origin`: the origin, with `~` for your home directory: `file:line` for an alias, the file for a function, or `-` when the origin is unknown.
- `Definition`: the value of an alias, or the first line of a function body. The cell is one line. When `COLUMNS` or the terminal gives a width, `wdid` cuts the cell to fit that width and ends it with `…`.

An alias and a function can have the same name. They are two rows.

With `--all`, the table of my definitions gets the heading `Mine` and a count. After it, the report has one table for each file that defined the others, in path order. The heading of each table is the file and its count of definitions, for example `~/.oh-my-zsh/plugins/git/git.plugin.zsh: 208 definitions`. The tables also hold the functions whose names start with `_`. Each completion function has a file of its own, thus a shell with the completion system gives one table for each completion function.

Four groups follow the tables:

- **Never used, old.** The definitions with zero uses whose added date is `--new-days` days ago or more, or unknown, each with its kind. These are the candidates to delete.
- **Never used, new.** The definitions with zero uses whose added date is less than `--new-days` days ago, each with its kind and its added date. They have had no time yet.
- **Idle.** The definitions whose last use is older than `--idle-days` days, each with its kind, its uses, and the date of its last use, but not a definition that runs without typing.
- **Runs without typing.** The definitions that the shell runs without a typed name, each with its kind and its reasons. `; ` divides two reasons. See [What runs without typing](#what-runs-without-typing).

A definition that runs without typing is in none of the first three groups. A widget function that no key starts ends its entry in "Never used, old", in "Never used, new", or in "Idle" with its reason, `widget, no key`.

Without `--all`, the four groups hold only my definitions. With `--all`, they hold each definition.

The group `Duplicates and shadows` ends the report. See [Duplicates and shadows](#duplicates-and-shadows).

### Duplicates and shadows

Over time, a shell gets definitions that do the same thing as other definitions, and names that hide other names. Each entry of the group `Duplicates and shadows` is one finding. It gives each name of the finding with its kind, its origin, and its uses. `wdid` finds five kinds:

1. **Same expansion.** Two or more aliases have the same value, after `wdid` splits each value into words as the shell does. Thus `git  status` and `'git' status` are the same value as `git status`. A quoted word is not the expansion with the same text. For example, `echo '$HOME'` is not the same value as `echo $HOME`, and `ls '*.c'` is not the same value as `ls *.c`. A regular alias and a global alias are never in one finding. A suffix alias is never in a finding of this kind, because each suffix names different files.

   ```text
   Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
   ```

2. **An alias and a function that do the same thing.** The body of the function is one simple command whose last argument is `"$@"` or `"${@}"`. The other words of that command are the words of the value of the alias. A brace group around the command is the same command. A pipe, a list, or a redirect makes a different command.

   ```text
   Alias and function (git log): gl (alias, ~/.zshrc:7, 0 uses), glog (function, ~/.zshrc, 1 use)
   ```

   An entry of the first two kinds gives the shared words as the shell reads them. A word that needs quotes shows in single quotes, for example `echo 'x y'`. Thus the words `echo` and `x y` do not look like the words `echo`, `x`, and `y`. A control character shows as an escape such as `\n`, so that the entry stays on one line.

3. **Defined more than one time.** Your startup files define an alias name two or more times. The finding gives each `file:line` in order, and the last one is in effect. The wrapper function `alias` records each definition (see [The origin and my definitions](#the-origin-and-my-definitions)). Two definitions at the same `file:line` count one time, for example from a file that your startup files source two times. Each definition at an unknown place counts, because `wdid` cannot tell if two unknown places are one place. zsh keeps only the last definition of a function, and bash keeps no origin for an alias. Thus this kind covers zsh aliases only.

   ```text
   Defined 2 times: ll (alias, 4 uses) at ~/.oh-my-zsh/lib/directories.zsh:30, ~/.zshrc:12 (in effect)
   ```

4. **An alias hides a function.** An alias and a function have the same name. zsh expands the alias first in command position, thus a typed name never starts the function. An alias whose value starts with its own name is not a finding, because zsh does not expand that alias again: `alias y='y --color'` runs the function `y`.

   ```text
   Alias hides function: x (alias, ~/.zshrc:9, 0 uses), x (function, ~/.zshrc, 5 uses)
   ```

5. **A definition hides a program.** The name of an alias or a function is also the name of a program on the `PATH` of the shell. The shell finds the program after your startup files ran: zsh through `$commands`, bash through `type -P`. A name that is also a builtin of the shell is not a finding, because the builtin hides the program already. For example, macOS has `/usr/bin/cd`, and the builtin `cd` runs first. A wrapper is not a finding either:
   - an alias whose value starts with its own name, for example `ls='ls -G'`
   - an alias whose value runs its own name through `command`, for example `ls='command ls --color'`
   - a function whose body runs the program through `command <name>`, for example `grep() { command grep --color=auto "$@" }`

   ```text
   Hides a program (/bin/cat): cat (function, ~/.zshrc, 12 uses)
   ```

By default, the group shows only a finding that holds one or more of your definitions. For example, two aliases with the same value in an oh-my-zsh plugin show only with `--all`. A finding of the kind "Defined more than one time" is also yours when one of its places is in your files. An example is an alias of your `~/.zshrc` that a plugin defines again later. A function whose name starts with `_` takes part only with `--all`, as in the table. The `--json` document holds each finding in `findings`, also with no `--all`.

### Options of wdid defs

- `--since <YYYY-MM-DD>`: Count only the rows from this date on. A row on this date counts.
- `--all`: Show each definition. The text report also shows the others, grouped by the file that defined them, and the functions whose names start with `_`. The group `Duplicates and shadows` shows each finding, also a finding that holds none of your definitions.
- `--json`: Print the report as one JSON document. `definitions` holds each definition, also the ones with zero uses and the ones that are not mine, and its `definition` is never cut. Each entry has `origin` and `mine`. `origin` holds `file` and `line`, or it is `null` when the origin is unknown. A function has no line, thus its `line` is `null`. `shell.mine` and `shell.others` give the two counts. Each entry has `added`, the added date, or `null` when it is unknown. Each entry has `reasons`, the text of each of its reasons as the text report writes it. The list is empty for most entries. `never_used_old`, `never_used_new`, `idle`, and `runs_without_typing` hold the name and the kind of each entry of the four groups, also the entries that are not mine. `new_days` gives the value of `--new-days`. `findings` holds each finding of [Duplicates and shadows](#duplicates-and-shadows), also a finding that holds none of your definitions. Each finding has `kind` (`same_expansion`, `alias_and_function`, `defined_more_than_once`, `alias_hides_function`, or `hides_program`), `mine`, and `definitions`, with the `name`, `kind`, `origin`, `uses`, and `mine` of each definition. The `mine` of a finding is true when one of its definitions or one of its places is yours, thus it can be true while the `mine` of its definition is false. `words` holds the shared words of the first two kinds. Each word is as the shell reads it, in single quotes when it needs them. `places` holds each place of `defined_more_than_once` (an origin, or `null` when it is unknown), and `program` holds the path of `hides_program`. A field that a kind does not use is an empty list or `null`. With `--all`, the document also holds the functions whose names start with `_`.
- `--new-days <DAYS>`: A definition that never ran is new when its added date is less than this many days ago. Defaults to 90, as in the tools report.
- `--idle-days <DAYS>`: A definition is idle when its last use is older than this. Defaults to 180.

The options of the tools report (`--repo`, `--no-shell`, `--unparsed`) do not apply. An option of the tools report before `defs` is a usage error, also `--new-days` and `--idle-days`. Give them after `defs`.

### Example of wdid defs

A run on 2026-11-26 on a small history, with a stand-in of oh-my-zsh in `~/.oh-my-zsh`. Its git plugin defines `gst` and `gco`. zsh itself defines `run-help` and `which-command`. yadm tracks `~/.zshrc##template.default`, and a commit added the alias `fresh` to it on 2026-11-20.

```text
History: 14 rows. 1 not counted (exit 127). 0 did not parse.
Shell: /bin/zsh, 10 aliases, 3 functions (0 did not parse).
Definitions: 11 mine, 2 others (--all shows the others).

┌───────────────┬──────────────┬──────┬───────┬─────────┬────────────┬────────────┬────────────┬────────────┬─────────────────────────┐
│ Name          ┆ Kind         ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added      ┆ Origin     ┆ Definition              │
╞═══════════════╪══════════════╪══════╪═══════╪═════════╪════════════╪════════════╪════════════╪════════════╪═════════════════════════╡
│ wt            ┆ alias        ┆    4 ┆     1 ┆ wtf 3   ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:2 ┆ cwt                     │
│ gs            ┆ alias        ┆    3 ┆     3 ┆         ┆ 2026-11-20 ┆ 2026-11-22 ┆ 2024-02-10 ┆ ~/.zshrc:3 ┆ git status              │
│ wtf           ┆ alias        ┆    3 ┆     3 ┆         ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:4 ┆ wt -f                   │
│ *.md          ┆ suffix alias ┆    1 ┆     1 ┆         ┆ 2026-11-24 ┆ 2026-11-24 ┆ 2025-07-01 ┆ ~/.zshrc:5 ┆ glow                    │
│ G             ┆ global alias ┆    1 ┆     1 ┆         ┆ 2026-11-23 ┆ 2026-11-23 ┆ 2025-07-01 ┆ ~/.zshrc:6 ┆ | grep                  │
│ helper        ┆ function     ┆    1 ┆     0 ┆ myf 1   ┆ 2026-11-25 ┆ 2026-11-25 ┆ 2025-03-15 ┆ ~/.zshrc   ┆ echo "helping $1"       │
│ myf           ┆ function     ┆    1 ┆     1 ┆         ┆ 2026-11-25 ┆ 2026-11-25 ┆ 2025-03-15 ┆ ~/.zshrc   ┆ helper "$@"             │
│ oldfn         ┆ function     ┆    1 ┆     1 ┆         ┆ 2026-03-21 ┆ 2026-03-21 ┆ 2023-11-02 ┆ ~/.zshrc   ┆ tar czf backup.tgz "$@" │
│ fresh         ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ 2026-11-20 ┆ ~/.zshrc:7 ┆ git switch -            │
│ run-help      ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown    ┆ -          ┆ man                     │
│ which-command ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown    ┆ -          ┆ whence                  │
└───────────────┴──────────────┴──────┴───────┴─────────┴────────────┴────────────┴────────────┴────────────┴─────────────────────────┘

Never used, old (added 90 or more days ago):
  run-help (alias)
  which-command (alias)
Never used, new (added less than 90 days ago):
  fresh (alias, added 2026-11-20)
Idle (no use in the last 180 days):
  oldfn (function, 1 use, last use 2026-03-21)
Runs without typing: none

Duplicates and shadows:
  Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
```

The same run with `--all` adds a table for the git plugin after the table of my definitions. The definitions of the plugin are not mine, thus their added date is `unknown`. This excerpt leaves out rows of the first table:

```text
Definitions: 11 mine, 2 others.

Mine: 11 definitions
┌───────────────┬──────────────┬──────┬───────┬─────────┬────────────┬────────────┬────────────┬────────────┬─────────────────────────┐
│ Name          ┆ Kind         ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added      ┆ Origin     ┆ Definition              │
╞═══════════════╪══════════════╪══════╪═══════╪═════════╪════════════╪════════════╪════════════╪════════════╪═════════════════════════╡
│ wt            ┆ alias        ┆    4 ┆     1 ┆ wtf 3   ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:2 ┆ cwt                     │
└───────────────┴──────────────┴──────┴───────┴─────────┴────────────┴────────────┴────────────┴────────────┴─────────────────────────┘

~/.oh-my-zsh/plugins/git/git.plugin.zsh: 2 definitions
┌──────┬───────┬──────┬───────┬─────────┬────────────┬────────────┬─────────┬───────────────────────────────────────────┬──────────────┐
│ Name ┆ Kind  ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added   ┆ Origin                                    ┆ Definition   │
╞══════╪═══════╪══════╪═══════╪═════════╪════════════╪════════════╪═════════╪═══════════════════════════════════════════╪══════════════╡
│ gst  ┆ alias ┆    2 ┆     2 ┆         ┆ 2026-11-26 ┆ 2026-11-26 ┆ unknown ┆ ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1 ┆ git status   │
│ gco  ┆ alias ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown ┆ ~/.oh-my-zsh/plugins/git/git.plugin.zsh:2 ┆ git checkout │
└──────┴───────┴──────┴───────┴─────────┴────────────┴────────────┴─────────┴───────────────────────────────────────────┴──────────────┘

Never used, old (added 90 or more days ago):
  gco (alias)
  run-help (alias)
  which-command (alias)
Never used, new (added less than 90 days ago):
  fresh (alias, added 2026-11-20)
Idle (no use in the last 180 days):
  oldfn (function, 1 use, last use 2026-03-21)
Runs without typing: none

Duplicates and shadows:
  Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
```

One entry of the `--json` document:

```json
{
  "name": "wt",
  "kind": "alias",
  "definition": "cwt",
  "uses": 4,
  "typed": 1,
  "through": [{ "name": "wtf", "uses": 3 }],
  "first_use": "2026-11-23",
  "last_use": "2026-11-25",
  "added": "2024-02-10",
  "classification": "used",
  "origin": { "file": "/Users/me/.zshrc", "line": 2 },
  "mine": true,
  "reasons": []
}
```

`kind` is `alias`, `global_alias`, `suffix_alias`, or `function`. `classification` is `used`, `idle`, `never_used_old`, `never_used_new`, or `runs_without_typing`.

The one entry of `findings` in the same document:

```json
{
  "kind": "same_expansion",
  "mine": true,
  "definitions": [
    { "name": "gs", "kind": "alias", "origin": { "file": "/Users/me/.zshrc", "line": 3 }, "uses": 3, "mine": true },
    {
      "name": "gst",
      "kind": "alias",
      "origin": { "file": "/Users/me/.oh-my-zsh/plugins/git/git.plugin.zsh", "line": 1 },
      "uses": 2,
      "mine": false
    }
  ],
  "words": ["git", "status"],
  "places": [],
  "program": null
}
```

## Install

```bash
cargo install --git https://github.com/timmattison/tools wdid
```
