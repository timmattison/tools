//! The parser that turns the data of input events into keys. A `KeyReader`
//! reads the input events of one region in order. It keeps an open bracketed
//! paste and an unfinished escape sequence across the input events, because
//! beta records its input in reads of 4096 bytes, and one paste or one
//! sequence can span two reads.

/// One key in the data of an input event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Key {
    /// Printable text, as the user typed it.
    Text(String),
    /// A key that prints nothing, or a key with a modifier, by its label, for
    /// example `Enter`, `Ctrl+C`, `↑`, or `Alt+.`.
    Special(String),
}

/// The keys in the data of one input event, in order. Each run of printable
/// characters is one `Key::Text`. A byte sequence that is not a key (a mouse
/// report, an answer of the terminal) gives no key. The data is the whole
/// input: nothing follows it, so an unfinished sequence at its end is read as
/// it stands.
#[cfg(test)]
pub(crate) fn parse(data: &str) -> Vec<Key> {
    let mut reader = KeyReader::new();
    reader
        .feed(0.0, data)
        .into_iter()
        .chain(reader.finish())
        .map(|(_, key)| key)
        .collect()
}

/// The longest gap, in seconds, between the two input events that one escape
/// sequence spans. beta reads its input in reads of 4096 bytes and sleeps 10 ms
/// when a read finds nothing, so the rest of a split sequence comes well inside
/// this gap. A person who presses Esc and then another key takes longer. Vim
/// and Neovim use 50 to 100 ms for the same choice.
const SEQUENCE_TIMEOUT: f64 = 0.05;

/// The length of the tail of an open paste that the reader keeps: the end
/// marker without its last character, which is the longest part of the marker
/// that one event can hold.
const PASTE_TAIL_LENGTH: usize = PASTE_END.len() - 1;

/// The count of the characters that follow `ESC [ M` in an X10 mouse report:
/// the button and the two coordinates.
const X10_REPORT_LENGTH: usize = 3;

/// Reads the input events of one region, in order. It keeps two kinds of state
/// across the events: an open bracketed paste, and an escape sequence that the
/// data of an event leaves unfinished.
pub(crate) struct KeyReader {
    /// The last characters of the open paste, when a paste is open.
    paste_tail: Option<Vec<char>>,
    /// The time of the event that leaves a sequence unfinished, and the
    /// sequence.
    pending: Option<(f64, Unfinished)>,
    /// The sum of the `steps` of each parse that the reader ran.
    #[cfg(test)]
    steps: usize,
}

impl KeyReader {
    /// A reader with no open paste and no unfinished sequence.
    pub(crate) fn new() -> Self {
        Self {
            paste_tail: None,
            pending: None,
            #[cfg(test)]
            steps: 0,
        }
    }

    /// The keys that the input event at `time` with `data` completes, in
    /// order, each with its time. A sequence that the data leaves unfinished
    /// waits for the next event. It joins that event when the gap is at most
    /// `SEQUENCE_TIMEOUT`. An open paste has no time limit, because a
    /// terminal always sends the end marker.
    pub(crate) fn feed(&mut self, time: f64, data: &str) -> Vec<(f64, Key)> {
        let mut keys = Vec::new();
        let mut chars: Vec<char> = data.chars().collect();
        let mut scan_from = 0;
        if let Some(tail) = self.paste_tail.take() {
            let mut joined = tail;
            joined.extend(chars);
            match find_paste_end(&joined) {
                Some(end) => chars = joined.split_off(end),
                None => {
                    self.paste_tail = Some(last_chars(&joined, PASTE_TAIL_LENGTH));
                    return keys;
                }
            }
        } else if let Some((pending_time, mut pending)) = self.pending.take() {
            if time - pending_time <= SEQUENCE_TIMEOUT {
                pending.chars.extend(chars);
                chars = pending.chars;
                scan_from = pending.scan_from;
            } else {
                keys.extend(self.parse_final(pending_time, pending));
            }
        }
        let parser = self.parse(chars, scan_from, false);
        keys.extend(parser.keys.into_iter().map(|key| (time, key)));
        self.paste_tail = parser.paste_tail;
        self.pending = parser.unfinished.map(|unfinished| (time, unfinished));
        keys
    }

    /// The keys of a sequence that is still unfinished at the end of the input.
    pub(crate) fn finish(&mut self) -> Vec<(f64, Key)> {
        self.paste_tail = None;
        match self.pending.take() {
            Some((time, unfinished)) => self.parse_final(time, unfinished),
            None => Vec::new(),
        }
    }

    /// The keys of an unfinished sequence as the whole of the input, each
    /// with `time`.
    fn parse_final(&mut self, time: f64, unfinished: Unfinished) -> Vec<(f64, Key)> {
        self.parse(unfinished.chars, unfinished.scan_from, true)
            .keys
            .into_iter()
            .map(|key| (time, key))
            .collect()
    }

    /// Parse all of `chars`, and add the steps of the parse to `steps`. The
    /// scan for the terminator of a string at index 0 starts at `scan_from`.
    fn parse(&mut self, chars: Vec<char>, scan_from: usize, final_input: bool) -> Parser {
        let parser = Parser::run_on(chars, scan_from, final_input);
        #[cfg(test)]
        {
            self.steps += parser.steps;
        }
        parser
    }
}

/// A sequence that the data of an input event leaves unfinished.
struct Unfinished {
    /// The characters of the sequence, from its `ESC`.
    chars: Vec<char>,
    /// The index in `chars` where the next scan for the terminator of a
    /// string starts. The scans before it found no terminator before this
    /// index. It is 0 when the sequence is not a string.
    scan_from: usize,
}

/// The index after the first end marker of a paste in `chars`.
fn find_paste_end(chars: &[char]) -> Option<usize> {
    chars
        .windows(PASTE_END.len())
        .position(|window| window == PASTE_END)
        .map(|offset| offset + PASTE_END.len())
}

/// The last `count` characters of `chars`.
fn last_chars(chars: &[char], count: usize) -> Vec<char> {
    chars
        .get(chars.len().saturating_sub(count)..)
        .unwrap_or_default()
        .to_vec()
}

const ESC: char = '\x1b';
const BEL: char = '\x07';
const STRING_TERMINATOR: char = '\\';

const ENTER: &str = "Enter";
const TAB: &str = "Tab";
const BACKSPACE: &str = "Backspace";
const SPACE: &str = "Space";
const ESCAPE_LABEL: &str = "Esc";
const PASTE: &str = "Paste";

/// The end of a bracketed paste: `ESC [ 201 ~`.
const PASTE_END: [char; 6] = [ESC, '[', '2', '0', '1', '~'];
/// The code of the CSI key that starts a bracketed paste.
const PASTE_START_CODE: u32 = 200;
/// The code of the CSI key of the xterm modifyOtherKeys form,
/// `CSI 27 ; mod ; code ~`. Field 2 holds the code of the key.
const MODIFY_OTHER_KEYS_CODE: u32 = 27;
/// The event type of a key release in the kitty keyboard protocol.
const EVENT_RELEASE: u32 = 3;
/// The range of the private use code points. The kitty protocol puts lock
/// keys, modifier keys, and keypad keys there.
const PRIVATE_USE_CODES: std::ops::RangeInclusive<u32> = 57_344..=63_743;

/// The modifier keys of a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Mods {
    ctrl: bool,
    alt: bool,
    shift: bool,
    super_key: bool,
}

impl Mods {
    const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        super_key: false,
    };

    /// Read the modifier value of a CSI sequence. The bits are the value minus
    /// 1: Shift 1, Alt 2, Ctrl 4, Super 8. The other bits have no label.
    fn from_value(value: u32) -> Self {
        let bits = value.saturating_sub(1);
        Self {
            shift: bits & 1 != 0,
            alt: bits & 2 != 0,
            ctrl: bits & 4 != 0,
            super_key: bits & 8 != 0,
        }
    }

    /// The same modifiers with Alt added.
    fn with_alt(self) -> Self {
        Self { alt: true, ..self }
    }

    /// The same modifiers with Shift added.
    fn with_shift(self) -> Self {
        Self {
            shift: true,
            ..self
        }
    }

    /// True when no modifier is set.
    fn is_none(self) -> bool {
        self == Self::NONE
    }

    /// True when Shift is the only modifier.
    fn is_shift_alone(self) -> bool {
        self == Self::NONE.with_shift()
    }

    /// The label of a key with these modifiers. The order of the prefixes is
    /// Ctrl, Alt, Shift, Super.
    fn label(self, base: &str) -> String {
        let mut label = String::new();
        for (set, prefix) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
            (self.super_key, "Super+"),
        ] {
            if set {
                label.push_str(prefix);
            }
        }
        label.push_str(base);
        label
    }
}

/// The label of the character `c` with the modifiers `mods`, which hold Ctrl,
/// Alt, or Super, or Shift alone on a key whose typed character is not known
/// (`Parser::code_key`). The character shows in its upper case, as in
/// `Ctrl+C` (`upper_case`), and an upper-case character adds Shift. Thus each
/// encoding of a letter gives one label: `ESC F` and `CSI 102;4u` both give
/// `Alt+Shift+F`, and `ESC Ü` and `CSI 252;4u` both give `Alt+Shift+Ü`.
///
/// Shift alone gets a label only on a kitty key with no shifted key (flag 8
/// without flag 4), when Shift does not type a known upper case: a digit, a
/// punctuation mark, `ß`, or a character of a script with no case. Thus
/// `CSI 49;2u` gives `Shift+1`, and `CSI 223;2u` gives `Shift+ß`. The label
/// splits the text box, but the HUD never shows a false character, for
/// example the text `1` where the user typed `!`. Tim chose this label over
/// the text of `upper_case(c)`, which decision H-161-19 gave. The record is
/// `.review-decisions/R-20261128T220934Z-I1.md`.
fn modified_label(mods: Mods, c: char) -> String {
    let mods = if c.is_uppercase() {
        mods.with_shift()
    } else {
        mods
    };
    mods.label(upper_case(c).encode_utf8(&mut [0; 4]))
}

/// The upper case of `c` when it is one character, else `c`. The upper case
/// of `ß` is `SS`, thus `ß` stays `ß`.
fn upper_case(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

/// What the code of a CSI key holds, and thus what Shift alone types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeForm {
    /// The character that the key types: the xterm modifyOtherKeys form, and
    /// the shifted key of the kitty protocol.
    Typed,
    /// The key without Shift: the code of the kitty protocol. Shift types the
    /// upper case of a letter, but on a key that is not a letter, the
    /// character that Shift types depends on the keyboard layout.
    Unshifted,
}

impl CodeForm {
    /// True when the character that Shift alone types on the key `c` is
    /// `upper_case(c)`.
    fn shift_types_known_text(self, c: char) -> bool {
        self == Self::Typed || c == ' ' || c.is_uppercase() || upper_case(c) != c
    }
}

/// The key of a control character that is not part of an escape sequence, as
/// its modifiers and its base label. `None` when the character gives no key.
fn control_key(c: char) -> Option<(Mods, String)> {
    let ctrl = Mods {
        ctrl: true,
        ..Mods::NONE
    };
    let code = u32::from(c);
    let key = match c {
        '\r' | '\n' => (Mods::NONE, ENTER.to_string()),
        '\t' => (Mods::NONE, TAB.to_string()),
        '\x7f' | '\x08' => (Mods::NONE, BACKSPACE.to_string()),
        '\x00' => (ctrl, SPACE.to_string()),
        '\x01'..='\x1a' => {
            let letter = char::from_u32(u32::from('A') + code - 1)?;
            (ctrl, letter.to_string())
        }
        '\x1c' => (ctrl, "\\".to_string()),
        '\x1d' => (ctrl, "]".to_string()),
        '\x1e' => (ctrl, "^".to_string()),
        '\x1f' => (ctrl, "_".to_string()),
        _ => return None,
    };
    Some(key)
}

/// The label of a cursor key or a function key with a letter as final
/// character, in a CSI sequence.
fn csi_letter_label(final_char: char) -> Option<&'static str> {
    let label = match final_char {
        'A' => "↑",
        'B' => "↓",
        'C' => "→",
        'D' => "←",
        'H' => "Home",
        'F' => "End",
        'P' => "F1",
        'Q' => "F2",
        'S' => "F4",
        'Z' => TAB,
        _ => return None,
    };
    Some(label)
}

/// The label of a CSI key with `~` as final character, by its code.
fn csi_tilde_label(code: u32) -> Option<&'static str> {
    let label = match code {
        1 | 7 => "Home",
        2 => "Insert",
        3 => "Delete",
        4 | 8 => "End",
        5 => "PgUp",
        6 => "PgDn",
        11 => "F1",
        12 => "F2",
        13 => "F3",
        14 => "F4",
        15 => "F5",
        17 => "F6",
        18 => "F7",
        19 => "F8",
        20 => "F9",
        21 => "F10",
        23 => "F11",
        24 => "F12",
        _ => return None,
    };
    Some(label)
}

/// What an SS3 sequence gives.
enum Ss3Key {
    Special(&'static str),
    Text(char),
}

/// The key of the character after `ESC O`.
fn ss3_key(c: char) -> Option<Ss3Key> {
    let key = match c {
        'A' => Ss3Key::Special("↑"),
        'B' => Ss3Key::Special("↓"),
        'C' => Ss3Key::Special("→"),
        'D' => Ss3Key::Special("←"),
        'H' => Ss3Key::Special("Home"),
        'F' => Ss3Key::Special("End"),
        'P' => Ss3Key::Special("F1"),
        'Q' => Ss3Key::Special("F2"),
        'R' => Ss3Key::Special("F3"),
        'S' => Ss3Key::Special("F4"),
        'M' => Ss3Key::Special(ENTER),
        'j' => Ss3Key::Text('*'),
        'k' => Ss3Key::Text('+'),
        'l' => Ss3Key::Text(','),
        'm' => Ss3Key::Text('-'),
        'n' => Ss3Key::Text('.'),
        'o' => Ss3Key::Text('/'),
        'X' => Ss3Key::Text('='),
        'p'..='y' => Ss3Key::Text(char::from_u32(
            u32::from('0') + u32::from(c) - u32::from('p'),
        )?),
        _ => return None,
    };
    Some(key)
}

/// The numbers in the parameters of a CSI sequence. Field 0 is the code,
/// field 1 holds the modifier value and the event type.
struct CsiParams {
    fields: Vec<Vec<Option<u32>>>,
}

impl CsiParams {
    /// Split the parameters by `;` into fields and by `:` into parts. An empty
    /// part, and a number that does not fit in `u32`, is absent.
    fn new(params: &str) -> Self {
        let fields = params
            .split(';')
            .map(|field| field.split(':').map(|part| part.parse().ok()).collect())
            .collect();
        Self { fields }
    }

    /// Part `part` of field `field`, when it is present.
    fn get(&self, field: usize, part: usize) -> Option<u32> {
        self.fields.get(field)?.get(part).copied().flatten()
    }

    /// The code of the key. The default is 1.
    fn code(&self) -> u32 {
        self.get(0, 0).unwrap_or(1)
    }

    /// The shifted key of the kitty protocol, part 1 of field 0, when it is
    /// present. The terminal sends it with flag 4, the alternate keys.
    fn shifted_key(&self) -> Option<u32> {
        self.get(0, 1)
    }

    /// The modifiers of the key.
    fn mods(&self) -> Mods {
        Mods::from_value(self.get(1, 0).unwrap_or(1))
    }

    /// The code of the key in the xterm modifyOtherKeys form, when it is
    /// present.
    fn other_key_code(&self) -> Option<u32> {
        self.get(2, 0)
    }

    /// The event type. The default is 1, a key press.
    fn event_type(&self) -> u32 {
        self.get(1, 1).unwrap_or(1)
    }
}

/// The state of one parse.
struct Parser {
    chars: Vec<char>,
    pos: usize,
    keys: Vec<Key>,
    /// True when nothing follows the data. Then an unfinished sequence at its
    /// end is read as it stands.
    final_input: bool,
    /// The index where the scan for the terminator of a string that starts at
    /// index 0 starts. The scans of the events before found no terminator
    /// before this index.
    string_scan_from: usize,
    /// The sequence that the end of the data leaves unfinished. Only set when
    /// `final_input` is false.
    unfinished: Option<Unfinished>,
    /// The last characters of a paste that the data does not end.
    paste_tail: Option<Vec<char>>,
    /// The number of characters that the scans for the terminator of a string
    /// read, and that `defer` moved in memory.
    #[cfg(test)]
    steps: usize,
}

impl Parser {
    /// Parse all of `chars`. The scan for the terminator of a string at index
    /// 0 starts at `string_scan_from`.
    fn run_on(chars: Vec<char>, string_scan_from: usize, final_input: bool) -> Self {
        let mut parser = Self {
            chars,
            pos: 0,
            keys: Vec::new(),
            final_input,
            string_scan_from,
            unfinished: None,
            paste_tail: None,
            #[cfg(test)]
            steps: 0,
        };
        parser.run();
        parser
    }

    /// Stop at an unfinished sequence that starts at `start`, and keep its
    /// characters. The next scan for the terminator of a string at `start`
    /// starts `scan_from` characters after `start`. Answer false, and do
    /// nothing, when the end of the data is final.
    fn defer(&mut self, start: usize, scan_from: usize) -> bool {
        if self.final_input {
            return false;
        }
        // A move, not a copy: a string that spans many events stays at
        // index 0, and a copy for each event costs time in the square of its
        // length.
        let mut chars = std::mem::take(&mut self.chars);
        let start = start.min(chars.len());
        #[cfg(test)]
        if start > 0 {
            self.steps += chars.len() - start;
        }
        chars.drain(..start);
        self.unfinished = Some(Unfinished { chars, scan_from });
        self.pos = 0;
        true
    }

    /// Parse all of the data.
    fn run(&mut self) {
        while let Some(c) = self.next_char() {
            match c {
                ESC => self.escape(self.pos.saturating_sub(1)),
                '\r' => {
                    if self.peek() == Some('\n') {
                        self.pos += 1;
                    }
                    self.push_special(ENTER.to_string());
                }
                c if c.is_control() => self.push_control(c, Mods::NONE),
                c => self.push_text(c.encode_utf8(&mut [0; 4])),
            }
        }
    }

    /// The next character, without a move.
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    /// The next character, with a move.
    fn next_char(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    /// Add text. It joins the text before it, when that is also text.
    fn push_text(&mut self, text: &str) {
        if let Some(Key::Text(last)) = self.keys.last_mut() {
            last.push_str(text);
        } else {
            self.keys.push(Key::Text(text.to_string()));
        }
    }

    /// Add a key by its label.
    fn push_special(&mut self, label: String) {
        self.keys.push(Key::Special(label));
    }

    /// Add the key of a control character, with extra modifiers. Add nothing
    /// when the character gives no key.
    fn push_control(&mut self, c: char, extra: Mods) {
        if let Some((mods, base)) = control_key(c) {
            let mods = Mods {
                ctrl: mods.ctrl || extra.ctrl,
                alt: extra.alt,
                shift: extra.shift,
                super_key: extra.super_key,
            };
            self.push_special(mods.label(&base));
        }
    }

    /// Parse what follows an `ESC` that the parser has read. The `ESC` is at
    /// index `start`.
    fn escape(&mut self, start: usize) {
        let Some(next) = self.peek() else {
            if self.defer(start, 0) {
                return;
            }
            self.push_special(ESCAPE_LABEL.to_string());
            return;
        };
        if next == ESC {
            self.push_special(ESCAPE_LABEL.to_string());
            return;
        }
        self.pos += 1;
        let at_end = self.peek().is_none();
        if at_end && matches!(next, '[' | 'O') && self.defer(start, 0) {
            return;
        }
        match next {
            '[' if !at_end => self.csi(start),
            'O' if !at_end => self.ss3(),
            ']' if self.skip_string(start, true) => {}
            'P' | '_' if self.skip_string(start, false) => {}
            c if c.is_control() => self.push_control(c, Mods::NONE.with_alt()),
            ' ' => self.push_special(Mods::NONE.with_alt().label(SPACE)),
            c => self.push_special(modified_label(Mods::NONE.with_alt(), c)),
        }
    }

    /// Skip an OSC, DCS, or APC string up to its terminator, `ESC \`, or BEL
    /// when `bel_ends` is true. The `ESC` of the string is at index `start`.
    /// The scan of a string at index 0 starts at `string_scan_from`, so each
    /// event reads only its own characters. When the data holds no
    /// terminator and more data follows, the string waits for its rest. When
    /// the data is final and holds no terminator, answer false and move
    /// nothing: then the start of the string is an Alt key.
    fn skip_string(&mut self, start: usize, bel_ends: bool) -> bool {
        let from = if start == 0 {
            self.pos.max(self.string_scan_from)
        } else {
            self.pos
        };
        let rest = self.chars.get(from..).unwrap_or_default();
        let end = rest.iter().enumerate().find_map(|(index, &c)| {
            if bel_ends && c == BEL {
                Some(index + 1)
            } else if c == ESC && rest.get(index + 1) == Some(&STRING_TERMINATOR) {
                Some(index + 2)
            } else {
                None
            }
        });
        #[cfg(test)]
        {
            self.steps += end.unwrap_or(rest.len());
        }
        match end {
            Some(length) => {
                self.pos = from + length;
                true
            }
            None => {
                // The last character can be the `ESC` of a terminator whose
                // `\` comes in the next event, so the next scan reads it again.
                let scan_from = self.chars.len().saturating_sub(1).max(from);
                self.defer(start, scan_from.saturating_sub(start))
            }
        }
    }

    /// Parse an SS3 sequence. The parser has read `ESC O`.
    fn ss3(&mut self) {
        let Some(c) = self.next_char() else {
            return;
        };
        match ss3_key(c) {
            Some(Ss3Key::Special(label)) => self.push_special(label.to_string()),
            Some(Ss3Key::Text(text)) => self.push_text(text.encode_utf8(&mut [0; 4])),
            None => {}
        }
    }

    /// Read characters while `keep` holds, and give them as a string.
    fn take_while(&mut self, keep: impl Fn(char) -> bool) -> String {
        let mut taken = String::new();
        while let Some(c) = self.peek().filter(|c| keep(*c)) {
            taken.push(c);
            self.pos += 1;
        }
        taken
    }

    /// Parse a CSI sequence. The parser has read `ESC [`, and the `ESC` is at
    /// index `start`.
    fn csi(&mut self, start: usize) {
        let params = self.take_while(|c| ('\u{30}'..='\u{3f}').contains(&c));
        let intermediates = self.take_while(|c| ('\u{20}'..='\u{2f}').contains(&c));
        let Some(final_char) = self.peek().filter(|c| ('\u{40}'..='\u{7e}').contains(c)) else {
            // The data ends, or the next character is not part of a sequence.
            // The characters read so far give no key. At the end of data that
            // more data follows, the sequence waits for its rest.
            if self.peek().is_none() {
                self.defer(start, 0);
            }
            return;
        };
        self.pos += 1;
        if final_char == 'M' && params.is_empty() && intermediates.is_empty() {
            // An X10 mouse report: three more characters. When the data ends
            // before them and more data follows, the report waits for its rest.
            if self.chars.len().saturating_sub(self.pos) < X10_REPORT_LENGTH && self.defer(start, 0)
            {
                return;
            }
            self.pos = self.chars.len().min(self.pos + X10_REPORT_LENGTH);
            return;
        }
        if params.starts_with(['<', '=', '>', '?']) {
            return;
        }
        let params = CsiParams::new(&params);
        if params.event_type() == EVENT_RELEASE {
            return;
        }
        match final_char {
            '~' => self.csi_tilde(&params),
            'u' => self.csi_u(&params),
            c => {
                if let Some(base) = csi_letter_label(c) {
                    let mods = if c == 'Z' {
                        params.mods().with_shift()
                    } else {
                        params.mods()
                    };
                    self.push_special(mods.label(base));
                }
            }
        }
    }

    /// Parse a CSI key with `~` as final character.
    fn csi_tilde(&mut self, params: &CsiParams) {
        if params.code() == PASTE_START_CODE {
            self.skip_paste();
            self.push_special(PASTE.to_string());
        } else if let Some(code) = params
            .other_key_code()
            .filter(|_| params.code() == MODIFY_OTHER_KEYS_CODE)
        {
            self.code_key(code, params.mods(), CodeForm::Typed);
        } else if let Some(base) = csi_tilde_label(params.code()) {
            self.push_special(params.mods().label(base));
        }
    }

    /// Skip the text of a bracketed paste, and its end marker when it is there.
    fn skip_paste(&mut self) {
        let rest = self.chars.get(self.pos..).unwrap_or_default();
        let end = rest
            .windows(PASTE_END.len())
            .position(|window| window == PASTE_END);
        self.pos = match end {
            Some(offset) => self.pos + offset + PASTE_END.len(),
            None => {
                self.paste_tail = Some(last_chars(rest, PASTE_TAIL_LENGTH));
                self.chars.len()
            }
        };
    }

    /// Parse a key of the kitty keyboard protocol, with `u` as final character.
    /// The code is the key without Shift. With Shift alone, the shifted key
    /// is the character that the user typed, when the terminal sends it.
    fn csi_u(&mut self, params: &CsiParams) {
        let mods = params.mods();
        match params.shifted_key().filter(|_| mods.is_shift_alone()) {
            Some(shifted) => self.code_key(shifted, mods, CodeForm::Typed),
            None => self.code_key(params.code(), mods, CodeForm::Unshifted),
        }
    }

    /// Add the key with the Unicode code `code` and the modifiers `mods`, as
    /// the kitty protocol and the xterm modifyOtherKeys form give it. A
    /// printable character with no modifier is text. With Shift alone, the
    /// character that the key types is text, as the byte that a terminal
    /// sends. Thus `A`, `CSI 97;2u` and `CSI 27;2;65~` all give the text `A`,
    /// and `!`, `CSI 49:33;2u` and `CSI 27;2;33~` all give the text `!`. When
    /// that character is not known, the key has the label `Shift+<c>`
    /// (`CodeForm::Unshifted`), thus `CSI 49;2u` gives `Shift+1`.
    fn code_key(&mut self, code: u32, mods: Mods, form: CodeForm) {
        let named = match code {
            13 => Some(ENTER),
            9 => Some(TAB),
            27 => Some(ESCAPE_LABEL),
            127 | 8 => Some(BACKSPACE),
            32 if !mods.is_none() && !mods.is_shift_alone() => Some(SPACE),
            _ => None,
        };
        if let Some(base) = named {
            self.push_special(mods.label(base));
            return;
        }
        if PRIVATE_USE_CODES.contains(&code) {
            return;
        }
        let Some(c) = char::from_u32(code).filter(|c| !c.is_control()) else {
            return;
        };
        if mods.is_none() {
            self.push_text(c.encode_utf8(&mut [0; 4]));
        } else if mods.is_shift_alone() && form.shift_types_known_text(c) {
            self.push_text(upper_case(c).encode_utf8(&mut [0; 4]));
        } else {
            self.push_special(modified_label(mods, c));
        }
    }
}

#[cfg(test)]
mod tests;
