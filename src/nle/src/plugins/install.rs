//! The install of a plugin from a URL.
//!
//! 1. [`Downloader::offer`] gets the manifest, and [`Offer::component`] gets the
//!    component. The two stay in memory.
//! 2. The window shows the facts of the [`Download`]. When the person refuses,
//!    the download goes away, and no file exists.

mod download;

pub use download::{Download, Downloader, Offer, MAX_COMPONENT_BYTES};

/// The reason why the editor does not install a plugin: the fact, and then the
/// next step.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The text is not a URL that the editor installs from.
    #[error("cannot install from {url:?}: {problem}")]
    Url {
        /// The text.
        url: String,
        /// The fact, and then the next step.
        problem: String,
    },
    /// The URL holds a user name or a password. The text does not show the URL.
    #[error(
        "the URL holds a user name or a password, and the editor writes the URL of a plugin to a \
         file that other programs can read. Remove that part of the URL."
    )]
    Credentials,
    /// The server sends the editor to an address that is not on `https`.
    #[error(
        "the server of {url} sends the editor to {target}, which is not on `https`. The editor \
         installs only from `https`. Tell the author of the plugin."
    )]
    Redirect {
        /// The URL of the request.
        url: String,
        /// The address in the answer of the server.
        target: String,
    },
    /// The request gave no complete answer.
    #[error(
        "cannot get {url}: {reason}. Make sure that the URL is correct and that this computer \
         has a connection to the server. Then try again."
    )]
    Request {
        /// The URL of the request.
        url: String,
        /// The error of the connection.
        reason: String,
    },
    /// The server answered with a status that is not a success.
    #[error(
        "the server answered {status} for {url}. Make sure that the URL is correct, or tell the \
         author of the plugin."
    )]
    Status {
        /// The URL of the request.
        url: String,
        /// The status of the answer.
        status: reqwest::StatusCode,
    },
    /// The file is larger than its limit.
    #[error(
        "{url} has more than {limit} bytes, the largest size that the editor takes for this file. \
         Tell the author of the plugin."
    )]
    Size {
        /// The URL of the request.
        url: String,
        /// The largest size in bytes.
        limit: usize,
    },
    /// The manifest breaks a rule.
    #[error("the editor refuses the manifest {url}: {reason} Tell the author of the plugin.")]
    Manifest {
        /// The URL of the manifest.
        url: String,
        /// One or more sentences.
        reason: String,
    },
}
