//! A run of the real binary that holds a session with the broker of the tests.
//!
//! The binary connects through TLS only. So the broker answers with a
//! certificate that the test makes, and the binary trusts that certificate
//! through `SSL_CERT_FILE`, which names the one root that the run reads.
//!
//! The run reaches no AWS account. `--endpoint` names the broker, so the tool
//! does not ask AWS for the endpoint. The region and the credentials come from
//! the environment that this file writes, and the credentials are the published
//! test vectors of AWS Signature Version 4.

use crate::binary::subito;
use crate::broker::{accept_stream, listening, Broker, STEP_TIMEOUT};
use rcgen::CertifiedKey;
use rumqttc::QoS;
use std::ffi::c_int;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use stopsignals::testing::start_with_dispositions;
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, ChildStderr, ChildStdout};
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::server::TlsStream;
use tokio_rustls::TlsAcceptor;

/// The address of the broker, as the certificate names it.
///
/// An address needs no lookup. `localhost` names an IPv6 address too, and a
/// different process can listen there on the port of the broker.
const BROKER_HOST: &str = "127.0.0.1";

/// The topic filter of each run.
const TOPIC_FILTER: &str = "sensors/#";

/// The topic of each message that the broker sends.
const TOPIC: &str = "sensors/kitchen";

/// The region of each run. The broker does not read it.
const REGION: &str = "us-east-1";

/// The access key identifier of the published AWS Signature Version 4 test
/// vectors. It names no account.
const ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The secret access key of the published AWS Signature Version 4 test
/// vectors. It opens no account.
const SECRET_ACCESS_KEY: &str = "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY";

/// A run of the binary whose subscription the broker granted.
///
/// A drop kills the binary, also when an assertion failed.
pub struct Connected {
    child: Child,
    /// The broker at the other end of the session.
    pub broker: Broker<TlsStream<TcpStream>>,
    messages: BufReader<ChildStdout>,
    reports: BufReader<ChildStderr>,
    /// Holds the certificate, and is the home directory of the run.
    _home: TempDir,
}

impl Connected {
    /// Starts the binary and waits until it reports its subscription.
    ///
    /// The run starts with each signal of `ignored` set to ignore, and with
    /// each other stop signal at its default action.
    pub async fn start(ignored: &[c_int]) -> Self {
        let home = TempDir::new().expect("the test could not make a directory");
        let (acceptor, certificate) = tls_server();
        let certificate_file = home.path().join("broker.pem");
        std::fs::write(&certificate_file, certificate)
            .expect("the test could not write the certificate");
        let (listener, port) = listening().await;

        let mut command = subito();
        command
            .args(["--endpoint", &format!("{BROKER_HOST}:{port}"), TOPIC_FILTER])
            .env("HOME", home.path())
            .env("SSL_CERT_FILE", &certificate_file)
            .env("AWS_CONFIG_FILE", home.path().join("no-config"))
            .env(
                "AWS_SHARED_CREDENTIALS_FILE",
                home.path().join("no-credentials"),
            )
            .env("AWS_EC2_METADATA_DISABLED", "true")
            .env("AWS_REGION", REGION)
            .env("AWS_ACCESS_KEY_ID", ACCESS_KEY_ID)
            .env("AWS_SECRET_ACCESS_KEY", SECRET_ACCESS_KEY)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        start_with_dispositions(&mut command, ignored);
        let mut child = tokio::process::Command::from(command)
            .kill_on_drop(true)
            .spawn()
            .expect("the test could not start subito");
        let messages = BufReader::new(child.stdout.take().expect("the stdout of subito"));
        let mut reports = BufReader::new(child.stderr.take().expect("the stderr of subito"));

        let stream = tokio::select! {
            stream = accept_stream(&listener) => stream,
            status = child.wait() => {
                let mut reported = String::new();
                reports.read_to_string(&mut reported).await.ok();
                panic!("subito ended before it connected: {status:?}, stderr: {reported}");
            }
        };
        let stream = tokio::time::timeout(STEP_TIMEOUT, acceptor.accept(stream))
            .await
            .expect("subito did not complete the TLS handshake")
            .expect("the TLS handshake of subito failed");

        let mut run = Self {
            child,
            broker: Broker::open(stream).await,
            messages,
            reports,
            _home: home,
        };
        run.broker.accept_connection().await;
        let subscription = run.broker.read_subscribe().await;
        assert_eq!(subscription.topic, TOPIC_FILTER);
        run.broker.grant(subscription.pkid, QoS::AtMostOnce).await;
        assert_eq!(
            next_line(&mut run.reports).await,
            format!("Subscribed: {TOPIC_FILTER} (QoS 0)\n")
        );

        run
    }

    /// Sends one message to the run, and waits until the run prints it.
    pub async fn deliver(&mut self, payload: &str) {
        self.broker.publish(TOPIC, payload.as_bytes()).await;

        for expected in [
            format!("Topic: {TOPIC}\n"),
            format!("Message: {payload}\n"),
            "\n".to_string(),
        ] {
            assert_eq!(next_line(&mut self.messages).await, expected);
        }
    }

    /// Sends `signal` to the run.
    pub fn signal(&self, signal: c_int) {
        let pid = self.child.id().expect("subito ended before the signal");
        let pid = i32::try_from(pid).expect("a process id fits in i32");
        // SAFETY: `kill` takes two integers and touches no memory. The process
        // is the child of this run, and nothing waited for it yet, so the number
        // still names it.
        let sent = unsafe { libc::kill(pid, signal) };
        assert_eq!(sent, 0, "the test could not send signal {signal}");
    }

    /// Waits until the run ends, and gives its status and the rest of its
    /// reports.
    pub async fn end(&mut self) -> (ExitStatus, String) {
        let mut reported = String::new();
        let status = tokio::time::timeout(STEP_TIMEOUT, async {
            self.reports
                .read_to_string(&mut reported)
                .await
                .expect("the test could not read the stderr of subito");
            self.child.wait().await
        })
        .await
        .expect("subito did not end")
        .expect("the test could not wait for subito");

        (status, reported)
    }
}

/// Makes a TLS server with a new certificate for [`BROKER_HOST`], and gives the
/// certificate in the PEM form too.
///
/// The server names its crypto provider, because this build holds two of them.
fn tls_server() -> (TlsAcceptor, String) {
    let CertifiedKey { cert, signing_key } =
        rcgen::generate_simple_self_signed([BROKER_HOST.to_string()])
            .expect("the test could not make a certificate");
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("the provider supports the usual versions of TLS")
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(signing_key.serialize_der()).into(),
        )
        .expect("the server refused the certificate of the test");

    (TlsAcceptor::from(Arc::new(config)), cert.pem())
}

/// Reads the next line of `stream`, with its line feed. The end of the stream
/// gives the empty string.
async fn next_line(stream: &mut (impl AsyncRead + Unpin + AsyncBufReadExt)) -> String {
    let mut line = String::new();
    tokio::time::timeout(STEP_TIMEOUT, stream.read_line(&mut line))
        .await
        .expect("subito did not print a line")
        .expect("the test could not read a line of subito");

    line
}

/// This build holds two crypto providers of rustls, as a build of the whole
/// workspace does. A tool that selects no provider then panics before it
/// connects.
#[tokio::test]
async fn the_binary_subscribes_and_prints_a_message_through_tls() {
    let mut run = Connected::start(&[]).await;

    run.deliver("21").await;
}
