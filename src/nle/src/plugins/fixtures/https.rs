//! A small `https` server for the tests of an install. Each server has a port
//! and a certificate of its own.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use rcgen::CertifiedKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

use crate::plugins::install::Downloader;

/// The address of each server. An address needs no lookup.
const HOST: &str = "127.0.0.1";

/// The size of each write of a body with no end.
const BLOCK: [u8; 16 * 1024] = [b' '; 16 * 1024];

/// What the server answers for one path.
#[derive(Clone)]
pub(crate) enum Reply {
    /// The file, with its length.
    File(Vec<u8>),
    /// A body with no length and no end.
    NoEnd,
    /// A redirect to this URL.
    Redirect(String),
    /// The request gets no answer.
    Silence,
}

/// The files of the server, and the path of each request that it got.
#[derive(Default)]
struct State {
    replies: BTreeMap<String, Reply>,
    requests: Vec<String>,
}

/// A server that runs until its drop. A path that it does not hold gives the
/// status 404.
pub(crate) struct HttpsServer {
    port: u16,
    certificate: reqwest::Certificate,
    state: Arc<Mutex<State>>,
    task: JoinHandle<()>,
}

impl Drop for HttpsServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl HttpsServer {
    /// Starts a server with no file.
    pub(crate) async fn start() -> Self {
        let CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed([HOST.to_owned()]).expect("a certificate");
        let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("the usual versions of TLS")
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                PrivatePkcs8KeyDer::from(signing_key.serialize_der()).into(),
            )
            .expect("a certificate that the server takes");
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind((HOST, 0)).await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                // A client that goes away ends only its own connection.
                tokio::spawn(answer(acceptor.clone(), stream, Arc::clone(&shared)));
            }
        });
        Self {
            port,
            certificate: reqwest::Certificate::from_der(cert.der()).expect("a certificate"),
            state,
            task,
        }
    }

    /// Answers each later request for `path` with `reply`.
    pub(crate) fn serve(&self, path: &str, reply: Reply) {
        let mut state = self.state.lock().expect("the state");
        state.replies.insert(path.to_owned(), reply);
    }

    /// The URL of `path` on this server.
    pub(crate) fn url(&self, path: &str) -> String {
        format!("https://{HOST}:{}{path}", self.port)
    }

    /// The path of each request, in the order of the requests.
    pub(crate) fn requests(&self) -> Vec<String> {
        self.state.lock().expect("the state").requests.clone()
    }

    /// A downloader that trusts this server, and that uses no proxy of the
    /// environment.
    pub(crate) fn downloader(&self) -> Downloader {
        let certificate = self.certificate.clone();
        Downloader::configured(move |client| {
            client.no_proxy().add_root_certificate(certificate.clone())
        })
    }
}

/// Reads one request from `stream`, and answers it. An error is the end of the
/// connection.
async fn answer(
    acceptor: TlsAcceptor,
    stream: TcpStream,
    state: Arc<Mutex<State>>,
) -> std::io::Result<()> {
    let mut stream = acceptor.accept(stream).await?;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await?);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
    let reply = {
        let mut state = state.lock().expect("the state");
        state.requests.push(path.clone());
        state.replies.get(&path).cloned()
    };
    let start = |status: &str, field: &str| {
        format!("HTTP/1.1 {status}\r\n{field}Connection: close\r\n\r\n")
    };
    match reply {
        Some(Reply::File(body)) => {
            let length = format!("Content-Length: {}\r\n", body.len());
            stream
                .write_all(start("200 OK", &length).as_bytes())
                .await?;
            stream.write_all(&body).await?;
        }
        Some(Reply::NoEnd) => {
            stream.write_all(start("200 OK", "").as_bytes()).await?;
            loop {
                stream.write_all(&BLOCK).await?;
            }
        }
        Some(Reply::Redirect(target)) => {
            let location = format!("Location: {target}\r\nContent-Length: 0\r\n");
            stream
                .write_all(start("302 Found", &location).as_bytes())
                .await?;
        }
        Some(Reply::Silence) => std::future::pending().await,
        None => {
            stream
                .write_all(start("404 Not Found", "Content-Length: 0\r\n").as_bytes())
                .await?;
        }
    }
    stream.shutdown().await
}
