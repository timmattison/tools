//! The run of `glance --matrix`: where the frames go, when they go, and what the
//! run says when a read or a send fails.
//!
//! The run reads the kernel, draws a [`Frame`](crate::matrix::Frame), and sends
//! its [packets](crate::ddp::packets), one time for each interval. The kernel,
//! the socket, the clock, and the standard error are behind the trait
//! [`Outside`]. So a test drives the run with no host, no network, and no wait.

use std::fmt;
use std::io;
use std::net::{Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::num::NonZeroU16;
use std::str::FromStr;

use crate::ddp;

/// The last sentence of each refusal of an address: what a person can give.
const ADDRESS_FORM: &str = "Give a host or host:port, for example 192.0.2.10 or wled.local:4048";

/// The place of the matrix: a host and a UDP port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// A host name or an IP address. An IPv6 address has no brackets here.
    host: String,
    port: u16,
}

impl Address {
    /// The host name or the IP address.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The UDP port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Finds the socket address of the host. It is the first one that the
    /// resolver of this host gives.
    ///
    /// # Errors
    ///
    /// Returns the error of the resolver, also when the host has no address.
    pub fn resolve(&self) -> io::Result<SocketAddr> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the host has no address"))
    }
}

impl fmt::Display for Address {
    /// Writes `host:port`, with brackets around an IPv6 address.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// The reason that a text is not the address of a matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    /// The text is empty.
    Empty,
    /// The text starts with a dash, so it is a flag with a typo and not a host.
    LeadingDash {
        /// The text that the person gave.
        text: String,
    },
    /// The text has a port and no host.
    NoHost {
        /// The text that the person gave.
        text: String,
    },
    /// The text after the last colon is not a port.
    BadPort {
        /// The text after the last colon.
        port: String,
    },
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AddressError::Empty => write!(f, "the address of the matrix must not be empty")?,
            AddressError::LeadingDash { text } => write!(
                f,
                "the address of the matrix must not start with \"-\", and \"{text}\" does"
            )?,
            AddressError::NoHost { text } => write!(
                f,
                "the address of the matrix must name a host, and \"{text}\" names none"
            )?,
            AddressError::BadPort { port } => write!(
                f,
                "the port of the matrix must be a number from 1 to 65535, and \"{port}\" is not"
            )?,
        }
        write!(f, ". {ADDRESS_FORM}")
    }
}

impl std::error::Error for AddressError {}

impl FromStr for Address {
    type Err = AddressError;

    /// Reads an address from `host` or `host:port`. With no port, the port is
    /// [`ddp::PORT`].
    ///
    /// An IPv6 address with a port needs brackets, for example `[::1]:4048`.
    ///
    /// # Errors
    ///
    /// Returns an error if the text is empty, starts with `-`, has no host, or
    /// has a port that is not a number from 1 to 65535.
    fn from_str(text: &str) -> Result<Address, AddressError> {
        let owned = || text.to_owned();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if text.starts_with('-') {
            return Err(AddressError::LeadingDash { text: owned() });
        }
        // An IPv6 address holds colons, so the last colon divides a host from a
        // port only when the text is not such an address.
        let (host, port) = match text.rsplit_once(':') {
            Some((host, port)) if text.parse::<Ipv6Addr>().is_err() && !port.ends_with(']') => {
                let port = port
                    .parse::<NonZeroU16>()
                    .map_err(|_| AddressError::BadPort {
                        port: port.to_owned(),
                    })?;
                (host, port.get())
            }
            _ => (text, ddp::PORT),
        };
        let host = host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_empty() {
            return Err(AddressError::NoHost { text: owned() });
        }
        Ok(Address {
            host: host.to_owned(),
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> Result<Address, AddressError> {
        text.parse()
    }

    #[test]
    fn an_address_is_a_host_with_or_without_a_port() {
        let cases = [
            ("192.0.2.10", "192.0.2.10", 4048, "192.0.2.10:4048"),
            ("192.0.2.10:5000", "192.0.2.10", 5000, "192.0.2.10:5000"),
            ("wled.local", "wled.local", 4048, "wled.local:4048"),
            ("wled.local:1", "wled.local", 1, "wled.local:1"),
            ("wled:65535", "wled", 65535, "wled:65535"),
            ("::1", "::1", 4048, "[::1]:4048"),
            ("[::1]", "::1", 4048, "[::1]:4048"),
            ("[::1]:5000", "::1", 5000, "[::1]:5000"),
        ];
        for (text, host, port, shown) in cases {
            let address = address(text).unwrap();
            assert_eq!((address.host(), address.port()), (host, port), "{text}");
            assert_eq!(address.to_string(), shown);
            assert_eq!(shown.parse(), Ok(address), "{shown} parses back");
        }
    }

    #[test]
    fn an_empty_address_and_an_address_that_starts_with_a_dash_are_refused() {
        assert_eq!(address(""), Err(AddressError::Empty));
        let text = "-oops".to_owned();
        assert_eq!(address(&text), Err(AddressError::LeadingDash { text }));
    }

    #[test]
    fn an_address_with_no_host_or_with_a_bad_port_is_refused() {
        for text in [":4048", "[]:4048", "[]"] {
            let refused = AddressError::NoHost {
                text: text.to_owned(),
            };
            assert_eq!(address(text), Err(refused));
        }
        for port in ["", "0", "65536", "-1", "http", "４０"] {
            let refused = AddressError::BadPort {
                port: port.to_owned(),
            };
            assert_eq!(address(&format!("wled:{port}")), Err(refused));
        }
    }

    /// Each refusal says what is wrong and what a person can give.
    #[test]
    fn each_refusal_of_an_address_names_the_problem_and_the_correct_form() {
        let cases = [
            ("", "must not be empty"),
            ("-oops", "must not start with \"-\", and \"-oops\" does"),
            (":4048", "must name a host, and \":4048\" names none"),
            (
                "wled:x",
                "must be a number from 1 to 65535, and \"x\" is not",
            ),
        ];
        for (text, problem) in cases {
            let message = address(text).map_or_else(|error| error.to_string(), |a| a.to_string());
            assert!(message.contains(problem), "{text:?}: {message}");
            let form = "Give a host or host:port, for example 192.0.2.10";
            assert!(message.contains(form), "{text:?}: {message}");
        }
    }

    #[test]
    fn an_ip_address_resolves_to_itself() {
        for text in ["127.0.0.1:5000", "[::1]:5000"] {
            let resolved = address(text).unwrap().resolve().unwrap();
            assert_eq!(resolved, text.parse().unwrap());
        }
    }
}
