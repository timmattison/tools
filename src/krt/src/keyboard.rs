//! The keys of the terminal that a live run holds.
//!
//! `crossterm` reads those keys, and a read of `crossterm` can hold its caller
//! for ever. A terminal that is gone answers each read with no bytes or with a
//! fault, and `crossterm` 0.29 takes both of them as a reason to read again. A
//! run loop that waits there never sees the hangup that the same closed
//! terminal sent, so it never writes the record that closes the run.
//!
//! Two things keep the run loop out of that read. The keys arrive on a thread of
//! their own, so the loop takes what already arrived and waits for nothing. And
//! the thread asks the system about the terminal before each read, so it ends
//! when the terminal is gone and does not use a core for the rest of a run that
//! ignores the hangup. A terminal that closes between that ask and the read
//! still holds the thread, and it holds nothing but the thread.
//!
//! The thread also ends after the key that stops the run, and at the first key
//! after the run released it. What the user types after the run stopped thus
//! stays in the terminal, for the program that follows `krt`.

use crate::live::{classify, Command, Keys};
use crossterm::event::{self, Event};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// The longest wait for a key before the thread looks at the terminal again.
///
/// A key ends the wait at once, and a hangup must end it too. The bound is for a
/// platform that does not wake a wait at a hangup.
const LOOK: Duration = Duration::from_secs(1);

/// The pause after a read that failed, so that a terminal which fails each read
/// does not make the thread use a core.
const PAUSE: Duration = Duration::from_millis(100);

/// The key source of a run that holds a terminal.
///
/// The source hands over the keys that already arrived, and it waits for none.
/// The run loop asks ten times each second, and an ask that waited for a key
/// holds the recording where it stands until the user presses one.
///
/// A terminal that will not answer is no reason to stop the recording, which is
/// the purpose of the tool. Such a terminal gives no key, and the run goes on.
pub(crate) struct Keyboard {
    /// The commands of the keys that the thread read.
    arrived: Receiver<Command>,
    /// Tells the thread that the run takes no more keys.
    released: Arc<AtomicBool>,
}

impl Keyboard {
    /// Starts the thread that reads the keys.
    ///
    /// The caller holds the terminal in raw mode first. The thread stands until
    /// it reads the key that stops the run, a key arrives after
    /// [`Keys::release`], the terminal is gone, or the process ends. A run
    /// starts one of them.
    ///
    /// # Errors
    ///
    /// Returns the reason when the thread does not start.
    pub(crate) fn watch() -> std::io::Result<Self> {
        let (sender, arrived) = mpsc::channel();
        let released = Arc::new(AtomicBool::new(false));
        let release = Arc::clone(&released);
        thread::Builder::new()
            .name("krt-keys".to_owned())
            .spawn(move || read_keys(&sender, &release))?;
        Ok(Self { arrived, released })
    }
}

impl Keys for Keyboard {
    fn presses(&mut self) -> Vec<Command> {
        self.arrived.try_iter().collect()
    }

    fn release(&mut self) {
        self.released.store(true, Ordering::SeqCst);
    }
}

/// Reads the keys of the terminal until a key stops the run, until the terminal
/// is gone, or until the run takes no more of them.
///
/// The thread looks at `released` after a key arrived and before it reads the
/// key, so that key stays in the queue of the terminal.
fn read_keys(sender: &Sender<Command>, released: &AtomicBool) {
    let Ok(terminal) = Terminal::open() else {
        return;
    };
    loop {
        match terminal.wait(LOOK) {
            Input::Gone => return,
            Input::Quiet => {}
            Input::Ready => {
                if released.load(Ordering::SeqCst) || !pass_on(sender) {
                    return;
                }
            }
        }
    }
}

/// Reads each event that stands ready, and passes on the command of each key.
/// Answers whether the thread reads the terminal again. It does not after the
/// command [`Command::Quit`], or when the run takes no more commands.
fn pass_on(sender: &Sender<Command>) -> bool {
    loop {
        let Ok(arrived) = event::read() else {
            thread::sleep(PAUSE);
            return true;
        };
        // A resize of the window and a paste of text arrive at this same reader,
        // and neither of them is a key.
        if let Event::Key(key) = arrived {
            if let Some(command) = classify(key) {
                if sender.send(command).is_err() || command == Command::Quit {
                    return false;
                }
            }
        }
        // `crossterm` takes many keys in one read of the terminal, so the keys
        // behind the first one can stand in its buffer and not in the terminal.
        if !event::poll(Duration::ZERO).unwrap_or(false) {
            return true;
        }
    }
}

/// What a look at the terminal found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Input {
    /// A read gets bytes now.
    Ready,
    /// Nothing arrived.
    Quiet,
    /// The other end of the terminal closed, or the system cannot say.
    Gone,
}

/// The terminal that `crossterm` reads the keys of.
#[cfg(unix)]
struct Terminal(std::os::fd::OwnedFd);

#[cfg(unix)]
impl Terminal {
    /// Opens the terminal by the rule of `crossterm`: standard input when it is
    /// a terminal, and the controlling terminal when it is not.
    ///
    /// # Errors
    ///
    /// Returns the reason when the process has no such terminal.
    fn open() -> std::io::Result<Self> {
        use std::io::IsTerminal;
        use std::os::fd::AsFd;

        let input = std::io::stdin();
        if input.is_terminal() {
            return input.as_fd().try_clone_to_owned().map(Self);
        }
        std::fs::File::open("/dev/tty").map(|file| Self(file.into()))
    }

    /// Waits for a key for `longest` at the most.
    ///
    /// A terminal that is gone answers [`Input::Gone`], also when it still holds
    /// a key that nobody read, because the read behind that key never returns.
    fn wait(&self, longest: Duration) -> Input {
        use rustix::event::{poll, PollFd, PollFlags};

        let mut terminal = [PollFd::new(&self.0, PollFlags::IN)];
        // A time too long for the system waits with no bound, and no caller
        // names one.
        let bound = longest.try_into().ok();
        match poll(&mut terminal, bound.as_ref()) {
            // A signal ended the wait early, so nothing is known yet.
            Err(rustix::io::Errno::INTR) => return Input::Quiet,
            Err(_) => return Input::Gone,
            Ok(_) => {}
        }
        let [found] = terminal.map(|terminal| terminal.revents());
        if found.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL) {
            Input::Gone
        } else if found.contains(PollFlags::IN) {
            Input::Ready
        } else {
            Input::Quiet
        }
    }
}

/// The terminal that `crossterm` reads the keys of.
#[cfg(not(unix))]
struct Terminal;

#[cfg(not(unix))]
impl Terminal {
    /// Opens nothing, because `crossterm` finds the console by itself.
    ///
    /// # Errors
    ///
    /// Returns no reason. The result holds the shape of the unix build.
    fn open() -> std::io::Result<Self> {
        Ok(Self)
    }

    /// Waits for a key for `longest` at the most, and asks `crossterm` for it.
    fn wait(&self, longest: Duration) -> Input {
        match event::poll(longest) {
            Ok(true) => Input::Ready,
            Ok(false) => Input::Quiet,
            Err(_) => Input::Gone,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Input, Terminal};
    use crate::testing::hold_the_forks;
    use portable_pty::{native_pty_system, PtyPair, PtySize};
    use rustix::fs::{open, Mode, OFlags};
    use std::io::Write;
    use std::time::Duration;

    /// The longest wait for a state that must arrive. No test asserts a time.
    const PATIENCE: Duration = Duration::from_secs(30);

    /// A line, because a terminal that is not in raw mode hands over whole lines.
    const A_LINE: &[u8] = b"q\n";

    /// A pseudo-terminal, and the side of it that a run reads.
    fn a_terminal() -> (PtyPair, Terminal) {
        let pair = native_pty_system()
            .openpty(PtySize::default())
            .expect("the pseudo-terminal must open");
        let name = pair.master.tty_name().expect("the terminal has a name");
        // `NOCTTY` keeps this terminal from becoming the terminal of the test
        // run.
        let side = open(name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty())
            .expect("the terminal must open");
        (pair, Terminal(side))
    }

    #[test]
    fn a_terminal_that_nobody_types_on_is_quiet() {
        let _forks = hold_the_forks();
        let (_pair, terminal) = a_terminal();
        assert_eq!(terminal.wait(Duration::ZERO), Input::Quiet);
    }

    #[test]
    fn a_key_makes_the_terminal_ready() {
        let _forks = hold_the_forks();
        let (pair, terminal) = a_terminal();
        let mut keys = pair.master.take_writer().expect("the terminal is open");
        keys.write_all(A_LINE).expect("the terminal takes the key");
        assert_eq!(terminal.wait(PATIENCE), Input::Ready);
    }

    #[test]
    fn a_closed_terminal_is_gone() {
        let _forks = hold_the_forks();
        let (pair, terminal) = a_terminal();
        drop(pair);
        assert_eq!(terminal.wait(PATIENCE), Input::Gone);
    }

    /// A key that nobody read must not send the thread into a read that never
    /// returns.
    #[test]
    fn a_closed_terminal_is_gone_also_when_it_holds_a_key() {
        let _forks = hold_the_forks();
        let (pair, terminal) = a_terminal();
        let mut keys = pair.master.take_writer().expect("the terminal is open");
        keys.write_all(A_LINE).expect("the terminal takes the key");
        assert_eq!(terminal.wait(PATIENCE), Input::Ready);
        drop(keys);
        drop(pair);
        assert_eq!(terminal.wait(PATIENCE), Input::Gone);
    }
}
