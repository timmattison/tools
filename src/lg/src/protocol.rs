//! The wire protocol between the client and the daemon.
//!
//! Each side sends one line of JSON. The line ends with a newline. The
//! client sends a [`Message`], and the daemon answers with a [`Reply`]. The
//! wire carries plain numbers and strings. The daemon checks them and turns
//! them into the types of `ids`.

use std::io::{self, BufRead, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The most bytes that one line can hold, newline included.
pub const MAX_LINE_BYTES: u64 = 64 * 1024;

/// A message from the client to the daemon.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    /// Makes a request, or updates one.
    Set {
        /// The name of the request.
        name: String,
        /// The count of busy threads. A new request must give it.
        cores: Option<u32>,
        /// The process to watch.
        pid: Option<i32>,
        /// The timeout in seconds.
        timeout_secs: Option<u64>,
    },
    /// Removes the request of the caller with this name.
    Stop {
        /// The name of the request.
        name: String,
    },
    /// Removes the requests of all users.
    StopAll,
    /// Asks for the list of all requests.
    List,
}

/// One request in a [`ListReply`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ListedRequest {
    /// The user id of the owner.
    pub uid: u32,
    /// The name of the request.
    pub name: String,
    /// The count of busy threads.
    pub cores: u32,
    /// The watched process, if any.
    pub pid: Option<i32>,
    /// The start of the request, in Unix milliseconds.
    pub started_at_unix_ms: i64,
    /// The end of the request, in Unix milliseconds.
    pub expires_at_unix_ms: i64,
    /// The seconds until the end of the request.
    pub seconds_left: u64,
}

/// The answer to [`Message::List`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ListReply {
    /// The count of busy threads that run now.
    pub load: u32,
    /// The PID of the daemon.
    pub daemon_pid: i32,
    /// Each request of each user, in the order of their first call.
    pub requests: Vec<ListedRequest>,
}

/// A reply from the daemon to the client.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    /// The answer to [`Message::Set`].
    Set {
        /// The name of the request.
        name: String,
        /// The count of busy threads of the request.
        cores: u32,
        /// The count of busy threads that run now.
        load: u32,
    },
    /// The answer to [`Message::Stop`].
    Stop {
        /// The name of the request.
        name: String,
        /// True when the request existed.
        removed: bool,
        /// The count of busy threads that run now.
        load: u32,
    },
    /// The answer to [`Message::StopAll`].
    StopAll {
        /// The count of requests removed.
        removed: usize,
    },
    /// The answer to [`Message::List`].
    List(ListReply),
    /// The call did not work.
    Error {
        /// The reason, in a sentence.
        message: String,
    },
}

/// Writes `value` as one line of JSON, and flushes the writer.
///
/// # Errors
///
/// Gives the error of the writer, or of the JSON encoder.
pub fn write_line<T: Serialize>(writer: &mut impl Write, value: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(value).map_err(io::Error::from)?;
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()
}

/// Reads one line of JSON and decodes it. It gives `Ok(None)` when the
/// reader ends before the first byte.
///
/// # Errors
///
/// Gives an [`io::ErrorKind::InvalidData`] error when the line is longer
/// than [`MAX_LINE_BYTES`], has no newline, or is not valid JSON for `T`.
/// Gives the error of the reader otherwise.
pub fn read_line<T: DeserializeOwned>(reader: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    reader.take(MAX_LINE_BYTES).read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.pop() != Some(b'\n') {
        return Err(invalid("the line is too long or has no newline"));
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(|error| invalid(&error.to_string()))
}

/// Makes an [`io::ErrorKind::InvalidData`] error with this text.
fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_owned())
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor};

    use super::{read_line, write_line, ListReply, ListedRequest, Message, Reply, MAX_LINE_BYTES};

    fn listed() -> ListedRequest {
        ListedRequest {
            uid: 501,
            name: "bench".to_owned(),
            cores: 2,
            pid: Some(4321),
            started_at_unix_ms: 1_000,
            expires_at_unix_ms: 301_000,
            seconds_left: 300,
        }
    }

    fn list_reply() -> Reply {
        Reply::List(ListReply {
            load: 2,
            daemon_pid: 99,
            requests: vec![listed()],
        })
    }

    fn round_trip<T>(value: &T) -> Option<T>
    where
        T: serde::Serialize + serde::de::DeserializeOwned,
    {
        let mut wire = Vec::new();
        write_line(&mut wire, value).unwrap();
        read_line(&mut Cursor::new(wire)).unwrap()
    }

    #[test]
    fn each_message_survives_a_round_trip() {
        let messages = [
            Message::Set {
                name: "bench".to_owned(),
                cores: Some(2),
                pid: None,
                timeout_secs: Some(30),
            },
            Message::Set {
                name: "x".to_owned(),
                cores: None,
                pid: Some(7),
                timeout_secs: None,
            },
            Message::Stop {
                name: "bench".to_owned(),
            },
            Message::StopAll,
            Message::List,
        ];
        for message in messages {
            assert_eq!(round_trip(&message), Some(message));
        }
    }

    #[test]
    fn each_reply_survives_a_round_trip() {
        let replies = [
            Reply::Set {
                name: "bench".to_owned(),
                cores: 2,
                load: 3,
            },
            Reply::Stop {
                name: "bench".to_owned(),
                removed: true,
                load: 0,
            },
            Reply::StopAll { removed: 3 },
            list_reply(),
            Reply::Error {
                message: "no".to_owned(),
            },
        ];
        for reply in replies {
            assert_eq!(round_trip(&reply), Some(reply));
        }
    }

    #[test]
    fn a_line_has_one_json_object_and_a_newline() {
        let mut wire = Vec::new();
        let message = Message::Set {
            name: "bench".to_owned(),
            cores: Some(2),
            pid: None,
            timeout_secs: None,
        };
        write_line(&mut wire, &message).unwrap();
        assert_eq!(
            String::from_utf8(wire).unwrap(),
            "{\"kind\":\"set\",\"name\":\"bench\",\"cores\":2,\"pid\":null,\"timeout_secs\":null}\n"
        );

        let mut wire = Vec::new();
        write_line(&mut wire, &list_reply()).unwrap();
        assert_eq!(
            String::from_utf8(wire).unwrap(),
            concat!(
                "{\"kind\":\"list\",\"load\":2,\"daemon_pid\":99,\"requests\":[",
                "{\"uid\":501,\"name\":\"bench\",\"cores\":2,\"pid\":4321,",
                "\"started_at_unix_ms\":1000,\"expires_at_unix_ms\":301000,",
                "\"seconds_left\":300}]}\n"
            )
        );
    }

    #[test]
    fn a_reader_with_no_byte_gives_none() {
        let got: Option<Message> = read_line(&mut Cursor::new(Vec::new())).unwrap();
        assert_eq!(got, None);
    }

    #[test]
    fn a_line_that_is_too_long_is_invalid_data() {
        let mut wire = vec![b'a'; usize::try_from(MAX_LINE_BYTES).unwrap() + 10];
        wire.push(b'\n');
        let error = read_line::<Message>(&mut Cursor::new(wire)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_line_with_no_newline_is_invalid_data() {
        let wire = b"{\"kind\":\"list\"}".to_vec();
        let error = read_line::<Message>(&mut Cursor::new(wire)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_line_that_is_not_json_for_the_type_is_invalid_data() {
        for text in ["not json\n", "{\"kind\":\"nope\"}\n", "\n"] {
            let error =
                read_line::<Message>(&mut Cursor::new(text.as_bytes().to_vec())).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{text:?}");
        }
    }
}
