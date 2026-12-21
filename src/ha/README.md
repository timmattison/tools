# ha (hot actions)

- Shows the GitHub Actions workflow runs of many repositories and owners in one terminal view
  that refreshes itself. The GitHub web interface and `gh run list` show one repository at a
  time, and `gh run list` does not refresh. When a repository has a merge queue, the view also
  shows the pull requests in the queue and the pull requests that left it.
- The section "Running" shows the active runs, the oldest first. `🏃` is a run that has a
  job in progress. `⏳` is a run that waits and has no job in progress: its jobs wait for a
  runner, for an approval, or for another run. GitHub reports a run as queued
  while one of its jobs waits for a runner, also when other jobs of the run are in progress.
  Thus `ha` reads the jobs of each active run to choose the marker, and the marker is the same
  when the run is expanded and when it is collapsed. A finished run always shows the marker of
  its GitHub state. Each row shows the start time in the local time zone and the elapsed time,
  which increases each second. A run that is active for too long is often a stuck runner.
  "Running" does not show a run that waits (`⏳`) for more than 8 hours. The wait starts at the end
  of the newest finished job of the run, or at the start of the run when no job finished. A
  GitHub outage left many runs queued that never start, and they pushed the live runs below the
  bottom of the screen. Such a run shows again when one of its jobs starts. The header does not
  count it. To cancel it, use the GitHub web interface or `gh run cancel`. This rule is
  temporary.
- The header of "Running" counts the jobs of the active runs that show by state: the jobs
  that wait (`⏳`), run (`🏃`), passed (`✅`), or failed (`❌`), the jobs that GitHub skipped
  (`💨`), and the cancelled jobs (`🪦`). An active run can hold cancelled jobs, for example the
  jobs of a matrix that `fail-fast` cancelled. The counts include a collapsed run and a run
  below the bottom of the screen. Each count shows also when it is 0. After the counts, the
  header names the runners of the jobs that wait or run, in cyan, each name one time, for example
  `Running · 2 ⏳ · 3 🏃 · 7 ✅ · 1 ❌ · 2 💨 · 1 🪦 · pi5, mini, GitHub Actions 1001`. The
  shortest name comes first, thus the names of the local runners show before the names of the
  GitHub-hosted runners. The right edge of the screen can cut the last names. Before the first
  refresh ends, the header shows only `Running`.
- The bottom section shows the runs that passed (`✅`), failed (`❌`), or were cancelled (`🪦`)
  in the last 8 hours, the newest first, with how long each run took. A run that timed out or
  that failed to start counts as failed. The header counts the three apart, for example
  `Last 8h · 3 passed · 1 failed · 2 cancelled`. A skipped run does not show.
  - The started column of each row in this section shows when the run finished, not when it
    started. The rows are in order of finish time, thus the times in the column decrease from
    the top down. The time column still shows how long the run took, thus you can calculate
    when the run started.
  - A run finishes when its last job finishes. GitHub can change the `updated_at` of a run
    after that time. On 2026-11-06, 4 of the 29 finished runs of one repository since
    2026-10-25 had an `updated_at` from 59 seconds to 18 minutes after their last job
    finished. Thus `ha` reads the finish time of a run from its jobs. The started column, the
    time column, the order of the rows, and the fade all use that time.
  - `ha` uses `updated_at` until it holds the jobs of the run, and also while a job of the run
    waits or runs in the jobs that it holds. Thus a row can move down when its jobs arrive. The
    highlight stays on its run.
  - The window still uses `updated_at`: a run shows while its `updated_at` is in the last 8
    hours. If the window used the finish time from the jobs, a run at the oldest edge of the
    window can leave the section when its jobs arrive. Then `ha` drops the jobs of the run, and
    the run comes back with `updated_at` as its finish time. Thus a row at the bottom of the
    section can show a finish time that is older than the window.
  - When no merge queue shows, the header of the section shows the word `FINISHED` in that
    column, below the `STARTED` of the column header. When the merge queue sections show, the
    word stands in the header of "Merge history" instead, because one word heads the two
    sections of finished rows below it.
  - A job row of an expanded run in this section shows when its job finished. A job with no
    finish time has an empty cell.
  - On a narrow terminal, the text of a header that shows `FINISHED` ends in `…`, and the word
    stays whole above its column.
- When a watched repository has a merge queue, two more sections show. From the top down, the
  board then shows "Merge queue", "Running", "Merge history", and "Last 8h". Thus the work that
  waits or runs stands at the top, and the two sections of finished work stand together below
  it. `ha` asks GitHub which repositories have a queue at the start and every 10 minutes. When
  no watched repository has a queue, the board does not change. GitHub gives a merge queue only
  to a repository that an organization owns, and a private repository also needs GitHub
  Enterprise Cloud.
  - "Merge queue" shows the pull requests in the queue of the default branch of each repository,
    in queue order. A pull request has no workflow, thus the `WORKFLOW` cell shows what the entry
    waits for: `⏳ waiting` for its turn, `🏃 checks` while the checks of its merge group run,
    `✅ ready` when its checks passed, `🔒 merging` while GitHub merges it, and `❌ blocked` when
    it cannot merge and GitHub removes it soon. The ID column shows the number of the pull
    request, for example `#16012`, and the numbers end in the column of the run IDs. The started
    column shows when the pull request joined the queue, and the time column shows how long it
    has waited. That time increases each second.
  - "Merge history" shows the pull requests that left a queue in the window, the newest first:
    `✅ merged`, `❌ failed` when the queue removed it (for example its checks failed, or a merge
    conflict), and `🪦 removed` when a person removed it. The started column shows when the pull
    request left the queue, and the header of the section shows the word `FINISHED` above that
    column. The rows are in order of that time, thus the times decrease from the top down, as in
    "Last 8h". The time column shows how long the pull request stayed in the queue. The header
    counts the three apart, for example
    `Merge history · Last 8h · 5 merged · 1 failed · 0 removed`. A pull request that left the
    queue two times has two rows.
  - These rows show no workflow runs and no jobs. The runs of a merge group show in "Running"
    and in "Last 8h", on a branch that starts with `gh-readonly-queue/`.
  - Enter on a "Merge queue" row opens the run of the merge group of that entry. Thus one key
    press shows the live checks. The runs of an entry are the runs on the board of the same
    repository that test the commit of its merge group (`head_sha`), on a branch that starts
    with `gh-readonly-queue/`. Two attempts of one pull request on one base have the same
    branch, thus only the commit tells them apart. The `push` run of the merged commit tests the
    same commit, but its branch is the default branch. When a merge group has more than one run,
    Enter opens a failed run, because that failure takes the entry out of the queue. Else it
    opens an active run, else the run that GitHub created last, and in a tie the run with the
    lowest ID. When the board holds no run of the merge group, Enter opens the pull request,
    and the status line says `no run of the merge group of #<N>: opened the pull request`.
    This occurs while the entry waits for its turn, because GitHub did not make its merge group
    yet, and before GitHub starts a run of the merge group. Enter sends no request to GitHub.
  - Enter on a "Merge history" row opens the pull request.
  - When the queue merges a pull request, `github-merge-queue[bot]` removes it from the queue, and
    GitHub writes the `merged` event in the same second or the next second. `ha` reads the two
    events as one merge. A merge more than 60 seconds after a removal by the queue, or after a
    removal by a person, did not come through the queue, and the history does not show it.
  - GitHub can write the removal by the queue two times. `ha` ignores the second removal when it
    comes at most 60 seconds after the first one, with no new addition between them. Thus one
    merge or one failure gives one row.
  - The branch of a pull request in the history comes from its row in the queue, when `ha` saw
    it there. Else `ha` asks GitHub for the branch one time. When that request fails, the cell
    stays empty, and the next refresh asks again.
  - `ha` reads the events of the window and one more hour. It reads at most 10 pages of 100 issue
    events of each repository, and the events are of every kind. On a busy repository, 1,000
    events can span less than the window. On 2026-10-22, one page of 100 events spanned about
    21 hours on bevyengine/bevy and about 26 hours on rust-lang/rust-clippy. Then the history
    shows only the span in which the events of each repository are whole, and the header names
    that span, for example `Merge history · Last 21h 13m of 14d`. A pull request that joined
    the queue before the events start has an empty time column. Its started column shows when
    it left the queue, as each row does.
  - `🔒` is the one marker that only the merge queue uses. It is one code point, 2 columns wide,
    as each other marker is.
- Each marker is one emoji, 2 columns wide. The terminal draws each emoji in its own colors.
  `🪦` is from Unicode 13 (2020), thus a terminal with an older emoji font can show it as a box.
  macOS 11 and later has it.
- Each run row and each job row shows its marker two times: in the first column, and after
  the time column. Thus the marker is next to the time that it explains, and on a wide terminal
  you do not have to read across the full row. The two markers of a row are always the same.
- The `JOB SUM` column, after the second marker, shows the sum of the job times of each run.
  It shows how much runner time the run used. The `TIME` column shows the wall-clock time of
  the run. A run with two parallel jobs of 15 minutes shows `15m 00s` under `TIME` and
  `30m 00s` under `JOB SUM`. Thus you can find the runs that use many runners in parallel,
  and how much runner time a change costs. An active run row can show an estimate of the time
  until the run finishes in place of its sum, as a later item tells.
  - The time of one job is the time that its job row shows after the job starts: from its
    start to its finish, or to now while it runs. Thus the sum of an active run increases
    each second. A job that waits for a runner or for an approval (`⏳`) adds nothing, because
    a wait uses no runner. A job that did not start adds nothing, for example a skipped job.
  - The sum covers the jobs of the latest attempt of the run, the jobs that an expanded run
    shows. The `TIME` cell starts at the start of the latest attempt too, thus the two cells
    cover the same attempt.
  - The sum uses whole seconds. It is not the billed time, because GitHub rounds each job up
    to a whole minute. A job on a self-hosted runner counts too, because the column shows
    runner time, not cost.
  - The cell is empty until `ha` has the jobs of the run, and when GitHub gives no job for the
    run. When a later request for the jobs fails, the cell keeps the sum of the last good jobs.
    A merge queue row and a merge history row show an empty cell. A job row shows the time
    left of its job, as the next item tells.
  - `ha` reads the jobs of each finished run in "Last 8h" one time, also when you do not
    expand the run, thus each row of the section gets a sum. It reads at most 32 new runs in
    each refresh, the newest finish first, thus the top rows fill first. At the start, the
    rows fill from the second refresh on.
  - The cell has the color of its row, thus it fades with a finished row. The column is 7
    columns wide, the width of the `TIME` column. On a narrow terminal, the text columns give
    up their columns first.
  - A job row of a running job shows `~` and the time that the job has left, for example
    `~3m 02s`. A job past its estimate shows `+` and the time over the estimate. For example,
    `+1m 10s` means 1 minute 10 seconds more than the estimate. A negative time never shows.
    - The estimate is the mean time of the newest 5 jobs that passed in the window ("Last 8h"
      by default) with the same repository, the same workflow, the same job name, and the
      same runner name. A matrix job such as `test (ubuntu, 18)` matches only the same
      matrix entry. A failed, cancelled, or skipped job does not count.
    - The text gets less precise as the time increases: seconds below 1 minute, minutes and
      seconds below 10 minutes, minutes below 1 hour, hours and minutes below 10 hours, hours
      below 100 hours, and `>99h` above. The text fits the 7 columns of the cell.
    - These rows show a blank cell: a job that waits for a runner, a job that finished, and a
      job with no match. Each job on a GitHub-hosted runner shows a blank cell too. GitHub
      gives such a runner a different name for each job, for example
      `GitHub Actions 1000001050`, thus no job matches. A self-hosted runner keeps its name,
      thus its jobs get an estimate.
    - The estimate needs no more request to GitHub. It reads the jobs that `ha` already loads
      for the job sum. `ha` keeps no history after it stops. Thus after a start, the
      estimates fill in over the first refreshes, as the jobs of the recent runs load.
  - An active run row shows an estimate of the time until the run finishes, in place of its
    sum. It uses the same signs and the same text as a job row, with one more sign:
    - `~9m 00s` means that the run finishes in about 9 minutes.
    - `>12m` means that the run finishes in 12 minutes or more. The latest end comes from a
      job that waits for a runner or for an approval. The start of that job is unknown, and
      an approval can take hours.
    - `+30s` means that the run is 30 seconds past its estimate.
    - Each job of the run gives a time when the run can finish. A job that passed gives its
      end. A job that runs gives the end of its estimate, or now when it is past its estimate.
      A job that waits gives now plus the mean time of its name on any runner. Each of these
      times then adds the tail of the job name. The latest time is the estimate.
    - The tail of a job name is the mean time from the end of that job to the end of its run,
      in the newest 5 passed runs of the same repository and workflow in the window. The end
      of a run is the end of its last job. Thus the tail holds the time of each job that runs
      after the job. This includes a job that GitHub did not create yet, for example a job
      that `needs:` a job that still runs.
    - A failed, cancelled, or skipped job of the active run does not change the estimate.
    - The run row keeps its sum when a running job shows a blank cell on its job row, when a
      waiting job has no passed match on any runner, and when a job name has no tail. It keeps
      its sum when no job passed, runs, or waits, for example when each job failed, was
      cancelled, or was skipped. It also keeps its sum before its jobs load, and after the run
      finishes.
    - A past run on a different branch can skip jobs that this run does not skip. Its tails
      then mix two shapes of the run. In the estimate, a job that waits starts now, because
      `ha` does not estimate when a runner gets free.
  - A finished run can show a `JOB SUM` smaller than its `TIME`, also when its jobs ran in
    parallel. The `TIME` cell of a finished run ends at the last update of the run, and GitHub
    sometimes makes that update some minutes after the last job finished.
- The `COST` column, after `JOB SUM`, shows what each job and each run costs at list price.
  The cost is an estimate, not the bill. GitHub gives no cost for one job, thus `ha`
  calculates it from the jobs and the billing data that it already reads.
  - The cost of one job is its billed minutes times the price of one minute of its runner. The
    billed minutes are the time from the start of the job to its finish, rounded up to a whole
    minute, because GitHub bills each job that way. A job that runs uses the time until now,
    thus its cost increases at the start of each minute.
  - The labels of a job tell which runner it used, for example `ubuntu-latest` is Linux and
    `windows-latest` is Windows. `ha` holds a table of the labels of the GitHub-hosted runners.
    The table comes from the
    [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
    and the
    [larger runners reference](https://docs.github.com/en/actions/reference/runners/larger-runners),
    read on 2026-11-07.
  - The price of one minute comes from the billing data of the account: the `pricePerUnit` of
    each SKU, when `ha` can read the account (see the "Actions billing" box below). Else the
    price comes from a table in `ha`, from the
    [Actions runner pricing](https://docs.github.com/en/billing/reference/actions-runner-pricing)
    page, read on 2026-11-07:

    | SKU | Runner | Price for each minute |
    |---|---|---|
    | `actions_linux_slim` | Linux, 1 core (`ubuntu-slim`) | $0.002 |
    | `actions_linux` | Linux | $0.006 |
    | `actions_linux_arm` | Linux arm64 | $0.005 |
    | `actions_windows` | Windows | $0.010 |
    | `actions_windows_arm` | Windows arm64 | $0.010 |
    | `actions_macos` | macOS | $0.062 |
    | `macos_l` | macOS large (`-large`) | $0.077 |
    | `macos_xl` | macOS xlarge (`-xlarge`) | $0.102 |

    On 2026-11-07, the billing data gave the same prices for Linux, Windows, and macOS. With
    `--no-billing`, each price comes from the table.
  - A job costs `$0` when it ran on a standard runner of a public repository, when it ran on a
    self-hosted runner (the label `self-hosted`), and when it had no runner or did not start,
    for example a skipped job. A macOS large or xlarge runner costs money also on a public
    repository.
  - A job shows `?` when none of its labels is in the table, for example a job on a larger
    runner of an organization. `ha` never guesses a price.
  - A job row shows the cost of its job, for example `$0.16`. A cost above $0 and below one
    cent shows `<$0.01`.
  - A run row shows the sum of its jobs. The sum covers the jobs of the latest attempt, the
    jobs that an expanded run shows. A sum that includes a `?` is a lower bound: it starts
    with `≥`, and it rounds down to cents. The cell is empty until `ha` has the jobs of the
    run, and when GitHub gives no job for the run. A merge queue row and a merge history row
    show an empty cell.
  - The cost is the list price, not the bill. The included minutes of an account can make the
    bill $0. For example, Lock-Free-Labs used $5.81 at list price in the 30 days to
    2026-11-06, and GitHub billed $0.00.
  - The cell has the color of its row, thus it fades with a finished row. The column is 8
    columns wide, and each amount aligns on the right. On a narrow terminal, the text columns
    give up their columns first.
- The text of each finished row fades from light gray to dark gray as the row gets older, as
  the commit rows of `gsw` do. Thus a new result is bright, and you can tell the age of a row
  before you read the finish time under `FINISHED`. The age of a run is the time since it
  ended. The age of a pull request in "Merge history" is the time since it left the queue. The
  job rows of an expanded finished run have the gray of their run.
  - The fade is one ramp over 2 hours, as the fade of `gsw` is. It starts at index 253 of the
    gray ramp of the 256-color palette, and it stops at index 238 at an age of 2 hours. The
    gray changes every 8 minutes. A row older than 2 hours keeps index 238, thus the oldest row
    stays readable. The fade does not change with `--window`, because the rows on the screen
    of a busy repository span only the first hour or two of the window. The fade advances with
    each frame, and it needs no new read from GitHub.
  - Active runs, the pull requests in a merge queue, and the highlighted row keep the color of
    the terminal. Thus live work never looks old, and the highlight is easy to see at each age.
    The markers and `💤` keep the colors of the terminal, and a runner name stays cyan.
  - The fade assumes a dark background, as the fade of `gsw` does.
- Until the first refresh ends, an empty section shows `Loading…` and the section headers
  show no counts. Thus a board that did not load yet does not look like a board with no runs.
- The status line shows how long ago the last refresh ended (`updated 1m 05s ago`), in the
  units of the time column. While a refresh runs, `refreshing…` shows at the right end of the
  status line. The other parts of the status line do not move.
- Each row shows the repository, the workflow, the run ID, the branch, and the run title. The
  run ID stands at the right end of the `WORKFLOW` cell, for example `39149840084`. It is the
  number in the URL of the run page (`/actions/runs/39149840084`), and the `gh run` commands
  take it. Thus you can find the row of a run that a URL or a message names. The workflow name
  has at most 8 columns, the width of the header `WORKFLOW`, because most workflow names are
  short, for example `CI`. The branch has at most 12 columns, because you read the start of a
  branch name, for example `issue-577`, to find a run. The title gets each column that these
  two limits take from the workflow name and the branch. A short name, such as the workflow
  `CI` or the branch `main`, does not make its cell narrower. Thus the title starts in the same
  column on each row. A long repository name keeps its end and starts with `…`, because the end
  tells the repositories of one owner apart. For example, `Lock-Free-Labs/expert-witness`
  becomes `…-Labs/expert-witness` at 128 columns. Each other long name keeps its start and ends
  in `…`, for example `Release builds` becomes `Release…`, and the ID stays whole. The cut is by
  display width, thus `日本語` and emoji do not break a row. The columns fit the terminal again
  when its size changes.
- Right expands the highlighted run, and Left collapses it again. An expanded run shows one row
  for each job of its latest attempt, below the run row. Each job row shows the state marker of
  the job, the same emoji as for a run, the name of the job, its job ID, and when it started, if
  it started. Below a finished run, the job row shows when the job finished. A cancelled job
  shows `🪦`. A skipped job shows `💨`, for example a job whose `if:` condition is false, or a
  job that needs a failed job. The job ID is the number in the URL of the job page
  (`/job/107851237794`). It stands in the columns of the run ID, thus all IDs on the board end
  in one column. The time column of an active job has two meanings.
  A job that waits for a runner or for an approval (`⏳`) did not start, thus its started column
  is empty, and its time column shows how long it waited, from its creation until now. A running
  job (`🏃`) shows the time since a runner started it, without the wait before that start. Both
  times increase each second. The marker after the time tells the two meanings apart: `⏳` is a
  wait, and `🏃` is a run. A finished job shows how long it took. Thus you can find the job that
  holds a slow run.
  - Each job row also names the runner that has the job, after the job name, in cyan, for
    example `e2e-remotesensing (2) m1-ts`. Thus you can find the machine of a slow or failed job
    without the browser, and you can tell the jobs of one matrix apart. The color shows that the
    runner name is not part of the job name. A finished job keeps its runner name, thus a failed
    job names the machine where it failed. A job that has no runner shows no runner name. This
    occurs while the job waits for a runner, and when the job ended before a runner took it, for
    example a skipped job.
  - The job name and the runner name share one text cell. Thus the job ID and the time columns
    do not move when a runner takes a job. The **runner floor** is the part of the runner name
    that a job row must always show. A name of 6 characters or fewer is its own floor. A longer
    name has a floor of its first 6 characters and `…`, for example `GitHub…`. The floor counts
    characters, not columns. If the cut saves no column, for example in a name of 7 ASCII
    characters, the whole name is the floor. The first rule that applies gives the row:
    1. If the job name and the whole runner name fit, both show whole.
    2. If the job name and the runner floor fit, the job name shows whole. The runner name keeps
       its start and gets the columns that the job name leaves, and it ends in `…`.
    3. If the cell can hold the tree glyph, one space, `…`, one space, and the runner floor, the
       runner name shows as its floor. The job name gets the other columns. It keeps its end and
       starts with `…`, for example `…e-remotesensing (2) m1-ts`. Thus the part that divides the
       jobs of a matrix stays.
    4. In a narrower cell, the text keeps its start, and no runner name shows. The text ends in `…`
       only when it is wider than the cell.

    A job with no runner keeps the start of its text. On a highlighted job row, the runner name
    stays cyan, also its `…`.
  - The jobs are sorted by name, with no difference between capital and small letters. Thus the
    order stays the same through each refresh and each re-run, and the jobs of one matrix stay
    together. GitHub gives the jobs in the order of their IDs, which has no meaning that you can
    see.
  - `Loading jobs…` shows until the first answer comes, and `No jobs yet` shows when GitHub did
    not make the jobs of the run yet. When a request for the jobs fails, the error shows below
    the last good job rows. The next refresh asks for the jobs again.
  - More than one run can be expanded at one time. A run stays expanded through each refresh, and
    also when it moves from "Running" to the section of the finished runs. When a run leaves the
    board, its jobs go too.
  - The jobs load at once when you expand a run, and then refresh with the board. The jobs of an
    active run refresh with the board also while the run is collapsed, thus Right shows them at
    once. The jobs of a finished run load one time only, until a re-run changes the run. If
    GitHub still shows an active job in a finished run, the jobs of that run refresh with the
    board until each job finishes. Left removes the job rows, and the board keeps the jobs.
    The jobs of a run in "Last 8h" also load one time for its `JOB SUM` while the run is
    collapsed, thus Right then shows them at once.
  - Press Right two times fast, on any row, to expand every run on the board. Press Left two
    times fast to collapse every run. Two presses are fast when the second press comes 500 ms
    or less after the first, with no other key between them. The first press acts at once on the
    highlighted run, and the second press then acts on every run. A third fast press is a single
    press again. A run that comes to the board later arrives collapsed.
- Keys: Up and Down move the highlight through the pull request rows, the run rows, and the job
  rows of the expanded runs. They skip the `Loading jobs…`, `No jobs yet`, and error rows. Page
  Down and Page Up move the highlight one page, which is the height of the board area minus one
  row. They skip the same rows, and they stop on the first and the last row. When the page holds
  no row that the highlight can go to, they move the highlight one row. Right expands the jobs
  of the highlighted run. Left collapses them, also from a job row, and the highlight goes back
  to the run row. One press of Right on a job row does nothing, and one
  press of Right or Left on a pull request row does nothing. Two fast presses of Right expand
  every run, and two fast presses of Left collapse every run, also from a pull request row. A
  held Right or Left does the same, because the terminal sends each repeat as a new press. Enter
  opens the highlighted run or job in the browser, and `ha` keeps running. On a "Merge queue"
  row, Enter opens the run of the merge group of the entry, or the pull request when the board
  holds no such run. On a "Merge history" row, Enter opens the pull request. The
  page of a job shows its log. A job that has no address opens the page of its run. The highlight
  stays on the same job through each refresh. It also stays on the same pull request. When a pull
  request leaves the queue, the highlight stays at the same position.
  When a re-run gives the jobs new IDs, the highlight stays at the same position, thus on the
  job of the same name in most re-runs. When no browser opens, the status line shows the URL
  and then the reason, for example a `BROWSER` command that this host does not have, for 30
  seconds. The message fades out, and a key press removes it sooner. `r` refreshes now.
  - `c` asks to cancel the highlighted run. A box over the board names the repository, the
    workflow, the run ID, the branch, and the title. On a job row, `c` asks to cancel the run
    of that job, and the box also names the job. GitHub cannot cancel one job, thus `y` cancels
    every job of the run.
  - Only `y` cancels. Every other key closes the box and cancels nothing, also Enter, `q`, and
    Esc. Ctrl-C still quits.
  - While the box shows, the status line shows no key hints, because the box names its keys.
  - The board continues to refresh while the box shows. The box stays on the run that you
    chose, also when the highlight moves under it.
  - The status line shows `cancelling run …`, and then that GitHub accepted the cancel or the
    reason that GitHub refused it, for example `409` for a run that finished. After GitHub
    accepts, `ha` refreshes at once. GitHub stops the jobs of the run first, and that can take
    some seconds, thus the run can show as running after that refresh. At the first refresh after
    GitHub finishes the cancel, the run moves to the bottom section with `🪦`, and the highlight
    stays on it.
  - On a finished run, `c` shows no box. The status line says that there is nothing to cancel.
    On a pull request row, `c` also shows no box, and the status line says that a pull request
    is not a run.
  - `R` (Shift-R) asks to re-run the highlighted row, and the row picks the scope. On a run
    row, `R` asks to re-run all jobs of the workflow. On a job row, `R` asks to re-run only that
    job, and the box says that GitHub also re-runs each job that needs this job. To re-run the
    whole workflow from a job row, move the highlight to the run row. The box names the
    repository, the workflow, the run ID, the branch, and the title. The box of a job row also
    names the job.
  - `y` or `Y` sends the re-run. Every other key closes the box and sends nothing, also Enter,
    `q`, Esc, and `R`. Ctrl-C still quits. `r` continues to refresh. With Caps Lock on, `r` gives
    `R`, and the box stops that press.
  - The status line shows `re-running …`, and then that GitHub accepted the re-run or the reason
    that GitHub refused it. After GitHub accepts, `ha` refreshes at once, the run moves to the
    top section, and the highlight stays on it. GitHub permits a re-run up to 30 days after the
    first run, and at most 50 times. `ha` does not do a check of these limits.
  - On an active run, and on a job row where the run or the job is active, `R` shows no box. The
    status line says that there is nothing to re-run yet. On a pull request row, `R` also shows
    no box, and the status line says that a pull request is not a run.
  - When no box shows, `q`, Esc, or Ctrl-C quits and gives back the terminal.
- Enter runs the command that `BROWSER` names when that variable is set and not empty. Thus a
  forwarder that sets `BROWSER`, for example the opener of mosh-rs, opens the page on your local
  computer from a mosh-rs session. `ha` splits the value into words as a POSIX shell does, and
  each `%s` in an argument takes the URL. When no argument holds `%s`, the URL is the last
  argument. When `BROWSER` is not set, `ha` uses the opener of the system (`/usr/bin/open` on
  macOS). A command that fails in its first 20 s shows the URL and the reason in the status line.
  A forwarder can need some seconds to report a failure, and `ha` does not wait for the command,
  thus the view goes on and a browser that stays open does not stop it.
- A target is a repository (`owner/name`) or an owner (`owner`, an organization or a user). An
  owner target means every repository of that owner that is not archived. `ha` watches up to
  1,000 repositories of one owner, and when an owner has more, the status line says that the
  list is cut. A repository that you name and that an owner also holds shows once.
- Usage: `ha timmattison/tools Lock-Free-Labs`, or `ha` alone with a configuration file at
  `<config_dir>/ha/config.toml` (on macOS, `~/Library/Application Support/ha/config.toml`):

  ```toml
  repos = ["timmattison/tools", "Lock-Free-Labs/nvr-tools"]
  owners = ["Lock-Free-Labs"]
  window = "8h"
  interval = "60s"
  billing = true

  [billing_enterprises]
  "some-org" = "some-enterprise"
  ```

  Targets on the command line replace all the targets of the file. `--config <PATH>` reads
  another file, and `--window`, `--interval`, and `--no-billing` replace the values of the
  file. A duration is a whole number and a unit: `s`, `m`, `h`, or `d`. An unknown key or a
  bad value stops `ha` with a message that names the key and the file.
- The "Actions billing" box shows what the GitHub Actions runs cost. It stands in the lower
  right corner, above the status line, and its title is `Actions billing · UTC days`.
  - The box has one row for each billing account: the owner of each target, one time. Each row
    shows the amount that GitHub bills for `today`, `yesterday`, `7d`, and `30d`. The `billed`
    row is the sum of the accounts. It is the sum of `netAmount`, which is the amount that
    GitHub bills after the included minutes. The `list price` row is the sum of
    `grossAmount`, which is the price before the included minutes. Only the product `actions`
    counts. Copilot, Codespaces, and Packages do not count.
  - The windows are UTC days. `today` is the current UTC date and `yesterday` is the day before
    it. `7d` is today and the 6 days before. `30d` is today and the 29 days before. GitHub
    gives no billing data for a period shorter than one UTC day. An hour filter gives
    `400 Hourly time period filtering is deprecated`.
  - The usage of a job shows in the report with a lag of minutes, not of a day. On 2026-11-06, a
    poll every 2 minutes found the usage of each of 9 jobs at most 28 minutes after the job ended.
    Thus the `today` column can miss the jobs of the last half hour. The `date` of an item is
    the end of the first job of that UTC day.
  - A row shows `loading…` until the first answer comes. An account with no usage shows
    `$0.00`. An account that `ha` cannot read shows the reason, never `$0.00`. A total that
    does not include all accounts shows `≥` after its label. When a refresh fails, the row
    keeps the last good numbers, and a line under it shows `⚠` and the error.
  - The board gives up the rows of the box, thus no row hides behind the box. Page Up and Page
    Down use the smaller board height. The box does not show when the terminal cannot hold the
    box and 10 board rows, or when the terminal is too narrow. A long account name keeps its
    start and ends in `…`.
  - `--no-billing` and the key `billing = false` hide the box and send no billing request. The
    flag replaces the key of the file.
  - Each item of the usage report also gives the `pricePerUnit` of its SKU. The `COST` column
    of the board uses that price for the runs of the account. When the report holds two prices
    for one SKU, the price of the newest item wins.
- Billing accounts. `ha` asks `GET /users/{owner}` one time for each owner that is not in
  `billing_enterprises`, and again after a failed lookup, to learn if the owner is an
  organization or a user. Then it reads the usage report of the account:

  | Account | Endpoint | Accepted scopes | Role |
  |---|---|---|---|
  | Organization | `GET /organizations/{org}/settings/billing/usage` | `repo`, `admin:org` | owner or billing manager of the organization |
  | User | `GET /users/{username}/settings/billing/usage` | `user` | the user |
  | Enterprise | `GET /enterprises/{enterprise}/settings/billing/usage` | `admin:enterprise`, `manage_billing:enterprise` | admin or billing manager of the enterprise, or an owner of an organization in it |

  These endpoints work only for an account on the enhanced billing platform. Fine-grained
  personal access tokens do not work with them.
- Billing errors. A missing scope gives `404 Not Found`, not `403`. `ha` compares the headers
  `X-OAuth-Scopes` and `X-Accepted-OAuth-Scopes` to name the missing scope.
  - The row then gives `gh auth refresh -h github.com -s <scope>`. When `GH_TOKEN` or
    `GITHUB_TOKEN` is set, the row says to make a new token with that scope instead, because
    `gh auth refresh` does not change a token that comes from `GH_TOKEN`.
  - The `user` scope also lets the token change the profile. GitHub accepts no narrower scope
    for the user endpoint.
  - When the token has the scope and GitHub still refuses, the row says that the login has no
    billing role for the account, or that the account is not on the enhanced billing platform.
- `billing_enterprises`. No REST endpoint tells a member which enterprise owns an
  organization. Thus the configuration file names it:

  ```toml
  [billing_enterprises]
  "some-org" = "some-enterprise"
  ```

  - An organization in this table reads the enterprise endpoint and keeps only its own items.
    Two organizations of one enterprise share one read.
  - Owner names do not depend on case. Two keys that name one owner, such as `Acme` and `acme`,
    stop `ha` with a message that names both entries.
  - An organization that is not in the table reads the organization endpoint. There is no
    fallback from one endpoint to another.
  - The enterprise endpoint gives only the usage that has no cost center. An enterprise that
    uses cost centers thus shows less than its bill.
- `ha` uses the GitHub CLI, `gh`, and its login and host. It does not keep a second token. When
  `gh` is missing or not logged in, `ha` stops with a message before it draws. Only the cancel
  of a run, the re-run of a run, and the re-run of a job change something on GitHub. These
  requests need the `repo` scope on an OAuth token or a classic token. The default login of
  `gh auth login` has it. A login without write access to the repository gets `403`, and the
  status line shows it.
- API budget: GitHub gives 5,000 requests each hour. An organization of 200 repositories at a
  60 s interval asks for 12,000 requests each hour. Thus `ha` sends the `ETag` of each answer
  back in `If-None-Match`, and GitHub does not count a `304 Not Modified` answer. The lookback
  of a query starts on the hour, so the request stays the same and its `ETag` can match. The
  repository list of an owner and the sweep for runs older than the lookback refresh every
  10 minutes. An owner with no good list, with an empty list, or whose last list failed or was
  suspect is listed again on each refresh, so `r` tries it again at once. A failed or suspect
  sweep, and a due sweep that a failed read of the recent runs skipped, run again on the next
  refresh. A direct read of a missing run or repository costs one
  request, and only when a list leaves out an item. The read of the newest run of a repository
  with an empty list sends the `ETag` too, thus it costs nothing while that run does not change.
  On each refresh, `ha` also asks for the jobs of each active run, one
  request for each page of 100 jobs, also when the run is collapsed. The requests for jobs also
  send the `ETag`, thus an answer that did not change costs nothing. With 8 active runs at a
  60 s interval, the worst case is 480 more requests each hour. A finished run gets one more
  request for its jobs, and then no more until a re-run changes it. For the `JOB SUM` column,
  each finished run in "Last 8h" gets one request for its jobs, also when `ha` did not see it
  active and the run is collapsed. A refresh sends at most 32 of these one-time requests, the
  newest finish first. Thus at a start with 200 finished runs in the window, the 7 refreshes
  after the first one send the 200 requests. A later refresh sends one only for a new run in
  the section whose jobs `ha` does not have yet. A failed request of a finished run goes again
  on the next refresh, under the same limit of 32.
  The `COST` column sends no request. It uses the jobs above and the prices of the billing
  reads below. `ha` sends no request to the `timing` endpoint of a run, because GitHub is
  closing that endpoint down, and its `billable` data is already empty.
  At most 8 `gh` children run at the same time, for runs and jobs together. The status line
  shows the remaining budget. When less than 10% remains, `ha` waits until the reset of the budget and says so.
- Billing budget: the billing refreshes at start, every 10 minutes, and when you push `r`.
  Each read costs one request every 10 minutes, or two when the last 30 days cross a month.
  Two organizations of one enterprise share one read. At start, `ha` also sends one
  `GET /users/{owner}` for each owner that is not in `billing_enterprises`. It sends the
  request again after a failed lookup, at the next billing refresh. That request sends no
  `ETag`. Each billing read sends the `ETag`, thus a `304` answer costs nothing. The kind
  lookups and the billing reads share the limit of 8 `gh` children with the other requests.
- Merge queue budget: GitHub gives the live queue and the head branch of a pull request only
  through GraphQL, which has its own budget of 5,000 points each hour. The check for queues is
  one GraphQL query for each 100 repositories, 1 point, at the start and every 10 minutes. A
  repository whose check failed is checked again on the next refresh. On each refresh, `ha`
  reads the issue events of each repository that has a queue through REST, with the `ETag`. A
  page that did not change costs nothing. A new event moves each older event one place down,
  thus each page changes. A refresh after a new event costs one request for each page that it
  reads: up to 10 for each repository with a queue, which is 600 requests each hour at a 60
  second interval. `ha` reads the live queue through GraphQL only while the queue can hold a pull request: the events
  show a pull request that joined and did not leave, the last read held a pull request or
  failed, or the events could not be read. A busy queue thus costs 1 GraphQL point on each
  refresh, and an empty queue costs none. The status line shows the core budget only. A GraphQL
  answer does not change it.
- `ha` does not trust each answer that GitHub gives with success. GitHub can answer a list with
  success and still give a list that is empty or short. On 2026-10-22, `gh repo list` exited 0
  with `[]` about one time in 20, and the next call gave the full list. Thus `ha` compares each
  list with the last good list of the same query:
  - When a list leaves out a run or a repository that the last good list held, `ha` reads that
    item directly. When the item is still there, the list is suspect. When GitHub answers `404`,
    or the run does not match the query now, or the repository is archived or moved, `ha`
    accepts the shorter list. Thus a deleted run or repository leaves the board.
  - When a list of runs is empty, `ha` reads the newest run of the repository. When that run
    matches the query, the empty list is suspect. This covers the first refresh after a start,
    which has no last good list.
  - A GraphQL answer that holds an error of another type than `NOT_FOUND` or `FORBIDDEN` counts
    as a failed read, also when it holds data, because GitHub gives `null` for a field that
    failed.
  - A run created before the lookback is not missing, because the query does not ask for it. A
    run older than the oldest run of a list that GitHub cut at 1,000 runs is not missing either.
- A failed read and a suspect read of the recent runs have the same result. The board keeps the
  last good runs of the repository, and the status line names the repository and the reason, for
  example `⚠ acme/widgets: GitHub left out run 39149840084`. A suspect sweep for active runs
  does not throw away a good recent answer. The board then shows the recent runs and the active
  runs of the last good sweep, and the status line names the reason. The sweep runs again on
  the next refresh. The next refresh asks GitHub again with no
  `If-None-Match`, thus a suspect answer does not come back as a free `304`. A suspect or failed
  owner list keeps the last good list of the owner.
- The run rows of a repository whose last read failed or was suspect show `💤` before the
  repository name, because those rows are the last good runs and can be old. After a suspect
  sweep with a good recent answer, the rows are the recent runs and the runs of the last good
  sweep, and they show the mark too. While a repository
  or an owner is stale, the status line shows `💤 stale since 11:42 (2 repos, 1 owner)` in place
  of `updated … ago`. The time is the earliest last good read or list of the stale targets,
  `11:42` for today and `10-21 11:42` for an earlier day. After a suspect sweep, the time stays
  the time of the last read in which both answers were good. A status message does not hide this
  part. The mark and the part go away after the next good read.
- A failed read of a merge queue shows after the name of its repository as `merge queue: …` (the
  entries) or `merge history: …` (the events), and the board keeps the last good rows. A failed
  check for queues shows as `merge queues: …`.
- When the first refresh can read no target, `ha` does not show an empty board. It restores the
  terminal, names each repository and each owner that failed with its error, and stops with exit
  status 1. A repository whose fetch succeeds with no runs is a target that `ha` read. An owner
  list that GitHub cut at the limit is a warning, not a failure. When one of the errors is a
  404, `ha` adds a hint: GitHub answers 404 for a repository that does not exist, and also for a
  private repository that this `gh` account cannot read. `gh auth status` shows the account. A
  later refresh in which each request fails does not stop `ha`, because the board keeps the
  last good runs. When the first refresh ends with no request left in the API budget, each
  failure can be the spent budget. Then `ha` keeps the view and waits for the reset, and the
  first refresh after the reset decides.
- The view clears the whole screen when it starts. Thus no text of the shell shows under the
  view, also in a terminal that has no alternate screen, for example mosh. The clear does not
  ask the terminal for the cursor position, thus `ha` also starts on a terminal that does not
  answer that query.
- `ha` needs a terminal. When its standard output is not a terminal, it stops with exit
  status 2. Exit status: 0 success, 1 a failure of `gh` or of the terminal, or a first refresh
  that read no target, 2 a usage or configuration error.
- The Home Assistant CLI also installs a binary named `ha`. When you have both tools, the one
  that comes first on `PATH` runs.
- To install: `cargo install --git https://github.com/timmattison/tools ha`
