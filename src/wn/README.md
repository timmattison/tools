# wn (what's next)

- Walks a chain of GitHub issues in the order it is written — `wn "#277 → #278 ∥ #279 → #280"`
  — and names the first one that is still open. Prints one row for each issue in the chain,
  in order, with its state and its one-line title, then the command that starts the next one:
  `Start #278 next with 'si 278'`.
- `si` is a shell function you supply — this repository ships none — and it is the default
  because it is the name the plans here are written with. Set `WN_START_COMMAND` to name a
  different one, and it goes in as it is written, whole command lines included:
  `export WN_START_COMMAND='gh issue develop'` makes the answer read
  `Start #278 next with 'gh issue develop 278'`. An empty value falls back to `si`.
- An open pull request is work that exists already, so the answer names no start command for
  it, and none for the issue it closes. It tells the reader to finish the pull request instead,
  and it names the issue that pull request closes when the plan names one:
  `Finish PR #515 (closes #512) next: review it and merge it`. The summary of a plan writes the
  same step as `→ PR #515 (closes #512)  review it and merge it`, with its words in the column
  where the other streams write their start commands. A plan that says `#4 (in flight, PR #15)`
  thus sends the reader to review and merge `#15`, and not to start `#4` a second time. A step
  that names only the issue of an open pull request, such as `#512`, gets the same answer, in
  whichever stream it stands.
- Every separator means the same thing: the issue on the left comes before the issue on the
  right. `→`, `->`, `∥`, `||`, `─`, `━`, `═`, a comma, and a semicolon all read as "then", so a
  chain pasted out of a plan works whichever way it was typed. The double bar is read as an
  arrow on purpose, because a chain handed to `wn` is a chain somebody decided to walk in order.
  The three horizontal strokes of the box-drawing block read as "then" because a picture of one
  line is a chain: a reader who draws `#1 ──→ #2` draws the tail of the arrow with a stroke, and
  without those strokes the run `──` reaches the chain reader as one token and earns a refusal.
  Quote the chain: a shell reads an unquoted `#` as the start of a comment.
- The chain comes out of the first input that holds one: the argument, then standard input,
  then the system clipboard, then a run of `claude` that builds a plan. A chain almost always
  starts as text somebody copied out of a plan, an issue, or a comment, so `wn` alone answers
  the chain you just copied. A pipe still outranks the clipboard, because a pipe is explicit,
  and an empty pipe walks on to the clipboard — a run whose parent handed it `/dev/null` did
  not ask for an empty chain. Set `WN_NO_CLIPBOARD` to any value with a character in it to turn
  the clipboard off. An empty value leaves the clipboard on, because an exported but empty
  variable is a common accident. The clipboard is also the cache a run of `claude` writes its
  plan to, so a reader who turns the clipboard off turns that cache off with it: every bare
  `wn` then pays for a new run and keeps nothing.
- In a mosh-rs session, the clipboard is the clipboard of your client computer. `wn` reads the
  chain through the `pbpaste` shim that the mosh-rs server puts on `PATH`, and it keeps a plan
  through the `pbcopy` shim. A read needs `MOSH_ALLOW_PASTE=1` on the client. When paste is
  off, the shim runs the next `pbpaste` on `PATH`, which is the `pbpaste` of the server.
- One GraphQL query through `gh` answers every number of the chain, so a chain of six issues
  costs one round trip and one unit of the rate limit, and the credential is the one `gh`
  already holds. Each round of blockers that stand nowhere in the chain costs one query more, as
  the order check below says. Pull request numbers work too: merged counts as done, and closed
  without a merge counts as dropped. An issue closed as not planned or as a duplicate is marked
  `⊘` rather than `✓`, because the chain walked past it rather than through it.
- Two things earn a note under the answer. A number the repository does not have is reported
  and never named as the next step, and the run exits `1` — a typo in a chain of six is
  otherwise invisible, because the other five still name a step to take. An issue that is
  closed after the next one is reported as done out of order, because the plan in your head is
  then wrong and nothing else would say so.
- A plan of parallel work is a second shape of input, and it is not a change to the first one.
  The `plan-parallel-work` skill writes a plan as a set of streams, each with an `Order` field,
  and the streams run at the same time. `wn` reads the whole plan and names the step to take
  in every stream, under one summary that carries all of them. All three written forms work: the
  records a terminal prints, the Markdown table a file holds, and the box-drawn table the report
  arrives on the clipboard as. No flag says which shape the text is, because the shape of the
  text already does, so `pbpaste | wn` answers a plan the same way it answers a chain. A table
  ends at the first line that is not a row of it, so a whole report pastes in cleanly: the
  Housekeeping table under the streams is not more work to start.
- One reader takes all three tables, under three rules. A line drawn out of `─ ━ ═ - = + : _`
  and the corners beside them carries no data, which deletes `┌─┬─┐`, `├─┼─┤`, `└─┴─┘`, the
  `+---+` of an ASCII table, and both dividers of a Markdown one — `| --- |` and the `|:--- |
  ---:|` that carries an alignment colon. A bar and a space stand in such a line as well, and
  they draw nothing, so the line holds three marks at the least: the empty row `|   |   |` is a
  row and never a rule, and a rule in its place would cut a row that wraps in two. A row splits
  on the bar and never on a column position, so an em dash or a Japanese character inside one
  cell shifts no cell after it. A row that wraps onto a second line joins the row above it, and
  three readings say which lines wrap. The `├─┼─┤` rules give the first one wherever they stand
  between two rows: a row opens under a rule and takes every line up to the next one. That
  reading asks nothing of the cells, so a wrap that falls in the middle of a chain — between a
  step and the annotation in parentheses that follows it, or between two steps — stays one row.
  A Markdown table gives the second: a body that opens with `| --- |` writes one row on each
  line, because one row of a Markdown table is one line. An empty `Order` cell there is a stream
  that names no chain, and `wn` names that stream rather than dropping it. A table that carries
  neither mark gives the third and is read by its `Order` cell: that cell is empty or it opens
  with an arrow, because a step of a chain never does. Reading the first cell would be simpler
  and wrong — a label wraps as readily as a chain. The header names the column count, so a row
  that splits into another one holds a bar nobody escaped, and `wn` prints that row and exits
  `2` rather than reading its `Notes` as a chain.
- Two fields are read for numbers: `Order`, which is a chain, and `Waits for`, which is a set
  and stands below. `Stream`, `Zone`, and `Notes` are never read for numbers, and that rule is
  what makes the feature work: `Notes` is prose about code, and prose about code is full of
  numbers. `main.rs:1566-1650` is not `#1566` and `#1650`, and `265 lines apart in a 5113-line
  file` is not `#265` — though `#265` is a real issue of this repository, and in one plan it is
  the first step of another stream of that same plan. The digits alone cannot part a count of
  lines from the number of an issue. Only the field they stand in can.
- A pull request and the issue it closes are one step, not two. `PR#344 (#341)` gets one row,
  and the row writes the pair the same way, so the reader sees which number is the work. A pull
  request alone writes `PR#344`, and an issue writes the bare `#344`. The state of that row is
  the state of the pull request, because the pull request is the work. `wn` asks GitHub about
  both numbers, and a pair whose two states disagree earns a note — a merged pull request whose
  issue is still open is a real condition, and nothing else reports it.
- A plan writes that pair the other way round as well, and it writes prose beside it: `#4 (in
  flight, PR #15)` is the issue `#4` whose work is the pull request `#15`, and `#12 (human)` is
  one issue with a note about who does it. So a group in parentheses annotates the step to its
  left and never opens one. Inside a group, only a word carrying the `#` is a number, and a `PR`
  in front of one marks that number as the work — which is why `#4 (in flight, PR #15)` gives the
  row `PR#15 (#4)`, the same step `PR#344 (#341)` gives. Every other word is prose that `wn`
  drops, so `#4 (30-line window)` holds one number: the `30` carries no hash. That prose holds a
  parenthesis as readily as a word, so a group counts its depth and the parenthesis that brings
  the depth to zero is the one that closes it: `#4 (a note (see the docs)) → #7` is two steps,
  and `#4 (in flight (rebasing), PR #15)` still gives the row `PR#15 (#4)`. A group that never
  closes is refused, because where it ends is a guess — and a nested parenthesis closes the group
  it opened and no other, so `#4 (a (b) c` is refused as well.
- One GraphQL query answers every number of the plan, as it does for one chain. A plan of seven
  streams and eighteen numbers costs one round trip and one unit of the rate limit, and a number
  that stands in two streams is asked about once and reported in both. Each round of blockers
  that stand nowhere in the plan costs one query more, as the order check below says. A stream
  that names a number the repository does not have keeps its row and its note, the other streams
  still answer, and the run exits `1`.
- A fifth column carries the one edge a table of streams could not: one stream that waits for a
  step of another. `Waits for` stands beside `Stream`, `Order`, `Zone`, and `Notes`, it is
  matched with the case ignored as those four are, and the record form writes it as the field
  `Waits for:`.

  ```
  | Stream | Order | Waits for | Zone | Notes |
  |--------|-------|-----------|------|-------|
  | S0 — daemon leak | #96 | | crates/tsm (serve.rs) | Do first, solo. |
  | S1 — lifecycle | #91 | #96 | crates/tsm (kill.rs) | |
  | S2 — install | #89 → #94 | #96, #91 | crates/tsm (shell-init) | Same hotspot as S1. |
  | S3 — keymap | #86 | | packages/web | Disjoint. |
  ```

  A plan that wrote that edge in a callout above the table instead sends two of three readers at
  work that is blocked, and the answer is wrong in the one direction that costs a morning. The
  plan did not lie. The table carried no edge.
- The cell holds steps, in the shape `Order` holds them: `#96` is one step, `#96, #91` is two,
  and `PR#344 (#341)` is one step that holds a pair. A separator inside the cell says nothing
  about order. `Order` is a chain and `Waits for` is a set, so `#96 → #91` and `#96, #91` mean
  the same thing — both numbers must finish before the stream starts. Reading the cell as a
  chain would claim an edge from `#96` to `#91` that the plan never wrote. A cell that names
  the issue of a pair some `Order` writes reaches that pair. `#341` in a cell reaches the step
  `PR#344 (#341)`, because the two numbers name one piece of work. One piece of work is one
  row, and a wait on the issue of a pair names no second thing to start.
- Every step of the cell comes before the first step of the stream, and before that step alone,
  because the steps inside the stream keep the edges `Order` already gives them. The plan above
  thus draws `#96 → #91`, `#96 → #89`, `#91 → #89`, and `#89 → #94`. That is a graph, and it is
  the graph a picture draws, so a plan that carries such an edge answers the way a picture
  answers and earns no second report: one row for each step in a topological order, `→` on every
  ready step and `·` on a blocked one, `waits for #96, #91` on the row of `#89`, and one line
  for each step somebody can take now. The plan above names `#96` and `#86` while every issue is
  open, and it names `#91` and `#86` once `#96` is closed.
- An empty cell is a stream nothing outside it blocks, and it is the common case. An absent
  column is a plan with no cross-stream edge at all, which is every plan written before this
  landed: such a plan still answers as one block for each stream under one summary, and
  nothing about it changed. A cell that names the first step of its own stream draws no edge
  either, because such an edge runs from a step to itself and says nothing. A cell that names
  the issue of that first step draws no edge for the same reason, because that issue names
  that same step.
- Three things are refused. A cell whose text is not a step earns the message a bad `Order` cell
  earns, naming the stream and the text: `after the leak lands` names no issue, and the reason a
  stream waits is prose that belongs in `Notes`. An order that returns to itself is a cycle, so
  `wn` names the numbers that hold the knot and exits `2` without asking GitHub anything. Two
  streams that wait for each other are the common shape of one, and a cell that names a later
  step of its own stream is another: that cell says the step comes before the first step of the
  stream while `Order` says the opposite, and one half of a contradiction is no answer. A
  blocker the repository does not have keeps its row and its note, and the run exits `1`,
  because a blocker that is a typo is a stream that waits forever.
- Every plan is held to what its own issues say comes first, because a person or a run of a
  model writes the plan and either can get the order wrong. The query asks for the body of
  every issue, and a body names a blocker in the shape the `to-issues` skill writes: a list item
  or a paragraph under a `Blocked by` or `Depends on` heading, or a block that starts with that
  label, as in `**Blocked by:** #12`. A heading is a block too, so `## Blocked by #12` names #12
  on the line of the heading. The URL of an issue or a pull request of the repository, as in
  `https://github.com/owner/name/issues/12`, names #12 the same way, and so does `owner/name#12`.
  Both forms ignore the case of the owner and the name, and either form of another repository
  names nothing. Only the numbers at the start of a block count, so `It can run beside #169.`
  under the heading blocks nothing. A paragraph after the list names nothing when words follow its
  numbers, because an author writes notes on a list after it. So `#79 also changes the view.`
  under the list blocks nothing. But `#79` alone, a paragraph with its own label, and a paragraph
  under a later heading still name their numbers. In a section that holds no list, `#79 also
  changes the view.` names #79. A phrase in the middle of a sentence counts
  for nothing either, because a line of a tracker such as `#12 (blocked by #11)` says what blocks
  another issue. A number struck through, as in `~~#21~~`, counts for nothing, because an author
  strikes a blocker through to take it back. A number inside an HTML comment, as in
  `<!-- - #31 -->`, counts for nothing, because GitHub does not show a comment and an issue
  template writes its examples in one.
- A plan that puts an issue before its own blocker is refused, and the run exits `2`: `the order
  puts #170 before #168, but #170 says it is blocked by #168`. That is the plan that sent a
  reader to #170. A blocker the plan leaves out joins the answer instead, and the answer then
  reads the way a picture reads, with `waits for #168` on the row and the note `#170 waits for
  #168: the issue says so, and the order does not.` A blocker that stands nowhere in the plan
  costs one more query for each round of such blockers. Only an open issue names a blocker, and
  a finished blocker changes nothing, so work that is already done never refuses a plan. Any
  other blocker holds work back. An open one joins the answer with the blockers it names in
  turn, and a number the repository does not have joins it as a step that nobody can start,
  because nothing is known about it. A chain goes through the same check, so `wn "#170"` names #168 first. A blocker that
  the order holds only through finished work, or only in another stream, joins the answer the
  same way. Without that wait, the answer names the issue while its blocker is open. A plan of
  streams that names one number in two orders answers while no issue adds a wait to it and
  neither order puts an issue before its own blocker, and once an issue adds a wait, the answer
  must be a graph and a graph cannot hold that cycle, so the run exits `2` and names both: `the
  order returns to #1 and #2, and #5 waits for #6`.
- A plan drawn as a picture is a third shape of input, and it says the one thing that no chain
  and no table says: two streams that join.

  ```
  #242 ──→ #247 ──┐
                  ├──→ #249  (gallery)
  #246 ──→ #248 ──┘
  ```

  That picture says four things. Do `#242` before `#247`. Do `#246` before `#248`. Do both
  `#247` and `#248` before `#249`. Work the top row and the bottom row at the same time, because
  nothing joins them until `#249`. A picture reads from left to right, always, and an arrowhead
  confirms that direction rather than sets it: a wire drawn with `──` alone says the same order
  as one drawn with `──→`.
- The meaning of a picture is its geometry, so `wn` builds a grid of the text and walks it under
  four rules. A connector character is a wire, and it names the sides it touches: `─` touches
  left and right, `│` touches up and down, and `┐` touches left and down. Two wires that face
  each other are one net, so one net runs from the first stroke of `──→` to the point of the
  arrow. A net has ports on its left and ports on its right, and a port is the text that stands
  beyond a free end of the net. Every left port comes before every right port, so the net that
  joins the two rows above, with the left ports `#247` and `#248` and the right port `#249`,
  draws two edges. A port is a step and not a bare number, so `#249  (gallery)` is the step
  `#249` and `gallery` is prose, as it is in a plan.
- The light set, the heavy set, and the double set all draw wires — `─ ━ ═`, `│ ┃ ║`, and every
  corner, tee, and cross beside them — and so do the ASCII spellings `-`, `|`, `+`, and `>`. An
  ASCII `-`, `|`, `+`, or `>` is a wire only when a neighbor on a side it touches draws a wire
  as well, and it draws no wire when the run it stands in ends at a letter. Prose holds all four
  of those characters, and a neighbor alone is too little: the two hyphens of `--hidden` stand
  beside each other, so a label such as `#249  (pass --hidden)` would run a wire through the
  prose of a port. `wn` reads the run and never the one character, so `a 30-line window` holds
  no wire, `(pass --hidden)` holds none, and `#1-->#2` holds one, because a digit and a `#` are
  no letters. A box-drawing character never stands inside a word, so it needs no such test.
- The readers are tried in one order: the JSON document first, the record form and the table
  form of a plan second, the picture third, and the chain last. A picture claims the text
  when one of its nets joins two steps that stand on different lines. That rule is what keeps
  `#1 ──→ #2` a chain, because both of its steps stand on one line. It claims the text as
  well when two nets or more each join a step on their left to a step on their right, those
  nets do not all stand on one line, one of them holds a box-drawing character, and no net
  of the text reaches a step on one side and nothing on the other. That second rule is what
  reads `#242 ──→ #247` over `#246 ──→ #248` — two streams that never join — as two rows
  of work rather than as one, because every wire of such a picture stands on one line. Each
  of the three tests beside the count keeps a text the chain reader answers: the lines keep
  `#1 ──→ #2 ──→ #3` a chain, the box-drawing character keeps a page of prose out, and the net
  that reaches nothing on one side keeps a chain somebody wrapped out — `#1 ──→ #2 ──→` with
  `#3 ──→ #4` under it, where the trailing `──→` says the order runs on. The price is a chain
  wrapped after a box-drawn wire: `#1 ──→ #2,` with `#3 ──→ #4` under it reads as two streams.
  A line with no wire and no step is ignored, so the fence of a code block costs nothing, and a
  picture indented out of a Markdown list gives the edges a picture at column zero gives.
- The answer names a state for every step. A step is ready when it is open and every step before
  it is finished, blocked when it is open and one step before it is not, and finished when it is
  done or dropped. `→` marks every ready step and `·` marks a blocked one, which is what those
  two marks already mean. Every ready step gets its own line — `Start #242 next with 'si 242'`
  and `Start #246 next with 'si 246'` — because two streams that join are two people who work at
  the same time, and an answer that names one step loses that. A blocked row names
  every step it waits for and never the first one alone: `waits for #247, #248`. That column
  takes its columns out of the window before the title does, because it is what the reader of a
  blocked row came for. The rows print in a topological order, and a tie goes to the step that
  stands first in the text, so each stream stays together.
- A picture `wn` claims and cannot follow earns a refusal and never a guess, because a guess
  sends somebody to the wrong issue. A leftward arrowhead is refused, because a picture drawn
  from right to left says the opposite order. A diagonal wire is refused, because a diagonal
  touches no side of a cell and the rule that makes two wires one net cannot read it. A stroke
  draws such a wire only when a neighbor on one of its four sides draws a wire as well, so the
  slash of `#249 (src/gallery)` beside a wire is the prose of a label and costs nothing. A port
  whose text is not a step is refused and named back: `A ──→ #4` reports `A`, because a stream
  label beside a wire is a plan this form does not carry. A net that reaches a step on one side
  and nothing on the other is refused as well, because the other half of that order is what
  nobody can guess. A cycle is refused and its numbers are named, because a cycle has no
  step to start and an answer of "nothing is ready" hides the reason. A net with no port at all
  is dropped without a word, which is why the border of a box-drawn table costs nothing.
- One GraphQL query answers every number of the picture, as it does for one chain and one plan,
  so a step that stands in two places is asked about once and reported in both. Each round of
  blockers that stand nowhere in the picture costs one query more, as the order check above
  says. The run exits `0` when the repository holds every number of the picture, `1` when the
  picture names a number the repository does not have, and `2` for a picture `wn` could not read
  and for a cycle. `wn` draws no graph back: the answer is the rows and what each row waits for,
  because a layout engine is a separate decision.
- A plan written as JSON is a fifth shape of input, and it is the shape a program hands back.
  The four written forms were each written for a person to read, and three of them carry layout
  the reader has to undo — a column width, a border, a cell that wrapped onto a second line.
  Layout is lossy. A box table that left a terminal 100 columns wide and arrives in one 80
  columns wide has been re-wrapped by whatever pasted it, and a `Notes` cell that lost its
  second line costs nothing while an `Order` cell that lost its second line costs a step. A
  document carries no layout at all, so a program that writes a plan writes this one.

  ```json
  {
    "version": 1,
    "streams": [
      { "id": "S0", "name": "daemon leak", "order": [{ "issue": 96, "waitsFor": [] }] },
      { "id": "S1", "name": "lifecycle", "order": [
        { "issue": 91, "waitsFor": [96] },
        { "issue": 94, "pr": 102, "waitsFor": [] }
      ] }
    ]
  }
  ```
- `wn` reads `streams` for the answer. The `order` array of a stream is a chain, so each step
  of it comes before the step after it. In one step, `issue` is the issue number, `pr` is the
  pull request that does the work of that issue — the same pair `PR#344 (#341)` writes, and it
  reaches the report as the row `PR#102 (#94)` — and `waitsFor` is the set of numbers that come
  before that step. `waitsFor` is the JSON spelling of the `Waits for` cell, and it reaches the
  same graph. A cell writes the pair as `PR#102 (#94)` and a `waitsFor` holds bare numbers, so
  a `waitsFor` that names the issue of a pair reaches that pair. One piece of work is one row
  in both readers, and a wait on the issue of a pair names no second thing to start. It stands
  on each step rather than on the stream, so a later step of a stream names its own blockers.
  `housekeeping` and `warnings` are read past: they stand in the document because the person
  who ran the skill wants them, and `wn` answers one question. The document above draws
  `#96 → #91` and `#91 → #94`, so it names `#96` while every issue is open and `#91` once `#96`
  is closed.
- JSON is tried first, before the tables and before the chain. A text whose first character
  that is not a space is `{` is a JSON document, and nothing else `wn` reads starts that way, so
  the claim is decided on one character and never on a partial parse. A text that starts with
  `{` and does not parse is an error and never a walk on to the next reader: a document with one
  missing brace would otherwise reach the chain reader, which would answer `"version" is not an
  issue number`, and that message names the wrong problem.
- A Markdown code fence around the document comes off before that character is read. A run of a
  model at a high level of effort writes the document it prints inside such a fence, and the
  reader paid for that run. The whole opening line comes off, because it carries the info string
  such as `json`, and a closing line of three backticks comes off after it. A fence that never
  closed keeps its body, because a run the deadline killed writes an opening fence and stops.
  The claim stays decided on one character: a fence is a wrapper this tool knows, and to take a
  known wrapper off a text is not to parse what stands inside it.
- Three things are refused, and each of them exits `2`. A `version` that is not `1` stops the
  run and names the version it read beside the version `wn` knows, because a consumer that
  guesses at a schema it does not know answers with the wrong plan. A document that is not the
  schema — a missing `streams`, a stream with no `order`, a step with no `issue`, a number that
  is not a number, a `repo` not written as `owner/name` in ASCII letters, digits, `-`, `_` and
  `.`, with at most 39 characters in the owner and 100 in the name — names the path in the
  document, so `streams[1].order[0].issue` says where to look. A cycle names the numbers that
  hold the knot, as it does for a picture and for a `Waits for` column. A `waitsFor` that names
  a step of its own stream is refused by none of those: it is an edge `order` already carries.
- An empty `streams` array is a plan with no work in it, and that is not an error. The answer
  reads `The plan holds no work. Nothing to start.` and the run exits `0`, and it asks GitHub
  nothing at all. Every other JSON plan earns the report a picture earns: one row for each step
  in the order of the work, `→` on every ready step and `·` on a blocked one, the work each
  blocked row waits for, and one line for each step somebody can take now. A JSON plan
  is a graph, a table with a `Waits for` column is the same graph, and one report answers both,
  because two reports of one question drift apart.
- A run of `claude` is the fourth input, after the argument, standard input, and the clipboard.
  The reader who typed `wn` with an empty clipboard has a repository full of open issues and no
  plan, that plan is one `claude` run away, and `wn` already knows the repository — so `wn`
  builds it rather than stopping with `the clipboard is empty`. The order is still the order of
  how loudly each input was asked for, and a run that costs money and about a minute of waiting
  is the quietest of the four: it answers only when the other three did not.

  ```
  $ wn
  wn: no plan to read. Building one with claude…
  ⠹ plan-parallel-work: reading the backlog… 4m12s of 10m0s · Bash: Check wn CLI flags

  → #96  fix the daemon leak
  · #91  archive a killed session   waits for #96
  → #86  the keymap panel

  Start #96 next with 'si 96'
  Start #86 next with 'si 86'

  The plan is on the clipboard. Run wn --refresh to build a new one.
  ```
- The run is `claude --print --output-format stream-json --verbose --allowed-tools …` with the
  prompt `/plan-parallel-work --json` on standard input, in the directory `wn` was run in, and
  `wn` reads the document out of the stream it writes. It looks for `claude` in `PATH`, then
  `~/.local/bin/claude`, then `~/.claude/local/claude`, then `/usr/local/bin/claude`, and the
  first one that answers `--version` is the one. It names the tools the skill needs rather than
  reaching for `--dangerously-skip-permissions`: a run under `--print` has no terminal to answer
  a permission prompt with, and a tool that reaches for the bypass on behalf of its reader has
  made a decision that is not its to make. The line that says a run is happening and the moving
  line under it both go to standard error, so a pipe still gets the document alone.
- The moving line says two things a reader acts on, and one measured run is why. That run took 9
  minutes and 36 seconds against a deadline of 10 minutes, and for all of that time the line
  carried one constant — so a run that worked and a run that had died eight minutes earlier
  painted the same words, and the reader killed a run that worked or waited on a run that was
  gone. **How long the run waited, and how long it may**: `4m12s of 10m0s`, whole seconds, cut
  and never rounded, against the deadline `WN_PLAN_TIMEOUT` names. **Which tool the run just
  reached for**, with the words the run wrote for that reach: `Bash: Check wn CLI flags`. The
  braille frame is evidence of neither — a steady tick keeps it moving while the run holds one
  API call open, and that same measured run held one for 128 seconds. `--output-format
  stream-json` is what makes the second fact reachable: the run then writes one JSON object for
  each event, as the event happens, and `wn` reads them one line at a time on a thread of its
  own. The line is cut to the window it is painted in, so a long reach never wraps, and nothing
  is painted at all when standard error is not a terminal.
- The clipboard is the cache. A second `wn` a minute later must not pay for a second run, so the
  document goes on the system clipboard and the next run reads it back through the clipboard
  input that already stands. No second cache, no second reader, and no file to go stale in a
  directory nobody looks in. **The run overwrites what is on the clipboard.** It happens only
  when every other input was empty, and the tool says so on the line under the answer. Three
  things follow, and all three are the right behavior: the plan lives exactly as long as the
  reader does not copy anything else, and a plan somebody threw away was cheap to rebuild; a
  plan on the clipboard is a plan the reader can paste, into an issue, into a comment, or into a
  second terminal; and `wn` never runs `claude` twice in a row by accident, because the document
  it wrote is the document the next run reads. A document that could not be read never reaches
  the clipboard, because a bad plan there is a bad plan every later run reads. A clipboard that
  could not be written earns a note and not a failure — the answer is right, and the one cost is
  that the next run builds a new plan. On X11 a clipboard belongs to the process that set it, so
  a machine there can lose the plan the moment `wn` exits, at that same cost. Holding `wn` open
  until another program takes the clipboard is the only other answer, and a `wn` that does not
  exit is worse than a plan that has to be built twice.
- `wn --refresh` runs `claude` whatever the other inputs hold, and it replaces the clipboard with
  what comes back. It is the one way past a plan that is still on the clipboard and no longer
  true. A plan older than a day says its age under the answer — `This plan was built 3 days ago.
  Run wn --refresh to build a new one.` — because a plan is a claim about a backlog, a backlog
  moves, and that note is the only thing that would tell the reader. `wn` reads the `generated`
  field of the document for it, and a document that names no moment says nothing about its age.
- A plan on the clipboard is for one repository. A JSON plan names that repository in `repo`,
  written as `owner/name`, and the `plan-parallel-work` skill writes it into every JSON plan.
  `wn` compares it with the repository of the run, which is the repository `--repo` names, or
  else the repository of the current directory. Letter case does not count, because GitHub
  names a repository without regard to it. When the two are not the same, `wn` stops before it
  asks GitHub about any issue and exits `2`:

  ```
  $ wn
  wn: the plan on the clipboard is for owner/a, and this run is for owner/b.
  CAUTION: wn --refresh REPLACES WHAT IS ON THE CLIPBOARD. WHAT IS ON IT NOW IS LOST.
  Run wn --refresh to build a new plan, or run wn --repo owner/a to answer the plan on the clipboard.
  ```

  Issue numbers repeat across repositories. When `wn` answers a stale plan against another
  repository, it names real issues of that repository. The rows show the wrong titles and the
  wrong states, and the start line sends the reader to an issue that is not in the plan. The
  message writes nothing out of the clipboard except the repository the plan names, because a
  clipboard holds a password as readily as it holds a plan.
- Only a text from the clipboard gets that check. A plan the reader passes as an argument or on
  standard input is not refused, because the reader chose it on purpose and `wn --refresh` does
  not replace it. A plan this run built is not refused either, because a run that builds refuses
  a `--repo` for another repository before it runs `claude` (see the refusals below). A text
  that names no repository gets no check and answers as before: a chain, the records of a plan,
  a Markdown table, a box-drawn table, a picture, and a JSON document without `repo`. The run
  asks the skill for `--json`, so a plan `wn` built and kept names its repository in the usual
  case.
- Set `WN_NO_CLAUDE` to any value with a character in it to turn the run off, which gives back
  the error a run with no chain printed before. An empty value leaves it on, because an exported
  but empty variable is a common accident. `WN_PLAN_TIMEOUT` names the seconds a run may take,
  and it is 1560 by default — twice the longest run anybody measured. Three runs at `xhigh` on
  this repository on 2026-09-05, over 57 open issues and 8 open pull requests, took 576, 624 and
  780 seconds. The first of the three ran at whatever level the machine picked, before the tool
  named one. **The spread of 25% between the last two, on one repository and one day, is why the
  deadline doubles the longest rather than adding a margin to it.** A deadline is a bound on a
  runaway run and never a target, and it stands on the dearest level a reader can ask for and
  never on the default one. The earlier 600 was set against no model at all, and it would have
  killed two of those three runs.
- The run says what it cost, and a run that failed and printed an envelope says it as well,
  because such a run spent the money before it failed. One line follows it on standard error,
  where the moving line stood:
  `plan: $0.28 · claude-opus-5[1m], claude-haiku-4-5 at effort high · 32 in, 420 out, 94k cache
  read, 61k cache write · 1.3s`. The document still goes to standard output alone, so a reader
  who pipes that output gets the plan and nothing else. The numbers cover the subagents the skill
  dispatches: one measured run of a parent and a subagent on two different models carried both
  models in its `modelUsage`, and its `total_cost_usd` was the sum of the two to the last digit.
  The token counts come out of `modelUsage` for that same reason — the top-level `usage` of that
  run counted the last turn of the parent alone, 10 input tokens against the 30 the parent really
  read. The token counts and the seconds are cut and never rounded, so neither of them names more
  than the run reached. The dollars are rounded to the place they are written at, so the price is
  not a ceiling. A number the run leaves out costs its clause of the line and never the plan,
  because the plan is already paid for.
- **The run names its own model and its own level of effort**, and neither is the machine's
  default. How long a plan takes and what it costs are properties of the model that builds it
  and of the level it works at, so a tool that named neither had neither property: the same
  command, on the same repository, on the same day, ran on one model on a machine configured
  for Opus and on another on a machine configured for Sonnet. Neither reader could predict the
  other's wait, and no deadline bounded a run whose speed nobody chose. `WN_PLAN_MODEL` names
  the model and it is `opus` by default — the alias and not an id, so the tool always asks for
  the newest model of that family: an id retires, and a build that named a retired one would
  refuse every run its reader had set no variable for. `WN_PLAN_EFFORT` names the level, one of
  `low`, `medium`, `high`, `xhigh` and `max`, and it is `low` by default, which a measurement
  picked rather than a guess: four runs on this repository, one at each level, gave four plans
  that all held — none put two issues that edit one file in parallel streams, and none
  scheduled a consumer before its producer — so the cheapest level won. It takes 184 seconds
  and $1.63 where `xhigh` takes 397 and $2.30, and it placed more of the backlog than any of
  the other three. The `xhigh` run also wrapped its document in a fenced code block, which
  JSON mode forbids. That run is what put the fence rule in: `wn` takes a Markdown fence off a
  text before it claims the text on the opening brace, so the document of the dearest run reads.
  The fence changes none of the numbers above, so `low` is still the default. A reader who wants
  the tool to think harder names the level. The doc comment beside the constant in
  `src/wn/src/build.rs` carries the four runs. The level is
  also the level the report names — the envelope
  carries no field that names one, so a report can only name the level the run asked for, and
  every run now asks for one.
- These things refuse, and each exits `2`. A directory that is in no repository `gh` can name is
  refused before the run, not after it: the skill plans the repository of the directory `wn` was
  run in, and its gather script turns a `gh` or a `git` failure into a warning rather than a
  crash, so a run there would spend a minute and real money and would then answer that the plan
  holds no work. One cheap `gh repo view` refuses it first. That same call names the repository
  of the directory, and a run that builds refuses a `--repo` that names another repository,
  before it runs `claude`. The plan is always for the repository of the directory, and `wn` asks
  GitHub about the repository `--repo` names, so such a run would answer the numbers of one
  repository with the issues of the other. Letter case does not count. The message names both
  repositories and two repairs: run `wn` in a checkout of the `--repo` repository, or leave
  `--repo` out to plan and answer the repository of the directory. It names no `wn --refresh`,
  because that run builds for the directory as well. `wn --refresh` with `WN_NO_CLAUDE`
  set asks for two things at once — `--refresh` builds a plan by running `claude`, and the
  variable turns that run off — so the message names both and says to unset the variable. A
  `WN_PLAN_TIMEOUT` that names no number of seconds is refused and named back:
  `WN_PLAN_TIMEOUT=10m` is such a value, and so is `WN_PLAN_TIMEOUT=0`, because a zero is a
  confusing way to spell `WN_NO_CLAUDE`. A `WN_PLAN_TIMEOUT` that names more seconds than a run
  waits is refused as well, and the message names the cap of 31536000 seconds, which is one year:
  a longer value names no run a person starts, and the largest of them build a deadline the clock
  cannot hold. A machine with no `claude` earns a message naming the four paths it looked in and
  naming `WN_NO_CLAUDE` for a reader who wants no run at all. A run that outlives its deadline is
  killed and not left behind, because a `claude` nobody waits for keeps spending. The two pipes
  are read to their end before that wait is judged: `claude` writes the whole envelope and only
  then exits, and those two moments are not the same moment, so a run killed between them holds a
  finished plan in the pipe. A run that had finished one answers with it, and the deadline stands
  on standard error above the price. A run that had finished none is refused, the message names
  the seconds and `WN_PLAN_TIMEOUT`, and it quotes the end of what the run printed — a reader who
  paid for ten minutes must be able to tell a run that was working from a run that never started,
  and every run opens with the same event, so only the end of the stream says which of those two
  this run was. A `claude` with no account earns a message naming `claude login`. A run that
  fails for a reason only `claude` knows is named back with that reason, out of the envelope it
  printed: a failing run prints one as well, `claude` writes the sentence a reader can act on
  into it, and standard error carries a machine tag such as `[claude-code:unrecognized_model]`
  that names the fault without saying what to do about it. A run that printed no envelope is
  named back with the reason on whichever pipe carried it. A run that prints nothing at all is
  named back as a run of `claude`. A text the run printed that no reader can read is blamed on
  the run: the message reads `the run of claude printed a plan wn cannot read`, carries the
  reason of whichever reader refused the text, and quotes the first line of it. It names no
  clipboard, because the plan is on none. The reader typed that text nowhere and pasted it
  nowhere — `wn` ran `claude`, waited about a minute, and paid for the run — and a message about
  a backtick names neither the run nor the problem. The first line is what tells the reader the
  shape of what the run printed. A run that answers with something that is no JSON envelope is
  refused before that reader ever sees it, and the message names what the run printed: the fault
  is in the run and a refusal that named the plan would send the reader to look in the wrong
  place. A `WN_PLAN_EFFORT` that names none of the five levels is refused and named back, and the
  message names the five. A `WN_PLAN_MODEL` that opens with a dash is refused, because such a
  value is a flag: a variable that can put a flag on the command line of the run decides what the
  run may do, and that decision is yours and never this tool's. Both refusals stand before the
  run, so a mistake in either variable costs no money.
- Usage: `wn "#277 → #278 ∥ #279"`, `wn` (reads the clipboard, and builds a plan when it holds
  none), `wn --refresh`, `wn -R timmattison/tools "#1 → #2"`, `pbpaste | wn` (a chain, a whole
  plan, a plan drawn as a picture, or a plan written as JSON),
  `WN_START_COMMAND='gh issue develop' wn "#277 → #278"`, `WN_NO_CLIPBOARD=1 wn`,
  `WN_NO_CLAUDE=1 wn`, `WN_PLAN_TIMEOUT=900 wn`, `WN_PLAN_EFFORT=high wn`,
  `WN_PLAN_MODEL=opus wn`
- To install: `cargo install --git https://github.com/timmattison/tools wn`
