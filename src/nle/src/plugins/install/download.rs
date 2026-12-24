//! The download of a plugin into the memory. Nothing here writes a file.

use std::error::Error as _;
use std::sync::Arc;
use std::time::Duration;

use nle_plugins::Manifest;
use reqwest::redirect::Policy;
use reqwest::{Client, ClientBuilder, Url};
use sha2::{Digest, Sha256};

use super::InstallError;

#[cfg(test)]
mod tests;

/// The largest size of the component in bytes.
pub const MAX_COMPONENT_BYTES: usize = 64 * 1024 * 1024;

/// The one scheme that the editor installs from.
const HTTPS: &str = "https";

/// The URL in the text of an error.
const EXAMPLE_URL: &str = "https://example.com/my-plugin/plugin.json";

/// The name of the editor in each request.
const USER_AGENT: &str = concat!("nle/", env!("CARGO_PKG_VERSION"));

/// The longest time that the editor waits for a connection, and for the next
/// part of an answer. A download has no limit for its full time, because the
/// person can cancel it.
const PATIENCE: Duration = Duration::from_secs(60);

/// The URL of a `plugin.json` on `https`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginUrl(Url);

impl PluginUrl {
    /// Reads the text that a person wrote. A fragment goes away, because no
    /// server gets it.
    pub(super) fn parse(text: &str) -> Result<Self, InstallError> {
        let text = text.trim();
        let refuse = |problem: String| {
            Err(InstallError::Url {
                url: text.to_owned(),
                problem,
            })
        };
        let mut url = match Url::parse(text) {
            Ok(url) => url,
            Err(error) => {
                return refuse(format!(
                    "{error}. Write the complete URL of a `{}`, for example {EXAMPLE_URL}.",
                    Manifest::FILE_NAME
                ))
            }
        };
        if !url.username().is_empty() || url.password().is_some() {
            // The window shows the URL, and the install writes it to a file.
            return Err(InstallError::Credentials);
        }
        if url.scheme() != HTTPS {
            return refuse(format!(
                "the scheme is `{}`, and the editor installs only from `{HTTPS}`. Use a URL that \
                 starts with `{HTTPS}://`.",
                url.scheme()
            ));
        }
        let file = url.path_segments().and_then(|mut names| names.next_back());
        if file != Some(Manifest::FILE_NAME) {
            return refuse(format!(
                "it does not name a `{}`. Write the URL of that file, for example {EXAMPLE_URL}.",
                Manifest::FILE_NAME
            ));
        }
        url.set_fragment(None);
        Ok(Self(url))
    }

    /// The URL as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The URL of the component that `manifest` names, in the folder of this
    /// URL. Each part of the entry becomes one part of the path, thus an entry
    /// that starts with the name of a server does not name a different server.
    fn component(&self, manifest: &Manifest) -> Url {
        let mut url = self.0.clone();
        url.set_query(None);
        // A URL on `https` always has a path.
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop().extend(manifest.entry_parts());
        }
        url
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
        let failed = |reason: String| InstallError::Manifest {
            url: source.as_str().to_owned(),
            reason,
        };
        let client = self
            .client()
            .map_err(|error| request_error(&source.0, &error))?;
        let limit = usize::try_from(Manifest::MAX_BYTES).unwrap_or(usize::MAX);
        let bytes = get(&client, &source.0, limit).await?;
        let text = String::from_utf8(bytes)
            .map_err(|error| failed(format!("it is not UTF-8 text: {error}.")))?;
        let manifest = Manifest::parse(&text).map_err(|error| failed(error.to_string()))?;
        Ok(Offer {
            client,
            source,
            text,
            manifest,
        })
    }

    /// Makes the client. It obeys the rules of an install, also with the changes
    /// of `configure`.
    fn client(&self) -> reqwest::Result<Client> {
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(PATIENCE)
            .read_timeout(PATIENCE);
        (self.configure)(client)
            .use_rustls_tls()
            .redirect(Policy::custom(|attempt| {
                if attempt.url().scheme() == HTTPS {
                    // The default stops a chain of redirects with no end.
                    Policy::default().redirect(attempt)
                } else {
                    let target = attempt.url().to_string();
                    attempt.error(NotHttps { target })
                }
            }))
            .build()
    }
}

/// A redirect to an address that is not on `https`.
#[derive(Debug, thiserror::Error)]
#[error("a redirect to {target}")]
struct NotHttps {
    target: String,
}

/// Downloads the file at `url`. It stops at the first byte after `limit`.
async fn get(client: &Client, url: &Url, limit: usize) -> Result<Vec<u8>, InstallError> {
    let failed = |error: reqwest::Error| request_error(url, &error);
    let too_large = || InstallError::Size {
        url: url.to_string(),
        limit,
    };
    let mut response = client.get(url.clone()).send().await.map_err(failed)?;
    let status = response.status();
    if !status.is_success() {
        return Err(InstallError::Status {
            url: url.to_string(),
            status,
        });
    }
    let told = response.content_length().unwrap_or_default();
    if usize::try_from(told).map_or(true, |length| length > limit) {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(failed)? {
        if part.len() > limit.saturating_sub(body.len()) {
            return Err(too_large());
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

/// The error of a request for `url` that gave no complete answer.
fn request_error(url: &Url, error: &reqwest::Error) -> InstallError {
    let url = url.to_string();
    let mut reason = String::new();
    let mut cause = error.source();
    // The first text of the client names only the URL, thus the reason holds the
    // causes below it.
    while let Some(error) = cause {
        if let Some(NotHttps { target }) = error.downcast_ref() {
            return InstallError::Redirect {
                url,
                target: target.clone(),
            };
        }
        if !reason.is_empty() {
            reason.push_str(": ");
        }
        reason.push_str(&error.to_string());
        cause = error.source();
    }
    if reason.is_empty() {
        reason = error.to_string();
    }
    InstallError::Request { url, reason }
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
        let url = self.source.component(&self.manifest);
        let component = get(&self.client, &url, MAX_COMPONENT_BYTES).await?;
        Ok(Download::new(
            self.source,
            self.text,
            self.manifest,
            component,
        ))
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
    /// The plugin of `source`, whose `manifest` is the manifest of `text`.
    pub(super) fn new(
        source: PluginUrl,
        text: String,
        manifest: Manifest,
        component: Vec<u8>,
    ) -> Self {
        Self {
            sha256: format!("{:x}", Sha256::digest(&component)),
            source,
            text,
            manifest,
            component,
        }
    }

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
