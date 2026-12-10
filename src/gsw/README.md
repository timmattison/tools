# gsw (git status watch)

- Compact pretty output of branch state: a self-refreshing live watch on a TTY, and a single
  render when its output is piped or `--one-shot` is given — so it needs no `viddy`/`watch`
  wrapper, but still works under one. Shows branch, ahead/behind, working-tree changes, and
  a `git log --oneline` tail. The log fills the rows that the header and the file list leave,
  so a tall window shows more history. A blue `▎` in the left column of a log row marks a commit
  that is only on the current branch: the commits that the ahead count counts. The mark goes
  by which commits the base cannot reach, not by row position. So a branch that merged its
  base marks its own commits and the merge, and not the commits that came in from the base.
  Other rows show a blank there, so the hashes stay aligned. The mark is a glyph, so it stays
  visible with no color and in piped output. A single render on a terminal leaves its last row free
  for the shell prompt, so the prompt does not push the header off the screen. `--log-lines N`
  caps the log at N rows. Under the live watch, a window that grows reads more commits, and it
  reads none when the history is already all on the screen. Ages use two units and get coarser as they grow — `5m23s`,
  `2h14m`, `3d12h`, `5y6mo` — so a repo untouched for years stays readable. Every age sits on
  the row of the thing it ages, a file or a commit, and each is shown exactly once: the newest
  commit's age is on the first log row, not also in the header (so `--no-log` takes the commit
  age off the frame too). An age gsw cannot compute — a commit timestamp ahead of the local
  clock, say — renders as `?` rather than `0s`. Respects
  `COLUMNS` and preserves colors under watch wrappers. Nothing it prints ever wraps: the age
  column is fixed-width by contract, and the header shrinks to fit by dropping the tracking
  ref's name and shortening the branch from the middle.
- A merge or rebase in progress adds one row between the header and the separator: `⚠ merge`,
  or `⚠ rebase 1/2` where `1/2` is git's own step progress. Either label picks up
  `· 1 conflict to resolve` (`· 2 conflicts to resolve`) while the working tree still has
  unmerged paths, and shows alone when it has none — a rebase stopped for `edit` or `reword`,
  say. When git's step-counter files are missing or unreadable the counts are dropped and the
  row reads just `⚠ rebase`, so the rebase is still surfaced. Interactive rebases and
  apply-backend rebases (`git rebase --apply`) all report as a rebase; cherry-pick, revert,
  bisect, and plain `git am` deliberately get no indicator. The row is cut to the terminal
  width rather than wrapped, and the label outranks the conflict clause for the columns
  available.
- Under the live watch, the separator under the header carries a refresh
  clock — `──── last refresh: 3m2s ago, next refresh: 15s ─────` — so you can tell at a glance
  whether the screen is still live. A change of a file refreshes it immediately. A read of a
  file is not a change, so an editor, a build, or a walk of gsw itself that only reads files
  refreshes nothing. A key paints its result at once, also while files continue to change.
  The filesystem watcher registers its directories on a thread of its own after the first
  frame, so `q`, Ctrl-C, and each other key act at once. On Linux, that registration walks the
  whole worktree, which takes about 2 seconds in a repository of 40,000 directories. A change
  made in that time shows when the registration ends.
  With nothing happening on disk it re-walks the repository every `--refresh-interval` seconds
  (default 60), which is what the countdown counts down to. The two halves add up to the wait the countdown is
  measuring: one interval while nothing else is pending, less when a filesystem change deferred
  through the cooldown pulls the next walk in, more when the duty-cycle budget pushes it out.
  `--refresh-interval 0` turns the timed refresh off, which removes the clock with it and leaves
  gsw purely event-driven. On a repository where a status walk is expensive, the 1% duty-cycle
  budget pushes the timed refresh out past the interval, and the countdown shows the longer wait
  rather than promising one it will not keep.
- Under the live watch, the right end of the header row shows whether the branch on the screen
  has an open pull request on GitHub:

  ```
  gsw ⌂ 1/4 • issue-681 • 3 commits ahead of main • ↑0 ↓0 origin/issue-681        PR #690
  ```

  | State | Text | Style |
  | --- | --- | --- |
  | One open pull request | `PR #690` | green, bold |
  | Two or more open pull requests | `PR #690 +1` (the lowest number, then the count of the others) | green, bold |
  | No open pull request | `no PR` | dim |
  | No answer yet, or the last lookup failed | `PR ?` | dim |

  A draft pull request counts as open, and the text carries the meaning without color. The pull
  request is the one whose head is the branch that `branch.<name>.merge` names, in the repository
  of the remote of the branch. A branch that tracks nothing asks about its own name, in the
  remote that `p` pushes a new branch to. gsw asks through `gh api` with REST and an `ETag`, so
  an answer that did not change costs nothing against the GitHub rate limit. It asks after the
  first frame, at each timed refresh, when `r` refreshes, and when the branch or the worktree on
  the screen changes — never because of a filesystem event, so a build that writes many files
  sends no requests. One lookup runs at a time, on a thread of its own, for at most 10 seconds,
  and the screen never waits for it. A rate limit shows `PR ?` and stops the lookups until GitHub
  lets them start again. The name of the branch outranks the indicator: in a pane too narrow for
  both, the indicator goes. One-shot mode, `--no-pr`, a machine with no `gh` on `PATH`, a
  detached HEAD, and a remote that is not on GitHub show no indicator, and the header is then
  the same as before. `GH_HOST` names one more GitHub host, for GitHub Enterprise.
- Watch-mode keys: `q` or Ctrl-C quits, `r` forces an immediate refresh, `p` pushes the
  current branch, `P` pushes it without the `pre-push` hook, `G` opens the pull request of the
  branch (or the issue the branch names when
  there is no pull request), `T` puts the number of the pull request of the branch on the
  zellij tab title, `R` rebases the branch onto the base
  and pushes it, `M` merges the base into the branch and pushes it, `m` measures a rebase and
  a merge against the default branch, and the arrow keys move the watch between the worktrees
  of the repository. Ctrl-C quits from anywhere, including while a push is in flight.
- `p` always asks first, and the question names the branch, the remote, and how much is going —
  so what you confirm is what runs. If the checkout moves in another pane between the question
  and your answer, the push is refused rather than redirected at the branch that is there now:
  gsw says the branch changed and you press `p` again for a question about the new one.
  A branch that is **not on the remote yet** gets a different,
  yellow confirmation (`Create new remote branch origin/my-branch?`) rather than the routine
  `Push 3 commits to origin/my-branch?`, because creating a branch on a shared remote is not the
  same act as moving one that is already there. Answer with `y`/Enter or `n`/Esc. A branch that
  is already fully pushed says so instead of asking. In a pane too short to draw the question in
  — one row, all of which the frame keeps — `p` asks nothing at all rather than asking invisibly,
  and the keys go on meaning what they mean everywhere else, so Enter can never confirm something
  you were not shown; make the pane taller and press `p` again. A pane resized down to that size
  with a question already up drops the question for the same reason.
  - An untracked branch is published with `git push -u`, so the upstream is recorded and the
    header's tracking segment appears; a tracked one runs a bare `git push` and lets git supply
    the remote and refspec. The remote for a new branch is `remote.pushDefault` if set, else the
    only remote whatever it is called, else `origin` — and gsw refuses rather than guess when a
    repository has several remotes and none of them settles it. `p` never force-pushes.
  - `P` (Shift+p) does the same push with `git push --no-verify`, so the `pre-push` hook of the
    repository does not run. Use it when you know that the hook is not necessary for one push,
    and you do not have to leave gsw for a shell. `P` asks first, as `p` does, and its question
    is yellow and names the skipped hook: `Push 3 commits to origin/my-branch without the
    pre-push hook?`, or `Create new remote branch origin/my-branch without the pre-push hook?`
    for a branch that is not on the remote yet, which then gets
    `git push --no-verify -u <remote> <branch>`. The notice says `Pushing without the pre-push
    hook…`, and the report says `Pushed 3 commits to origin/my-branch, pre-push hook skipped
    (12s ago)`, so you can see after the push which kind of push ran. `P` refuses in the same
    cases as `p`, with the same messages, and a `P` while a run is in flight does nothing. All
    the other guarantees of `p` stay: the branch check, the detached child, the shed `GIT_`
    environment, the live window, and no force push. `--no-verify` skips only the local hook.
    Server-side hooks and branch protection still apply.
  - While the push runs, gsw shows what it says. A `Pushing… (1m12s)` notice reports how long
    the push has taken. Up to six rows under it carry the newest output from git and from any
    `pre-push` hook. The rows are indented and dimmed, because they are another program speaking
    inside gsw's frame. Each row arrives as the hook writes it, not when the hook finishes — so
    a hook that builds and tests a workspace shows its progress rather than leaving the screen
    frozen. A hook that prints faster than the screen can be read does not hold the frame
    either: the pane repaints about four times a second for as long as output keeps coming,
    rather than once when it stops. A short pane drops the oldest rows and keeps the notice.
    Tabs become spaces and color escapes are removed, so no row can wrap the pane or repaint
    gsw's own colors. A progress bar that redraws itself with a carriage return shows its newest
    state on one row, rather than every state pasted together.
  - The push runs off the render thread, so the countdown, the ages, and resizes keep working
    while it is in flight, and a second `p` cannot start an overlapping push. git's own error
    text is shown under the frame in red (up to three rows, `hint:` advice dropped first, and
    fewer rows still on a pane too short to spare three — the frame always keeps a row) and
    stays there until you press a key. Those are the **last** three lines, not the first: a
    `pre-push` hook prints its whole run before it fails and git adds its verdict after, so the
    reason a push failed is at the end of what was said. A plain rejection reads the same either
    way, because git writes exactly three non-hint lines for one. The one exception is a
    `CONFLICT` line of git: it keeps a row above the last line, because it names the file that
    conflicted. A push that succeeds re-walks the repository immediately, so the ahead/behind
    arrows match what just happened. Nothing the push runs can prompt at the terminal — it would
    be reading the same keystrokes gsw is. The push is started detached from the terminal — its
    own session on Unix, no inherited console on Windows — so nothing in its process tree can
    reach the keyboard gsw is reading, not git, not ssh, and not anything below them: an HTTPS
    remote that wants a password, a passphrase-protected key with no agent, and an unknown host
    key all fail fast and say so under the frame instead of hanging behind a question gsw never
    drew. Credential helpers and a GUI askpass still work — neither needs the terminal.
  - **The push goes to the repository on the screen, whatever gsw was started from.** git obeys
    the environment before it obeys the directory it was pointed at. So a gsw started from
    inside a pre-commit hook would otherwise push the repository being committed to. The push
    gets no `GIT_` variable out of gsw's own environment, and neither does the check that reads
    which branch is checked out. The rule there is the prefix and never a list of names. That
    check is why the rule matters more here than anywhere else: it refuses a push whose branch
    changed since the question. A check that reads the same wrong repository as the push agrees
    with itself, and refuses nothing — which is worse than no check, because it reports
    success. The six variables you state on purpose stay: `GIT_CONFIG_GLOBAL`,
    `GIT_CONFIG_SYSTEM`, `GIT_SSH`, `GIT_SSH_COMMAND`, `GIT_ASKPASS` and `GIT_TERMINAL_PROMPT`.
    So your key and your identity still reach the remote. A pre-commit hook exports none of
    those. Your shell or direnv does. After that sweep gsw sets `GIT_TERMINAL_PROMPT=0`, so its
    own value wins over yours.
  - Everything gsw says itself goes away on its own: `Pushed 3 commits to origin/my-branch
    (12s ago)` counts up in place, fades toward black as it goes, and takes itself off the
    screen after a minute — the frame gets the row back with no key pressed. Refusals
    (`origin/my-branch is already up to date (7s ago)`) age and expire the same way, because
    they describe the repository as it stood when `p` was pressed. **git's error text is the
    exception and does not expire**: it is something to read and act on, so it waits for a key
    the way it always has. The fade is the 24-bit gradient the commit log uses, under the same
    `--truecolor`/`--no-truecolor` control; without truecolor the message simply dims halfway
    through its life instead.
- `G` opens the pull request of the branch. Where the branch has no pull request, `G` opens the
  issue that the branch names — `issue-475` names issue 475. The commands that find these pages
  are yours, not gsw's: `G` runs them in your own interactive shell, with the work tree as their
  current directory.
  - `GSW_PR_COMMAND` holds the command that `G` runs first, and it defaults to `ggsp`.
    `GSW_ISSUE_COMMAND` holds the command that `G` runs second, and it defaults to `ggs`. This
    repository ships neither one. The defaults are the names these plans are written with.
  - **The first command that exits 0 completes the press.** Where the pull request command exits
    with a different status, gsw runs the issue command in the same work tree. On a branch with
    no pull request, the first step always fails. That failure is the usual path and not an
    error, so gsw shows nothing of it: where the issue command opens the page, the frame gets no
    row. Where both steps fail, the row shows the last line of the issue command, because that
    line gives the last reason that no page opened.
  - Set a variable to an empty string to remove its step. An empty `GSW_PR_COMMAND` gives the `G`
    of earlier versions, which opens the issue. An empty value in both variables turns the key
    off, which is also what to do if you have neither command.
  - **Each value is a whole command line, so it can carry arguments.**
    `GSW_ISSUE_COMMAND='gh issue view --web'` works, the way `WN_START_COMMAND` takes
    `gh issue develop`. gsw asks your shell about the first word and runs the whole line, so
    the first word is the part that has to exist and everything after it is yours: the shell
    reads those arguments the way it reads arguments at an interactive prompt.
  - Each command is usually a shell function, and a function lives only inside a shell. So gsw
    asks your shell once, at startup, about each command, with
    `$SHELL -ic 'command -v <first word>'` —
    `command -v` reports a function and an alias in both bash and zsh, and `-i` is what makes
    the rc file load. Each answer arrives on the watch loop's own channel, so nothing waits for
    it: until one comes, `G` does nothing. An rc file that never returns is given five seconds,
    after which the command is treated as absent and the whole process group of that shell is
    killed — the shell itself and anything it started, because an rc file that hangs hangs
    inside some command it ran, not inside a builtin. So a slow rc file cannot leave a process
    behind for the life of the session.
  - **Where only one of the two commands exists, `G` runs that command alone.** A shell that has
    `ggs` but not `ggsp` thus keeps the `G` of earlier versions.
  - **Where neither command exists, `G` does nothing and says nothing** — the way an
    unbound key does. That is the one silent case the key has: every other outcome speaks.
    Because the question is asked once, a function you add to your rc file after gsw started
    needs a restart.
  - **On a remote shell, `G` asks once more.** The browser opens on the machine that runs gsw, and
    on a remote shell nobody sits at that machine — so the first `G` runs nothing and puts
    `remote shell — press G again to run ggsp, then ggs` under the frame, where the commands
    named are whatever the two variables hold. Where only one command exists, the message names
    only that command. The second `G` runs the steps, for as long as that message is on the
    screen. gsw decides once, at start, whether the shell is remote: it is remote when
    `SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY` is in the environment, or when a `mosh-server`
    stands above the process — mosh carries none of those variables into the shell it starts, so
    the process tree is the only place that says so. The message fades off the screen after a
    minute. Any other key takes the offer of the second press away, so a `G` a minute later asks
    again, and so does a `G` after any other key. The offer stands exactly as long as the message
    does, so a `G` pressed while a push owns the row offers nothing: that message waits for the
    row the way any other does, and the offer starts when it gets there. The limit is a
    multiplexer that starts its server as a daemon: that server reparents to PID 1, and the walk
    up the process tree stops there. gsw answers that for Zellij through the Zellij client, which
    keeps the chain. A session viewed through tmux reports whatever stands above the tmux server.
  - A press that opens a page costs the frame no row: the browser is the answer. A press that
    fails puts the last line of the last command that ran under the frame, where it waits for a
    key the way git's error text does — `ggs` refuses on a branch that names no issue, and that
    refusal is the whole reason no page opened. `G` works while a push runs, and a message that arrives then
    waits for the row rather than taking it from the push. A push takes minutes, so a second
    `G` can refuse while the first refusal is still waiting: the messages queue up, and each
    one takes the row in the order it arrived and waits for a key of its own. Four wait at
    most. Past that the message that arrives is the one dropped, because the first refusal
    says what went wrong and the ones after it repeat it. Each child gets no terminal, so it
    cannot read the keyboard gsw reads, and it gets no `GIT_` variable out of gsw's own
    environment, so it cannot be aimed at another repository. The rule there is the `GIT_`
    prefix and never a list of names: `GIT_DIR` aims git elsewhere, and so do `GIT_COMMON_DIR`
    and `GIT_CEILING_DIRECTORIES`, while `GIT_CONFIG_PARAMETERS` sets any key at all. The six
    variables you state on purpose stay: `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM`, `GIT_SSH`,
    `GIT_SSH_COMMAND`, `GIT_ASKPASS` and `GIT_TERMINAL_PROMPT`. A pre-commit hook exports
    none of those. Your shell or direnv does.
  - A press gets a minute, and its two steps share that minute, so `G` never stays busy for
    more than 60 seconds. One run at a time is the rule, so a run that never ends would hold `G`
    for the rest of the session — and a key that does nothing and says nothing is exactly what
    an unbound key looks like. So after 60 seconds gsw stops waiting, says
    `ggsp has not finished after 60s` under the frame (it names the step that is still running,
    with the last line that command wrote after it, where there is one), and gives the key back.
    Where the first step is still running at that point, gsw does not start the second step:
    the first step can still open the pull request after the minute, and a second step then
    opens a second page.
  - **gsw stops waiting; it does not stop the command.** Your rc file is gsw's own question and
    gsw ends it — that shell and its whole process group — which is the five seconds above.
    The run is *your* command: a command that
    hands the page to `xdg-open` holds a browser in the foreground, and to end that process
    group is to close the page you asked for. So the command keeps running, and gsw only collects it
    when it ends. Your rc file cannot be what hangs a run, because the question above loaded the
    same rc file under its own five seconds.
  - The two output streams go to files rather than pipes. A pipe is read to its end, and the end
    arrives only when the last writer lets go — so a background child your command leaves behind
    would hold the run open long after your shell exited, which is the same held key by another
    road. A file has no such end to wait for.
- `m` measures, in gsw's own process, what `grind` and `grime` measure: a rebase of HEAD onto
  the default branch and a merge of that branch into HEAD. The default branch is `main`, else
  `master`, chosen by the same call both tools make. gsw does not need either tool on the `PATH`.
  - While the run is in flight, the bottom row says `Running grind and grime against main…`.
    That notice does not fade, and a key does not remove it, because it tells you that `m` does
    nothing now. One run at a time is the rule, so ten presses start one run. A question or a
    push in flight owns the row, so a run that starts then shows no notice.
  - When the run ends, one line takes the place of the notice and fades off the screen after a
    minute, like the result of a push: `main: rebase clean · merge clean`, or
    `main: rebase 3 hunks in 2 files, 2 stops · merge 1 hunk in 1 file`. The counts are conflict
    hunks, the number both tools report. The words for them come from `gitscratch`, so gsw,
    `grind`, and `grime` never name one number in two ways. The merge half names no stops,
    because a merge stops once or never. A dirty work tree adds `· uncommitted work not
    included`. A half that fails shows its reason and no number — `merge failed: <reason>` —
    and the other half still shows its result. The line is cut to the pane width and never
    wraps.
  - On the default branch itself, `m` runs no replay and says `on main — nothing to compare`. A
    repository with no default branch, or with no commit at HEAD, gets the reason as a fading
    line, and `m` works again at once. A detached HEAD is measured, as `grind` measures one.
  - The two replays run one after the other on a thread of their own, in the scratch worktrees
    of `gitscratch`: no hook runs, and your refs do not move. The replay is read-only for your
    repository, so `m` works while a push is in flight. A replay starts from HEAD, and `R` and
    `M` move HEAD, so `m` does nothing while one of them runs, and a run that one of them
    overlaps shows no line. A quit during a run shows
    `Waiting for grind and grime to finish…` and waits for the replay in flight to remove its
    scratch worktree. The second replay does not start. A scratch worktree that a quit abandoned
    would stay registered in your repository and point at a deleted directory.
- `R` rebases the branch onto the base and pushes it, and `M` merges the base into the branch
  and pushes it. They are the two answers to the behind count the header already shows. Neither
  act is gsw's own: each key runs one command that you supply, in your own interactive shell,
  with the work tree as its current directory, and that command pushes the branch itself once it
  has finished.
  - `GSW_REBASE_COMMAND` holds the command of `R` and defaults to `grp`. `GSW_MERGE_COMMAND`
    holds the command of `M` and defaults to `gmp`. This repository ships neither one: both are
    shell functions of one person, which is why each name is yours to set. Set a variable to an
    empty string to turn that key off, and gsw then asks no shell about it.
  - **The value is a whole command line**, as the value of `GSW_ISSUE_COMMAND` is, so it can
    carry arguments. gsw asks your shell about the first word and runs the whole line.
    **gsw puts the base on the end of that line as one quoted word**, so `grp --fork-point` runs
    `grp --fork-point 'main'`. The base goes on the line because the question names it and what
    you confirm is what runs, and because `grp` and `gmp` fall back on `main`, which fails in a
    repository whose base is `master`. **A command that replaces `grp` or `gmp` must therefore
    take the base as its last argument.**
  - **Where the command does not exist, the key does nothing and says nothing** — the way `G`
    does, and the way an unbound key does. gsw asks your shell about the command of each key
    once, at startup, so a function you add to your rc file after gsw started needs a restart.
  - Each key asks first, and the question names the act, the branch, the base, how far behind it
    is, and the command: `Rebase issue-12 onto main (5 commits behind), then push with grp?`, or
    `Merge main (1 commit behind) into issue-12, then push with gmp?`. Answer with `y`/Enter, or
    with `n`/Esc/`q`. The hint names the act rather than the push, because the act is what Enter
    starts. **`p` never force-pushes, but `R` runs your command, and `grp` force-pushes** — so
    the `R` question takes the yellow of a question to read twice, the way the question that
    creates a remote branch does, because a rebase rewrites every commit of the branch. The `M`
    question takes the routine color. In a pane with no row to spare, neither key asks at all,
    for the reason `p` does not.
  - Where the repository gives the key nothing to do, it asks nothing and posts a fading line
    instead. An operation that git is still holding gets
    `a rebase is in progress — finish it first`, a detached HEAD gets
    `HEAD is detached — check out a branch to rebase`, a base that is neither `main` nor
    `master` gets `no main or master branch to rebase onto`, HEAD on the base itself gets
    `on main — nothing to rebase`, and a branch that is behind by nothing gets
    `issue-12 already contains main`. The first line that applies is the one you get. So a
    rebase stopped on a conflict reports the rebase, and not the detached HEAD it left: that
    HEAD goes back to the branch when you finish or abort the rebase. `M` says `merge` where
    `R` says `rebase`, except in the line about an operation in progress: that one names the
    operation git holds, whichever key you pressed. gsw refuses no other case: a dirty work
    tree reaches your command, and git says what it thinks of one. gsw fetches nothing and
    neither command fetches, so the base is your local branch.
  - A checkout in another pane between the question and your answer refuses the run and starts
    no shell, as it refuses a push: gsw says the branch changed, and you press `R` again for a
    question about the branch that is there now. A rebase or a merge that starts in that gap
    refuses the run too, with the line of the question,
    `a merge is in progress — finish it first`, and gsw leaves that operation as it is. gsw
    reads the operation before the branch, so a rebase that another pane started is named as
    the rebase, and not as a change of branch.
  - While the command runs, its output shows live under the frame, in the window a push uses: a
    `Rebasing issue-12 onto main with grp… (1m12s)` notice, and up to six indented rows carrying
    the newest lines. **The run has no deadline**, because a pre-push hook of this workspace
    builds and tests every crate and runs for minutes — the notice counts the time, so a run
    that hangs shows as a run that hangs. The run holds the row: `p`, `P`, `R`, `M`, and `m` do
    nothing until it ends, while `G` still acts. The child gets no terminal, and no `GIT_`
    variable out of gsw's own environment but the six you state on purpose, so your SSH key
    and your identity still reach the push. After that sweep gsw sets `GIT_TERMINAL_PROMPT=0`,
    so nothing the child starts can prompt behind a question gsw never drew.
  - A run that worked leaves gsw's own sentence and, under it, the last line your command wrote
    — `Rebased issue-12 onto main with grp (4s ago)`, then
    `grp: rebased onto 'main'; 'issue-12' has no upstream - skipping push`. That second row is
    necessary: `grp` and `gmp` report a push they skipped only in their last line. Both rows age
    and fade off the screen after a minute. A run that failed leaves the last lines of the
    output in red, where they wait for a key, as git's error text does. Any `CONFLICT` line of
    git keeps a row above them, so the rows name the file that conflicted.
  - **A rebase or a merge that the run leaves stopped is aborted.** The run has no terminal, so
    nobody can resolve a conflict inside it. When your command exits, gsw reads the worktree of
    the run. If git holds a rebase or a merge there that the run started, gsw runs
    `git rebase --abort` or `git merge --abort` in that worktree, and the branch is back at its
    commit from before the run. The run is then a failure, whatever the exit status of your
    command, because a command can stop a rebase and still exit 0. The red rows keep the
    `CONFLICT` line of git that names the file, then the last lines of your command, and the
    last row is gsw's own:
    `rebase stopped on 2 conflicts — gsw aborted it` (`1 conflict` for one, and no count for a
    stop with no conflict). The abort gets no terminal, and no `GIT_` variable out of gsw's own
    environment but the six you state on purpose, as the run does.
  - **gsw aborts only an operation that it can show the run started**: the operation is on the
    branch of the question, and it started from the commit that HEAD held just before the shell
    started. gsw leaves any other operation as it is, and the last row says
    `a rebase is in progress that gsw did not start — left as it is`. That includes a command
    that makes a commit or checks out another branch before it starts its rebase or merge,
    because gsw cannot tell that command apart from another pane. An abort that git refuses
    leaves git's reason above the last row,
    `rebase stopped on 1 conflict — gsw could not abort it, and it is still in progress`, and
    the `⚠ rebase` row then shows the rebase.
  - **A quit does not stop the command.** A rebase that gsw stopped in the middle would leave a
    repository you must repair, and nobody saw it stop. So gsw exits and your command runs on.
    **gsw aborts only while it runs**: a rebase that stops on a conflict after the quit stays in
    progress, and it shows in the `⚠ rebase` row the next time you start.
  - Every outcome walks the repository at once, and not success alone: a command that failed can
    have changed the branch before it failed, and a walk during the run can have drawn the
    `⚠ rebase` row of a rebase that gsw then aborted. Only a walk puts the header right again.
- `T` puts the number of the open pull request of the branch at the front of the zellij tab
  title, and keeps the rest of the title. As with `G`, the work is not gsw's own: `T` runs one
  command that you supply, in your own interactive shell, with the worktree on the screen as
  its current directory.
  - `GSW_TAB_COMMAND` holds the command, and it defaults to `stp`. This repository ships no
    `stp`. It is a shell function of one person: it finds the open pull request of the branch
    with `gh`, and it renames the tab with `zellij action rename-tab-by-id`. Set the variable to
    an empty string to turn the key off, and gsw then asks no shell about it.
  - **The value is a whole command line**, as the value of `GSW_ISSUE_COMMAND` is, and gsw adds
    no argument to it. gsw asks your shell about the first word at startup, with the commands of
    the other keys, and runs the whole line. Where the command does not exist, `T` does nothing
    and says nothing, the way `G` does.
  - `T` asks nothing first, because a tab title is not the repository. Unlike `G`, it asks for no
    second press on a remote shell, because the rename goes through the zellij server and is
    correct for a remote client too.
  - One run at a time: `T` does nothing while a run of `T` is in flight. It acts while a push,
    `R`, or `M` runs, as `G` does, and it does nothing while a question is up or the list is
    open.
  - A run that worked puts the last line the command wrote under the frame, where it fades after
    a minute. `stp` writes `stp: the tab already starts with 57` there when the tab already
    carries the number, and it writes its notice about a follow-up pull request there too. A
    run that wrote nothing posts nothing. A run that failed puts its last line under the frame
    in red, where it waits for a key. The refusals of `stp` explain themselves: no pull request,
    two or more follow-up pull requests, or no `gh`.
  - A press gets a minute, as a press of `G` does. After that, gsw stops waiting, says
    `stp has not finished after 60s` under the frame, and gives the key back. The command keeps
    running, because it is yours.
  - A press that started before a move to another worktree posts nothing when it ends, because
    a line under the frame describes the worktree in the frame. The tab still changes.
  - The child keeps `ZELLIJ`, `ZELLIJ_PANE_ID`, and `ZELLIJ_SESSION_NAME` from the environment of
    gsw, because gsw removes only the `GIT_` variables. So `stp` finds the tab that holds the
    gsw pane.
  - **Zellij only.** In tmux and in a bare terminal, `st` sets the title with an escape sequence
    on its standard output. gsw reads that output from a file and removes every escape sequence
    from it, so the title does not change, and gsw does not forward the sequence. In a bare
    terminal `stp` refuses, because a new shell cannot read the title of the terminal.
  - **The worktree on the screen gives the number.** The tab is always the tab of the gsw pane.
    So after Left or Right moves the watch to another worktree, `T` puts the number of the pull
    request of that worktree on the tab of gsw.
- The arrow keys move the watch between the worktrees of the repository: the main worktree and
  every linked worktree, such as the ones `nwt` makes for each issue. The worktree where you
  started gsw is the **home worktree**.
  - Up goes to the home worktree. Left and Right go to the previous and the next worktree in
    path order, which is the order of `cwt`, and they wrap as `cwt -p` and `cwt -f` do. Down
    opens a list of the worktrees. In the list, Up and Down move the cursor, Page Up and Page
    Down move it one page, Enter goes to the worktree under the cursor, and Esc or `q` closes
    the list and leaves you where you were. A page is one row less than the rows of the list
    that the pane shows, so the row at the edge of the old page stays in view, and the cursor
    stops on the first and the last row. Nothing else acts while the list is open, except Ctrl-C.
    The list opens on the worktree that is on the screen, marks the home worktree with `⌂`, and
    scrolls when it is longer than the pane. The frame does not change while the cursor moves:
    gsw walks a worktree only after Enter.
  - A worktree whose directory is gone is not in the list, and neither is a bare main
    repository: gsw cannot show either one. A worktree whose HEAD gsw cannot read is in the list
    with `?` in place of a branch. gsw reads the list again at each press, in its own process
    through gix, so a worktree that `nwt` adds or `swt merge` removes while gsw runs is counted
    at once. In a pane too short to show one row of the list, Down opens nothing, so Enter can
    never pick a row that you did not see. A pane made that short while the list is open closes
    the list.
  - While the repository has more than one worktree, the header says which one you watch:
    `gsw ⌂ 1/4 • main • 0 commits ahead of main` on the home worktree, and
    `gsw 3/4 • issue-475 • 2 commits ahead of main` on another. A detached worktree shows
    `HEAD@9ba6951` in place of a branch, in the header and in the list. With one worktree, the
    header does not change. The segment shrinks with the rest of the header, and the header
    still never wraps.
  - The name in the header is red while it is not the branch where you started gsw: after a
    `git switch` in the watched worktree, after a move to a worktree on another branch, and
    when HEAD becomes detached. When the header shows that branch again, the name is bold
    again. Only the name is red. A rebase of the start branch keeps the name bold, so `R` does
    not make it red, but a rebase of another branch does. A session that starts in a rebase
    takes the branch of that rebase as its start branch. Any other session that starts on a
    detached HEAD has no start branch, and its name is never red. One-shot mode never paints
    it red.
  - While the name is red, two presses of Esc go back to the start branch. The first Esc puts
    `Hit Escape again to go back to <start branch>` under the frame for 3 seconds. An Esc in
    that time goes to the home worktree when it is on the start branch, or else to the
    worktree that is on it. When no worktree is on it, gsw goes to the home worktree and runs
    `git switch --no-guess <start branch>` there, with the output of git live under the
    frame, as a push shows its output. gsw never forces the switch. When git refuses, for
    example because the switch would overwrite a local change, the last lines that git wrote
    stay under the frame in red until you press a key, and HEAD does not move. The line is
    the offer of the second press. Any other key between the two presses takes the line away,
    and so does any other line that takes its place, such as the result of an `m` run. The
    next Esc is then a first press again. While the name is bold, Esc only clears the line
    under the frame, as before.
  - A switch walks the new worktree at once and starts the refresh clock again. It moves the
    filesystem watcher to the new worktree, and `p`, `P`, `G`, and `m` then act on the worktree
    that is on the screen. The new watcher registers on a thread of its own, so the keys act
    while it registers. Every line under the frame goes, because each one described the old
    worktree. A worktree that gsw cannot open leaves you where you are, and the reason is a
    fading line.
  - The arrow keys do nothing while a push runs or while the push question is up: the push
    belongs to the worktree it started in. An `m` or `G` run that is in flight at a switch goes
    on in the worktree where it started, and the one-run rule of each key holds across the
    switch. The result of that run is dropped when it arrives, because a line under the frame
    must describe the worktree in the frame, and the key is free again then.
  - When the worktree on the screen is removed — `git worktree remove`, `swt merge` — gsw goes
    back to the home worktree and says `<path> no longer exists — back to the home worktree`.
    While a push runs, the return waits for the push to end.
  - gsw does not change the directory of the shell that started it. When gsw quits, the shell
    is where it was. `cwt` changes the directory of a shell.
- To install: `cargo install --git https://github.com/timmattison/tools gsw`
