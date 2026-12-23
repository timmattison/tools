//! What ends `beta record`, and what it saves then.

use crate::terminal::{Parent, Run, READY};

/// A program that waits, with a child in its process group. The `sleep` ends by
/// itself, so a failed test leaves nothing behind for long.
const WAITING: &str = r#"#!/bin/sh
sleep 300 &
echo "$$ $!" > "$0.pids"
echo READY
wait
"#;

/// Gives `program` with SIGHUP set to ignore.
fn ignoring_a_hangup(program: &str) -> String {
    program.replace("#!/bin/sh\n", "#!/bin/sh\ntrap '' HUP\n")
}

/// Starts a recording of [`WAITING`], and waits until the program runs.
fn start_waiting() -> Run {
    let mut run = Run::start(WAITING, Parent::Plain);
    run.wait_for(READY);
    run
}

/// Asserts that the run exits with `code`, that it saved the output of
/// [`WAITING`], and that no process of the program stays.
fn assert_stopped(mut run: Run, code: i32) {
    run.assert_exit_code(code);
    assert!(run.recorded_output().contains(READY));
    run.assert_no_program_stays();
}

/// A closed terminal window, a dropped SSH session, and a killed tmux pane send
/// SIGHUP, and the terminal is gone immediately after it.
#[test]
fn a_hangup_saves_the_recording_and_ends_the_program() {
    let mut run = start_waiting();
    run.signal(libc::SIGHUP);
    run.close_terminal();
    assert_stopped(run, 129);
}

#[test]
fn a_sigterm_saves_the_recording_and_ends_the_program() {
    let run = start_waiting();
    run.signal(libc::SIGTERM);
    assert_stopped(run, 143);
}

/// The Ctrl-C key does not send this signal, because `beta record` sets the
/// terminal to raw mode. A `kill -INT` from a different process sends it.
#[test]
fn a_sigint_saves_the_recording_and_ends_the_program() {
    let run = start_waiting();
    run.signal(libc::SIGINT);
    assert_stopped(run, 130);
}

/// The program ends immediately after its output. The end of the program must
/// not stop the read of the output that the terminal still holds.
#[test]
fn the_last_output_of_a_program_is_in_the_recording() {
    let mut run = Run::start("#!/bin/sh\nseq 1 2000\necho LAST-LINE\n", Parent::Plain);
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.ends_with("2000\r\nLAST-LINE\r\n"), "{output:?}");
    let shown = run.shown();
    assert!(
        shown
            .split_once("Recording saved to")
            .is_some_and(|(before, _)| before.contains("LAST-LINE")),
        "{shown:?}"
    );
}

/// A connection that is slower than the program must lose no output on the
/// screen. The message about the recording comes after the output.
#[test]
fn a_slow_terminal_shows_all_output() {
    let mut run = Run::start("#!/bin/sh\nseq 1 60000\necho LAST-LINE\n", Parent::Plain);
    run.read_slowly_until_exit();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.ends_with("60000\r\nLAST-LINE\r\n"));
    let shown = run.shown();
    assert!(
        shown
            .split_once("Recording saved to")
            .is_some_and(|(before, _)| before.contains(&output)),
        "the terminal showed {} bytes for {} recorded bytes",
        shown.len(),
        output.len()
    );
}

/// The terminal is full when the program ends, so the write of the output
/// blocks. The output that `beta` did not show yet must still be in the
/// recording.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "macOS holds the program at its exit until beta reads all of its output"
)]
fn a_program_that_ends_records_all_output_when_the_terminal_takes_none() {
    let mut run = Run::start(
        "#!/bin/sh\nseq 1 6000\necho LAST-LINE\necho DONE > \"$0.done\"\n",
        Parent::Plain,
    );
    run.wait_for_file_with_a_full_terminal("program.done");
    run.wait_for_save_and_exit_without_a_read();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(
        output.ends_with("6000\r\nLAST-LINE\r\n"),
        "{} bytes recorded",
        output.len()
    );
}

/// The read of the keys blocks until a person types, so the end of the run
/// must not wait for it.
#[test]
fn a_program_that_ends_needs_no_key_to_end_the_recording() {
    let mut run = Run::start("#!/bin/sh\necho READY\nsleep 1\n", Parent::Plain);
    run.assert_exit_code(0);
    assert!(run.recorded_output().contains(READY));
}

/// The children of the program inherit the ignored signal, so the whole group
/// must end.
#[test]
fn a_program_that_ignores_a_hangup_does_not_outlive_a_stop() {
    let mut run = Run::start(&ignoring_a_hangup(WAITING), Parent::Plain);
    run.wait_for(READY);
    run.signal(libc::SIGTERM);
    assert_stopped(run, 143);
}

/// The program dies of the hangup, but its command does not.
#[test]
fn a_command_that_ignores_a_hangup_does_not_outlive_a_stop() {
    assert_command_ends_after_the_program("");
}

/// An interactive shell gives its command a group of its own, and the end of
/// the shell must not end the look at that group.
#[test]
fn a_command_in_its_own_group_that_ignores_a_hangup_does_not_outlive_a_stop() {
    assert_command_ends_after_the_program("set -m");
}

/// A shell that is not interactive, and `dash`, do not pass the SIGHUP on to
/// their background jobs. With `set -m`, the job has a process group of its own.
#[test]
fn a_background_job_of_a_shell_that_passes_no_hangup_on_does_not_outlive_a_stop() {
    let program = WAITING.replace("#!/bin/sh\n", "#!/bin/sh\nset -m\n");
    let mut run = Run::start(&program, Parent::Plain);
    run.wait_for(READY);
    run.signal(libc::SIGTERM);
    assert_stopped(run, 143);
}

/// A `nohup` job continues when a terminal closes, so it must continue after a
/// stop. The job writes its file after the stop. A look at its process ID is no
/// proof, because a zombie also has one.
#[test]
fn a_background_job_that_ignores_a_hangup_continues_after_a_stop() {
    let mut run = Run::start(
        r#"#!/bin/sh
set -m
(trap '' HUP; sleep 2; echo DONE > "$0.done") &
echo READY
wait
"#,
        Parent::Plain,
    );
    run.wait_for(READY);
    run.signal(libc::SIGTERM);
    run.assert_exit_code(143);
    run.wait_for_file("program.done");
}

/// Stops the recording of a program that runs `setup` and then a command that
/// ignores SIGHUP, and asserts that no process stays. The last line keeps the
/// shell from replacing itself with the command.
fn assert_command_ends_after_the_program(setup: &str) {
    let program = format!(
        r#"#!/bin/sh
{setup}
echo "$$" > "$0.pids"
sh -c 'trap "" HUP; echo "$$" >> "$1"; echo READY; exec sleep 300' sh "$0.pids"
echo COMMAND-ENDED
"#
    );
    let mut run = Run::start(&program, Parent::Plain);
    run.wait_for(READY);
    run.signal(libc::SIGTERM);
    run.assert_exit_code(143);
    run.assert_no_program_stays();
}

/// The recorded shell gives its command a process group of its own, and it runs
/// its trap only after that command ends. Thus the command must get the hangup
/// too.
#[test]
fn a_stop_reaches_the_command_in_the_foreground() {
    assert_program_handles_the_hangup("set -m\nsh -c 'echo READY; exec sleep 300'");
}

/// A suspended process does nothing with a SIGHUP until it continues.
#[test]
fn a_stop_reaches_a_suspended_program() {
    assert_program_handles_the_hangup("echo READY\nkill -STOP \"$$\"");
}

/// Stops the recording of a program that runs `commands`, and asserts that its
/// trap for SIGHUP ran. A program that gets the SIGKILL does not run its trap.
fn assert_program_handles_the_hangup(commands: &str) {
    let program = format!(
        "#!/bin/sh\ntrap 'echo GOT-HUP; exit' HUP\necho \"$$\" > \"$0.pids\"\n{commands}\n"
    );
    let mut run = Run::start(&program, Parent::Plain);
    run.wait_for(READY);
    run.signal(libc::SIGTERM);
    run.assert_exit_code(143);
    let output = run.recorded_output();
    assert!(output.contains("GOT-HUP"), "{output:?}");
    run.assert_no_program_stays();
}

/// Starts a recording of `program`, which writes much output after [`READY`].
/// Then it reads nothing, sends SIGTERM, and waits for the save.
fn stop_with_a_full_terminal(program: &str) -> Run {
    let mut run = Run::start(program, Parent::Plain);
    run.wait_for(READY);
    // The program fills the terminal in this time. A slow machine fills less of
    // it, and the test then passes without a blocked write.
    std::thread::sleep(std::time::Duration::from_secs(1));
    run.signal(libc::SIGTERM);
    run.wait_for_save_and_exit_without_a_read();
    run
}

/// The test reads nothing, so the write of the output blocks when the terminal
/// is full. Neither the save nor the end of `beta` can wait for that write.
#[test]
fn a_terminal_that_takes_no_output_does_not_stop_the_save() {
    let run =
        stop_with_a_full_terminal("#!/bin/sh\necho \"$$\" > \"$0.pids\"\necho READY\nexec yes\n");
    assert_stopped(run, 143);
}

/// The last words of a program come after the hangup. A write that blocks must
/// not keep them out of the recording.
#[test]
fn a_stop_records_the_last_output_when_the_terminal_takes_none() {
    let run = stop_with_a_full_terminal(
        r#"#!/bin/sh
echo "$$" > "$0.pids"
trap 'echo LAST-LINE; exit' HUP
echo READY
seq 1 200000
"#,
    );
    let output = run.recorded_output();
    assert!(
        output.contains("LAST-LINE"),
        "{} bytes recorded",
        output.len()
    );
    assert_stopped(run, 143);
}

/// The start message blocks on a terminal that takes no output. There is no
/// recording to save yet, so the signal must have its default action and end
/// `beta`. A `beta` that handles the signal continues after the message.
#[test]
fn a_stop_ends_a_start_message_that_blocks() {
    let mut run = Run::start(WAITING, Parent::FillsTerminal);
    // `beta` starts and blocks in this time. On a slow machine, the signal ends
    // the parent before that, and the test then passes without a blocked write.
    std::thread::sleep(std::time::Duration::from_secs(3));
    run.signal(libc::SIGTERM);
    let status = run.wait_for_exit();
    assert!(
        status.signal().is_some(),
        "the signal must end beta: {status}"
    );
}

/// Reads lines until the end of the input. A line that the program runs shows
/// `RAN`.
const READING: &str = r#"#!/bin/sh
echo "$$" > "$0.pids"
echo READY
while read -r line; do echo "RAN $line"; done
echo INPUT-ENDED
sleep 1
echo LAST-LINE
"#;

/// A person who set SIGHUP to ignore asked for the hangup to have no effect, so
/// the recording continues with no terminal until the program ends. The program
/// sees the end of its input, or a shell waits forever. The half-typed line
/// must not run.
#[test]
fn a_recording_that_ignores_the_hangup_continues_with_no_terminal() {
    let mut run = Run::start(READING, Parent::IgnoresHangup);
    run.wait_for(READY);
    run.press(b"half-typed");
    run.wait_for("half-typed");
    run.close_terminal();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.contains("INPUT-ENDED"), "{output:?}");
    assert!(output.contains("LAST-LINE"), "{output:?}");
    assert!(!output.contains("RAN"), "{output:?}");
    run.assert_no_program_stays();
}

/// An interactive shell with no startup file and no history file of the user.
/// Its prompt is `READY`.
const SHELL_AT_A_PROMPT: &str = r#"#!/bin/sh
echo "$$" > "$0.pids"
unset ENV
unset HISTFILE
PS1='READY ' HOME="${0%/*}" exec sh -i
"#;

/// An interactive shell does not end at one Ctrl-D after a half-typed line, and
/// it must not run that line.
#[test]
fn a_shell_with_a_half_typed_line_ends_when_the_ignored_terminal_closes() {
    let mut run = Run::start(SHELL_AT_A_PROMPT, Parent::IgnoresHangup);
    run.wait_for(READY);
    run.press(b"echo HALF-$((6*7))");
    run.wait_for("6*7))");
    run.close_terminal();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(!output.contains("HALF-42"), "{output:?}");
    run.assert_no_program_stays();
}

/// A command in the foreground takes the first end of the input, so the shell
/// needs a later one. One send of the end of the input does not end two commands.
#[test]
fn a_shell_with_a_command_that_reads_ends_when_the_ignored_terminal_closes() {
    let mut run = Run::start(SHELL_AT_A_PROMPT, Parent::IgnoresHangup);
    run.wait_for(READY);
    run.press(b"cat; cat\n");
    run.press(b"typed\n");
    // The echo of the terminal, and then the copy that `cat` writes.
    run.wait_for("typed\r\ntyped");
    run.close_terminal();
    run.assert_exit_code(0);
    run.assert_no_program_stays();
}

/// The command of a `bash` with no startup file.
const BASH: &str = "bash --norc --noprofile -i";

/// The command of a `zsh` with no startup file.
const ZSH: &str = "zsh -f -i";

/// The command of a `bash` in vi mode, with no startup file.
const BASH_VI: &str = "bash --norc --noprofile -o vi -i";

/// The command of a `zsh` in vi mode, with no startup file.
const ZSH_VI: &str = "zsh -f -o vi -i";

/// A line that shows `HALF-42` if a shell runs it, also only the part after
/// the `;`.
const HALF_LINE: &str = "echo no; echo HALF-$((6*7))";

/// The key that leaves the insert mode of a vi line editor.
const ESCAPE: &[u8] = b"\x1b";

/// What the terminal shows when the cursor moves to the left.
const CURSOR_LEFT: &str = "\u{8}";

/// What the terminal shows when the cursor moves to the right.
const CURSOR_RIGHT: &str = "\u{1b}[C";

/// Starts `shell` with the prompt [`READY`], types [`HALF_LINE`], and does not
/// submit it.
fn start_with_a_half_typed_line(shell: &str) -> Run {
    let program = SHELL_AT_A_PROMPT.replace("sh -i", shell);
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    run.wait_for(READY);
    run.press(HALF_LINE.as_bytes());
    run.wait_for("6*7))");
    run
}

/// Closes the terminal, and asserts that the shell ends and did not run the
/// half-typed line.
fn assert_the_line_does_not_run(mut run: Run) {
    run.close_terminal();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(!output.contains("HALF-42"), "{output:?}");
    run.assert_no_program_stays();
}

/// Ctrl-U removes only the text before the cursor of a vi line editor.
#[test]
fn a_vi_shell_with_the_cursor_in_the_line_does_not_run_it() {
    let mut run = start_with_a_half_typed_line(BASH_VI);
    run.press_and_wait(ESCAPE, CURSOR_LEFT);
    run.press_and_wait(b"F;aZ", "Z");
    assert_the_line_does_not_run(run);
}

/// Ctrl-U removes no text in the command mode of `bash`.
#[test]
fn a_bash_in_the_vi_command_mode_does_not_run_the_line() {
    let mut run = start_with_a_half_typed_line(BASH_VI);
    run.press_and_wait(ESCAPE, CURSOR_LEFT);
    // The cursor goes to the start of the line. `readline` draws that as a move
    // to the start of the row, and then to the right.
    run.press_and_wait(b"0", CURSOR_RIGHT);
    assert_the_line_does_not_run(run);
}

/// Ctrl-D does not end `zsh` in the command mode.
#[test]
fn a_zsh_in_the_vi_command_mode_ends_and_does_not_run_the_line() {
    let mut run = start_with_a_half_typed_line(ZSH_VI);
    run.press_and_wait(ESCAPE, CURSOR_LEFT);
    assert_the_line_does_not_run(run);
}

/// A key can change or interrupt the work of a command in the foreground, for
/// example an editor. The read ends after 3 seconds with no key.
#[test]
fn a_command_that_reads_single_keys_gets_no_key_from_an_ignored_hangup() {
    let mut run = Run::start(
        r#"#!/bin/sh
echo "$$" > "$0.pids"
set -m
sh -c 'stty -icanon -echo min 0 time 30; echo READY; keys=$(dd bs=100 count=1 2>/dev/null | od -An -tx1); echo "KEYS[$keys]"'
echo LAST-LINE
"#,
        Parent::IgnoresHangup,
    );
    run.wait_for(READY);
    run.close_terminal();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.contains("KEYS[]"), "{output:?}");
    assert!(output.contains("LAST-LINE"), "{output:?}");
    run.assert_no_program_stays();
}

/// Closes the ignored terminal of a script with no job control that runs
/// `commands`, and asserts that the script runs to its last line. `drive` brings
/// the script to the state in which the terminal closes.
///
/// The commands of such a script stay in its process group, so a Ctrl-C is a
/// SIGINT for the script too.
fn assert_the_script_continues(commands: &str, drive: impl FnOnce(&mut Run)) {
    let program = format!(
        r#"#!/bin/sh
echo "$$" > "$0.pids"
{commands}
sleep 3
echo LAST-LINE
"#
    );
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    drive(&mut run);
    run.close_terminal();
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.contains("LAST-LINE"), "{output:?}");
    run.assert_no_program_stays();
}

/// The user typed no key, so the program holds none that a Ctrl-C can drop.
#[test]
fn an_ignored_hangup_does_not_interrupt_the_command_of_a_script() {
    assert_the_script_continues("stty -icanon\necho READY", |run| run.wait_for(READY));
}

/// The program read the line that the user submitted, so it holds no key. A
/// person types the keys one by one, so the Enter comes alone.
#[test]
fn a_submitted_answer_does_not_make_an_ignored_hangup_interrupt_a_script() {
    assert_the_script_continues(
        r#"echo READY
read -r answer
echo "GOT $answer"
stty -icanon
echo SINGLE-KEYS"#,
        |run| {
            run.wait_for(READY);
            run.press_and_wait(b"yes", "yes");
            run.press_and_wait(b"\n", "SINGLE-KEYS");
        },
    );
}

/// The bytes after an Enter are a new line that the user did not submit, also
/// when one read holds both. No key comes at the prompt of the shell, so only
/// these bytes tell that the shell holds a line.
#[test]
fn a_half_typed_line_behind_a_submitted_answer_does_not_run() {
    let program = SHELL_AT_A_PROMPT
        .replace("unset ENV", "unset ENV\necho QUESTION\nread -r answer")
        .replace("sh -i", BASH_VI);
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    run.wait_for("QUESTION");
    run.press_and_wait(format!("yes\n{HALF_LINE}").as_bytes(), READY);
    assert_the_line_does_not_run(run);
}

/// A shell at a continuation prompt holds the first lines of a command that is
/// not complete. One Ctrl-D runs such a here-document.
#[test]
fn a_shell_with_an_unfinished_here_document_does_not_run_it() {
    let program = SHELL_AT_A_PROMPT.replace("sh -i", BASH);
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    run.wait_for(READY);
    run.press_and_wait(b"cat <<X\n", "> ");
    run.press_and_wait(b"HALF-$((6*7))\n", "> ");
    assert_the_line_does_not_run(run);
}

/// A command that a shell starts in a process group of its own. It shows
/// `GO-2`, but the echo of its keys does not contain that text.
const COMMAND_IN_ITS_GROUP: &str = "sh -c 'echo GO-$((1+1)); sleep 2'";

/// A command that a shell runs in its own process group, so the shell itself
/// stays in the foreground. It shows `GO-2` as [`COMMAND_IN_ITS_GROUP`] does.
const COMMAND_OF_THE_SHELL_GROUP: &str = "echo GO-$((1+1)); x=$(sleep 2)";

/// Types an unfinished here-document while `shell` runs `command`, and asserts
/// that the shell does not run it.
///
/// The terminal collects these lines, but the command does not read them. The
/// shell reads them after its command, and then it holds them.
fn assert_a_here_document_typed_ahead_does_not_run(shell: &str, command: &str) {
    let program = SHELL_AT_A_PROMPT.replace("sh -i", shell);
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    run.wait_for(READY);
    // The command shows its output, so it runs.
    run.press_and_wait(format!("{command}\n").as_bytes(), "GO-2");
    run.press_and_wait(b"cat <<X\nHALF-$((6*7))\n", "6*7))");
    assert_the_line_does_not_run(run);
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "macOS bash reads the Ctrl-D of beta as the end of the here-document, and runs it"
)]
fn a_bash_with_a_here_document_typed_ahead_does_not_run_it() {
    assert_a_here_document_typed_ahead_does_not_run(BASH, COMMAND_IN_ITS_GROUP);
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "macOS bash reads the Ctrl-D of beta as the end of the here-document, and runs it"
)]
fn a_bash_with_a_here_document_typed_ahead_of_a_substitution_does_not_run_it() {
    assert_a_here_document_typed_ahead_does_not_run(BASH, COMMAND_OF_THE_SHELL_GROUP);
}

/// `zsh` does not end at a Ctrl-D when it holds an unfinished command.
#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "macOS zsh does not end here, and the cause is not known"
)]
fn a_zsh_with_a_here_document_typed_ahead_ends_and_does_not_run_it() {
    assert_a_here_document_typed_ahead_does_not_run(ZSH, COMMAND_IN_ITS_GROUP);
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "macOS zsh does not end here, and the cause is not known"
)]
fn a_zsh_with_a_here_document_typed_ahead_of_a_substitution_ends_and_does_not_run_it() {
    assert_a_here_document_typed_ahead_does_not_run(ZSH, COMMAND_OF_THE_SHELL_GROUP);
}

/// Ctrl-A moves the cursor in the emacs mode of a line editor.
#[test]
fn a_bash_in_the_emacs_mode_with_the_cursor_in_the_line_does_not_run_it() {
    let mut run = start_with_a_half_typed_line("bash --norc --noprofile -o emacs -i");
    run.press_and_wait(b"\x01", CURSOR_RIGHT);
    assert_the_line_does_not_run(run);
}

/// A shell refuses the first end of its input when it has a suspended job.
#[test]
fn a_shell_with_a_suspended_job_ends_when_the_ignored_terminal_closes() {
    let program = SHELL_AT_A_PROMPT.replace("sh -i", BASH);
    let mut run = Run::start(&program, Parent::IgnoresHangup);
    run.wait_for(READY);
    // The echo of the command does not contain `JOB-2`.
    run.press(b"sh -c 'echo JOB-$((1+1)); exec sleep 5'\n");
    run.wait_for("JOB-2");
    run.press_and_wait(b"\x1a", "Stopped");
    run.close_terminal();
    run.assert_exit_code(0);
}

/// The end of the keys of a terminal is a hangup, also when no signal comes.
/// The program ignores the SIGHUP, so it has the time to run a half-typed line,
/// but no newline must come.
#[test]
fn a_terminal_that_closes_with_no_signal_stops_the_recording() {
    let mut run = Run::start(&ignoring_a_hangup(READING), Parent::KeepsHangup);
    run.wait_for(READY);
    run.press(b"half-typed");
    run.wait_for("half-typed");
    run.close_terminal();
    run.assert_exit_code(129);
    let output = run.recorded_output();
    assert!(!output.contains("RAN"), "{output:?}");
    run.assert_no_program_stays();
}

/// The number of bytes of a large paste. It is more than the two
/// pseudo-terminals hold.
const LARGE_PASTE: usize = 300 * 1024;

/// The write of a large paste to a program that does not read blocks. The end
/// of the terminal must still be a hangup.
#[test]
fn a_program_that_reads_no_input_does_not_hide_the_end_of_the_terminal() {
    let mut run = Run::start(
        "#!/bin/sh\necho \"$$\" > \"$0.pids\"\nstty raw -echo\necho READY\nexec sleep 300\n",
        Parent::KeepsHangup,
    );
    run.wait_for(READY);
    run.paste(vec![b'x'; LARGE_PASTE]);
    run.close_terminal();
    run.assert_exit_code(129);
    run.assert_no_program_stays();
}

/// The end of a pipe is not a hangup. The program gets the end of its input, and
/// the recording holds the output that comes after it.
#[test]
fn the_end_of_a_piped_input_does_not_stop_the_recording() {
    let mut run = Run::start(READING, Parent::PipesInput);
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.contains("RAN piped"), "{output:?}");
    assert!(output.contains("INPUT-ENDED"), "{output:?}");
    assert!(output.contains("LAST-LINE"), "{output:?}");
}

/// A pipe has no end that only a read finds, so a program that does not read
/// holds the pipe back. The recording then holds only a small part of the input.
#[test]
fn a_program_that_reads_no_input_holds_a_pipe_back() {
    let mut run = Run::start(
        "#!/bin/sh\nstty raw -echo\nexec sleep 2\n",
        Parent::PipesLargeInput,
    );
    run.assert_exit_code(0);
    let recorded = run.recorded_input().len();
    assert!(recorded < 1_000_000, "beta recorded {recorded} bytes");
}

/// Raw mode gives the Ctrl-C key as a byte, and the terminal of the recorded
/// program turns the byte into a SIGINT for that program. The start message must
/// not promise a different effect.
#[test]
fn the_ctrl_c_key_goes_to_the_recorded_program() {
    let mut run = Run::start(
        r#"#!/bin/sh
trap 'echo GOT-INT; got=1' INT
echo READY
until [ -n "$got" ]; do sleep 1; done
echo LAST-LINE
"#,
        Parent::Plain,
    );
    run.wait_for(READY);
    run.press(b"\x03");
    run.assert_exit_code(0);
    let output = run.recorded_output();
    assert!(output.contains("GOT-INT"), "{output:?}");
    assert!(output.contains("LAST-LINE"), "{output:?}");

    let shown = run.shown();
    assert!(!shown.contains("Press Ctrl-C to stop"), "{shown:?}");
    assert!(
        shown.contains("Ctrl-C goes to the recorded program"),
        "{shown:?}"
    );
}

/// The pause makes two reads, and each one holds a part of one character.
#[test]
fn a_character_that_two_reads_of_the_output_divide_stays_whole() {
    let mut run = Run::start(
        "#!/bin/sh\nprintf '\\346\\227'\nsleep 1\nprintf '\\245\\346'\n",
        Parent::Plain,
    );
    run.assert_exit_code(0);
    assert_eq!(run.recorded_output(), "日\u{FFFD}");
}

/// The echo of the first byte shows that `beta` read it by itself.
#[test]
fn a_character_that_two_reads_of_the_input_divide_stays_whole() {
    let mut run = Run::start("#!/bin/sh\necho READY\nread -r line\n", Parent::Plain);
    run.wait_for(READY);
    run.press(b"\xe6");
    run.wait_for("\u{FFFD}");
    run.press(b"\x97\xa5\n");
    run.assert_exit_code(0);
    assert_eq!(run.recorded_input(), "日\n");
}

#[test]
fn an_input_that_ends_in_a_character_keeps_a_mark_of_it() {
    let mut run = Run::start(&ignoring_a_hangup(READING), Parent::KeepsHangup);
    run.wait_for(READY);
    run.press(b"\xe6");
    run.wait_for("\u{FFFD}");
    run.close_terminal();
    run.assert_exit_code(129);
    assert_eq!(run.recorded_input(), "\u{FFFD}");
}
