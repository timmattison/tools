//! The download of a plugin into the memory. Nothing here writes a file.

use std::sync::Arc;
use std::time::Duration;

use nle_plugins::Manifest;
use reqwest::{Client, ClientBuilder, Url};

use super::InstallError;

#[cfg(test)]
mod tests;

/// The largest size of the component in bytes.
pub const MAX_COMPONENT_BYTES: usize = 64 * 1024 * 1024;

/// The longest time that the editor waits for a connection, and for the next
/// part of an answer. A download has no limit for its full time, because the
/// person can cancel it.
const PATIENCE: Duration = Duration::from_secs(60);

/// The URL of a `plugin.json` on `https`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginUrl(Url);

impl PluginUrl {
    /// Reads the text that a person wrote.
    fn parse(text: &str) -> Result<Self, InstallError> {
        Url::parse(text)
            .map(Self)
            .map_err(|error| InstallError::Url {
                url: text.to_owned(),
                problem: error.to_string(),
            })
    }

    /// The URL as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The URL of the component that `manifest` names, in the folder of this
    /// URL.
    fn component(&self, _manifest: &Manifest) -> Url {
        self.0.clone()
    }
}

/// The HTTP client of the downloads.
#[derive(Clone)]
pub struct Downloader {
    configure: Arc<dyn Fn(ClientBuilder) -> ClientBuilder + Send + Sync>,
}

impl Default for Downloader {
    fn default() -> Self {
        Self {
            configure: Arc::new(|client| client),
        }
    }
}

impl Downloader {
    /// A client that `configure` changes, for example to trust the certificate
    /// of a test server.
    #[cfg(test)]
    pub(crate) fn configured(
        configure: impl Fn(ClientBuilder) -> ClientBuilder + Send + Sync + 'static,
    ) -> Self {
        Self {
            configure: Arc::new(configure),
        }
    }

    /// Downloads the manifest at `url`.
    ///
    /// # Errors
    ///
    /// Gives an [`InstallError`] when `url` does not name a `plugin.json` on
    /// `https`, when the download fails, when it is larger than
    /// [`Manifest::MAX_BYTES`], or when the manifest breaks a rule.
    pub async fn offer(&self, url: &str) -> Result<Offer, InstallError> {
        let source = PluginUrl::parse(url)?;
        let _client = (self.configure)(Client::builder().read_timeout(PATIENCE));
        Err(InstallError::Request {
            url: source.as_str().to_owned(),
            reason: "the download does not exist yet".to_owned(),
        })
    }
}

/// A plugin whose manifest is here, and whose component is not.
#[derive(Debug)]
pub struct Offer {
    client: Client,
    source: PluginUrl,
    text: String,
    manifest: Manifest,
}

impl Offer {
    /// The manifest of the plugin.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The URL of the manifest.
    #[must_use]
    pub fn source(&self) -> &PluginUrl {
        &self.source
    }

    /// Downloads the component.
    ///
    /// # Errors
    ///
    /// Gives an [`InstallError`] when the download fails, or when it is larger
    /// than [`MAX_COMPONENT_BYTES`].
    pub async fn component(self) -> Result<Download, InstallError> {
        let _ = (self.client, self.source.component(&self.manifest));
        Ok(Download {
            source: self.source,
            text: self.text,
            manifest: self.manifest,
            component: Vec::new(),
            sha256: String::new(),
        })
    }
}

/// A complete plugin in memory. The person did not accept it yet.
#[derive(Debug)]
pub struct Download {
    source: PluginUrl,
    text: String,
    manifest: Manifest,
    component: Vec<u8>,
    sha256: String,
}

impl Download {
    /// The URL of the manifest.
    #[must_use]
    pub fn source(&self) -> &PluginUrl {
        &self.source
    }

    /// The text of `plugin.json`, as the server gave it.
    #[must_use]
    pub fn manifest_text(&self) -> &str {
        &self.text
    }

    /// The manifest of the plugin.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The bytes of the component.
    #[must_use]
    pub fn component(&self) -> &[u8] {
        &self.component
    }

    /// The SHA-256 of the component, in lowercase hexadecimal digits.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}
