//! The tests of the download. Each test has a local `https` server of its own.

use std::io::ErrorKind;
use std::net::TcpListener;

use super::super::super::fixtures::https::{HttpsServer, Reply};
use super::*;

/// The path of the manifest on the server of each test.
const MANIFEST: &str = "/plugins/grid/plugin.json";
/// The path of the component with the entry `plugin.wasm`.
const COMPONENT: &str = "/plugins/grid/plugin.wasm";
/// The SHA-256 of `abc`, from the examples of FIPS 180-4.
const SHA256_OF_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// The largest manifest.
fn manifest_limit() -> usize {
    usize::try_from(Manifest::MAX_BYTES).expect("a small limit")
}

/// The text of a manifest with the component at `entry`.
fn manifest(entry: &str) -> String {
    serde_json::json!({
        "name": "grid",
        "version": "1.2.3",
        "type": "filter",
        "description": "Moves each event to a grid 日本語",
        "entry": entry,
    })
    .to_string()
}

/// A server with a manifest and its component.
async fn server(manifest: impl Into<Vec<u8>>, component: Reply) -> HttpsServer {
    let server = HttpsServer::start().await;
    server.serve(MANIFEST, Reply::File(manifest.into()));
    server.serve(COMPONENT, component);
    server
}

/// Downloads the plugin at `path`.
async fn download_at(server: &HttpsServer, path: &str) -> Result<Download, InstallError> {
    let offer = server.downloader().offer(&server.url(path)).await?;
    offer.component().await
}

async fn download(server: &HttpsServer) -> Result<Download, InstallError> {
    download_at(server, MANIFEST).await
}

#[tokio::test]
async fn a_download_gives_the_plugin_and_its_facts() {
    let text = manifest("./dist/the plugin.wasm");
    let server = server(text.clone(), Reply::NoEnd).await;
    let path = "/plugins/grid/dist/the%20plugin.wasm";
    server.serve(path, Reply::File(b"abc".to_vec()));

    let download = download(&server).await.expect("a download");
    assert_eq!(download.manifest().name().as_str(), "grid");
    assert_eq!(download.manifest_text(), text);
    assert_eq!(download.component(), b"abc");
    assert_eq!(download.sha256(), SHA256_OF_ABC);
    assert_eq!(download.source().as_str(), server.url(MANIFEST));
    assert_eq!(server.requests(), [MANIFEST, path]);
}

#[test]
fn a_url_that_names_no_plugin_on_https_is_refused() {
    let refused = [
        ("http://example.com/plugin.json", "`http`"),
        ("file:///tmp/plugin.json", "`file`"),
        ("ftp://example.com/plugin.json", "`ftp`"),
        ("data:text/plain,/plugin.json", "`data`"),
        ("example.com/plugin.json", "Write the complete URL"),
        ("", "Write the complete URL"),
        ("https://example.com/plugin.wasm", "`plugin.json`"),
        ("https://example.com/plugin.json/", "`plugin.json`"),
        ("https://example.com/", "`plugin.json`"),
    ];
    for (url, text) in refused {
        let error = PluginUrl::parse(url).expect_err(url);
        assert!(matches!(error, InstallError::Url { .. }), "{url}: {error}");
        assert!(error.to_string().contains(text), "{url}: {error}");
    }
}

/// The window shows the error, thus the error must not show the password.
#[test]
fn a_url_with_a_user_name_or_a_password_is_refused() {
    for user in ["tim:secret", "tim", ":secret"] {
        for scheme in ["https", "http"] {
            let url = format!("{scheme}://{user}@example.com/plugin.json");
            let error = PluginUrl::parse(&url).expect_err(user);
            assert!(matches!(error, InstallError::Credentials), "{error}");
            assert!(!error.to_string().contains("secret"), "{error}");
        }
    }
}

#[test]
fn a_url_loses_its_spaces_and_its_fragment() {
    let url = PluginUrl::parse("  https://Example.com:443/a/plugin.json?v=2#top\n");
    assert_eq!(
        url.expect("a URL").as_str(),
        "https://example.com/a/plugin.json?v=2"
    );
}

/// An entry is only names, thus no spelling of it gives a different server or a
/// different folder.
#[test]
fn the_component_is_in_the_folder_of_the_url() {
    let component = |url: &str, entry: &str| {
        let manifest = Manifest::parse(&manifest(entry)).expect("a valid entry");
        let url = PluginUrl::parse(url).expect("a URL");
        url.component(&manifest).to_string()
    };
    let deep = "https://example.com/a/plugin.json?token=1";
    assert_eq!(
        component("https://example.com/plugin.json", "./plugin.wasm"),
        "https://example.com/plugin.wasm"
    );
    for (entry, path) in [
        ("plugin.wasm", "plugin.wasm"),
        ("dist/日本.wasm", "dist/%E6%97%A5%E6%9C%AC.wasm"),
        ("evil.example/x.wasm", "evil.example/x.wasm"),
        ("%2e%2e/x.wasm", "%252e%252e/x.wasm"),
        ("x.wasm?a#b", "x.wasm%3Fa%23b"),
    ] {
        assert_eq!(
            component(deep, entry),
            format!("https://example.com/a/{path}"),
            "{entry}"
        );
    }
}

/// The client drops some characters of a URL. The manifest refuses each entry
/// that such a character changes.
#[test]
fn no_character_of_an_entry_gives_a_different_folder_or_a_different_file() {
    let source = PluginUrl::parse("https://example.com/a/b/plugin.json").expect("a URL");
    let component = |entry: &str| {
        let manifest = Manifest::parse(&manifest(entry)).ok()?;
        Some(source.component(&manifest).to_string())
    };
    let mut refused = Vec::new();
    for character in (0..128_u8).map(char::from) {
        if let Some(url) = component(&format!("..{character}/x.wasm")) {
            assert!(
                url.starts_with("https://example.com/a/b/"),
                "{character:?}: {url}"
            );
        }
        match component(&format!("a{character}b.wasm")) {
            Some(url) => assert_ne!(url, "https://example.com/a/b/ab.wasm", "{character:?}"),
            None => refused.push(character),
        }
    }
    let expected: Vec<char> = (0..128_u8)
        .map(char::from)
        .filter(|character| character.is_ascii_control() || *character == ':')
        .collect();
    assert_eq!(refused, expected);
}

#[tokio::test]
async fn an_entry_that_leaves_the_folder_is_refused_with_no_request_for_it() {
    for entry in ["../plugin.wasm", "dist/../../plugin.wasm", "/plugin.wasm"] {
        let server = server(manifest(entry), Reply::File(b"abc".to_vec())).await;
        let error = download(&server).await.expect_err(entry);
        assert!(matches!(error, InstallError::Manifest { .. }), "{error}");
        assert!(error.to_string().contains("`entry`"), "{entry}: {error}");
        assert_eq!(server.requests(), [MANIFEST], "{entry}");
    }
}

#[tokio::test]
async fn a_manifest_that_breaks_a_rule_is_refused_with_no_request_for_the_component() {
    let cases: [(&[u8], &str); 2] = [(b"{}", "`name`"), (b"{\"name\": \"\xff\"}", "UTF-8")];
    for (manifest, text) in cases {
        let server = server(manifest, Reply::File(b"abc".to_vec())).await;
        let error = download(&server).await.expect_err(text);
        assert!(matches!(error, InstallError::Manifest { .. }), "{error}");
        assert!(error.to_string().contains(text), "{error}");
        assert!(error.to_string().contains(&server.url(MANIFEST)), "{error}");
        assert_eq!(server.requests(), [MANIFEST]);
    }
}

/// The plain server holds the same file, and it must get no connection.
#[tokio::test]
async fn a_redirect_to_http_is_refused() {
    let plain = TcpListener::bind("127.0.0.1:0").expect("a port");
    plain.set_nonblocking(true).expect("a listener");
    let port = plain.local_addr().expect("an address").port();
    for path in [MANIFEST, COMPONENT] {
        let target = format!("http://127.0.0.1:{port}{path}");
        let server = server(manifest("plugin.wasm"), Reply::File(b"abc".to_vec())).await;
        server.serve(path, Reply::Redirect(target.clone()));

        let error = download(&server).await.expect_err(path);
        assert!(matches!(error, InstallError::Redirect { .. }), "{error}");
        assert!(error.to_string().contains(&target), "{error}");
        let connection = plain.accept().expect_err("no connection").kind();
        assert_eq!(connection, ErrorKind::WouldBlock);
    }
}

/// A release page sends each file to a different address. The component is
/// relative to the URL of the person, and not to that address.
#[tokio::test]
async fn a_redirect_on_https_is_followed() {
    let server = server(manifest("plugin.wasm"), Reply::File(b"abc".to_vec())).await;
    let latest = "/latest/plugin.json";
    server.serve(latest, Reply::Redirect(server.url(MANIFEST)));
    server.serve("/latest/plugin.wasm", Reply::Redirect(COMPONENT.to_owned()));

    let download = download_at(&server, latest).await.expect("a download");
    assert_eq!(download.component(), b"abc");
    assert_eq!(download.source().as_str(), server.url(latest));
    assert_eq!(
        server.requests(),
        [latest, MANIFEST, "/latest/plugin.wasm", COMPONENT]
    );
}

#[tokio::test]
async fn a_redirect_with_no_end_is_refused() {
    let server = HttpsServer::start().await;
    server.serve(MANIFEST, Reply::Redirect(MANIFEST.to_owned()));
    let error = download(&server).await.expect_err("a loop");
    assert!(matches!(error, InstallError::Request { .. }), "{error}");
    assert!(error.to_string().contains("redirect"), "{error}");
}

/// The text of a manifest with spaces at its end, to make `length` bytes.
fn manifest_of(length: usize) -> Vec<u8> {
    let mut text = manifest("plugin.wasm").into_bytes();
    text.resize(length, b' ');
    text
}

#[tokio::test]
async fn a_file_at_its_size_limit_downloads() {
    let component = vec![0; MAX_COMPONENT_BYTES];
    let server = server(manifest_of(manifest_limit()), Reply::File(component)).await;
    let download = download(&server).await.expect("a download");
    assert_eq!(download.manifest_text().len(), 65_536);
    assert_eq!(download.component().len(), 67_108_864);
}

/// The server tells the length of one body, and the other body has no end.
#[tokio::test]
async fn a_file_over_its_size_limit_is_refused() {
    let small = || Reply::File(manifest("plugin.wasm").into_bytes());
    let large = |limit: usize| Reply::File(manifest_of(limit + 1));
    for (path, limit, manifest, component) in [
        (MANIFEST, 65_536, large(manifest_limit()), small()),
        (MANIFEST, 65_536, Reply::NoEnd, small()),
        (COMPONENT, 67_108_864, small(), large(MAX_COMPONENT_BYTES)),
        (COMPONENT, 67_108_864, small(), Reply::NoEnd),
    ] {
        let server = HttpsServer::start().await;
        server.serve(MANIFEST, manifest);
        server.serve(COMPONENT, component);
        let error = download(&server).await.expect_err(path).to_string();
        let expected = format!("{} has more than {limit} bytes", server.url(path));
        assert!(error.starts_with(&expected), "{error}");
    }
}

#[tokio::test]
async fn a_status_that_is_not_a_success_is_refused() {
    let server = server(manifest("absent.wasm"), Reply::NoEnd).await;
    for path in ["/plugin.json", MANIFEST] {
        let error = download_at(&server, path).await.expect_err(path);
        assert!(matches!(error, InstallError::Status { .. }), "{error}");
        assert!(error.to_string().contains("404 Not Found"), "{error}");
    }
}

#[tokio::test]
async fn a_server_with_no_trusted_certificate_is_refused() {
    let server = server(manifest("plugin.wasm"), Reply::File(b"abc".to_vec())).await;
    let downloader = Downloader::configured(ClientBuilder::no_proxy);
    let error = downloader
        .offer(&server.url(MANIFEST))
        .await
        .expect_err("a certificate that nobody trusts");
    assert!(matches!(error, InstallError::Request { .. }), "{error}");
    assert!(
        error.to_string().contains("invalid peer certificate"),
        "{error}"
    );
    assert_eq!(server.requests(), [""; 0]);
    assert!(
        error
            .to_string()
            .contains("the certificate of the server is from a public authority"),
        "{error}"
    );
}

/// The time in which the server gives no answer. It never answers, thus a short
/// time cannot fail the test on a slow machine.
const QUIET_SERVER: Duration = Duration::from_millis(50);

#[tokio::test]
async fn a_server_that_does_not_answer_is_refused() {
    let server = server(manifest("plugin.wasm"), Reply::NoEnd).await;
    server.serve(MANIFEST, Reply::Silence);
    let trusted = server.downloader();
    let downloader = Downloader::configured(move |client| {
        (trusted.configure)(client).read_timeout(QUIET_SERVER)
    });
    let error = downloader
        .offer(&server.url(MANIFEST))
        .await
        .expect_err("no answer");
    assert!(matches!(error, InstallError::Request { .. }), "{error}");
    assert!(error.to_string().contains("timed out"), "{error}");
}
