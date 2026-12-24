//! An MQTT broker inside the test process.
//!
//! The broker binds a port the operating system chooses, speaks the WebSocket
//! handshake that `rumqttc` demands, and then reads and writes MQTT 3.1.1
//! packets with the packet reader and writer of `rumqttc` itself. So a test
//! reaches no network, holds no AWS credential, and needs no fixed port.
//!
//! The broker takes any byte stream. A test of the session gives it a TCP
//! stream, and a test of the binary gives it a TLS stream.

use bytes::BytesMut;
use futures::{SinkExt, StreamExt};
use rumqttc::mqttbytes::v4::{
    ConnAck, ConnectReturnCode, Packet, Publish, SubAck, SubscribeReasonCode,
};
use rumqttc::QoS;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as HandshakeRequest, Response as HandshakeResponse,
};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

/// The largest MQTT packet the broker reads or writes.
///
/// This is the limit `rumqttc` puts on its own client, so a packet the broker
/// accepts is a packet the client accepts.
const MAX_PACKET_SIZE: usize = 10 * 1024;

/// The longest time one step of a test waits.
///
/// Every wait of this file carries this limit, so a test that waits for
/// something that never arrives fails with a message that names it. A test
/// that hangs blocks every commit of this repository.
pub const STEP_TIMEOUT: Duration = testwait::EVENT_BOUND;

/// The packet identifier of a message that the client must acknowledge.
///
/// MQTT does not permit the identifier zero.
const PUBLISH_PKID: u16 = 1;

/// The header that names the subprotocol of a WebSocket.
const SUBPROTOCOL_HEADER: &str = "Sec-WebSocket-Protocol";

/// The subprotocol AWS IoT Core and `rumqttc` demand.
///
/// `validate_response_headers` of `rumqttc` refuses a handshake answer that
/// does not carry this value, so the broker must send it.
const MQTT_SUBPROTOCOL: &str = "mqtt";

/// The address the broker binds. Port zero asks the operating system to choose.
const ANY_LOCAL_PORT: &str = "127.0.0.1:0";

/// Binds a listener on a port the operating system chooses.
pub async fn listening() -> (TcpListener, u16) {
    let listener = TcpListener::bind(ANY_LOCAL_PORT)
        .await
        .expect("the test could not bind a local port");
    let port = listener
        .local_addr()
        .expect("the listener of the test names no address")
        .port();

    (listener, port)
}

/// Accepts the next connection, before any handshake.
pub async fn accept_stream(listener: &TcpListener) -> TcpStream {
    let (stream, _) = tokio::time::timeout(STEP_TIMEOUT, listener.accept())
        .await
        .expect("the session never opened a connection to the broker")
        .expect("the broker could not accept the connection of the session");

    stream
}

/// One subscription the broker read, as the SUBSCRIBE packet names it.
pub struct Subscription {
    /// The packet identifier the client chose.
    pub pkid: u16,
    /// The topic filter the client asked for.
    pub topic: String,
}

/// An MQTT broker that speaks WebSocket, inside the test process.
pub struct Broker<S> {
    socket: WebSocketStream<S>,
    /// The bytes that arrived and do not yet make a whole packet.
    ///
    /// A WebSocket carries the MQTT byte stream inside binary messages, and one
    /// message holds any part of that stream: two packets, or half of one. So
    /// the broker keeps what arrived and reads a packet out of it only when the
    /// packet is whole.
    buffer: BytesMut,
}

impl Broker<TcpStream> {
    /// Accepts one connection and completes the WebSocket handshake.
    ///
    /// The listener stays with the caller, so a test that watches a session
    /// reconnect accepts a second connection on the same port.
    pub async fn accept(listener: &TcpListener) -> Self {
        Self::open(accept_stream(listener).await).await
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Broker<S> {
    /// Completes the WebSocket handshake on `stream`.
    pub async fn open(stream: S) -> Self {
        let socket = tokio_tungstenite::accept_hdr_async(
            stream,
            |_: &HandshakeRequest,
             mut response: HandshakeResponse|
             -> Result<HandshakeResponse, ErrorResponse> {
                // `rumqttc` refuses an answer that names no subprotocol.
                response.headers_mut().insert(
                    SUBPROTOCOL_HEADER,
                    HeaderValue::from_static(MQTT_SUBPROTOCOL),
                );
                Ok(response)
            },
        )
        .await
        .expect("the WebSocket handshake of the session failed");

        Self {
            socket,
            buffer: BytesMut::new(),
        }
    }

    /// Reads the next whole MQTT packet the client sent.
    async fn read_packet(&mut self) -> Packet {
        loop {
            match Packet::read(&mut self.buffer, MAX_PACKET_SIZE) {
                Ok(packet) => return packet,
                Err(rumqttc::mqttbytes::Error::InsufficientBytes(_)) => (),
                Err(error) => panic!("the client sent bytes that are not an MQTT packet: {error}"),
            }

            let message = tokio::time::timeout(STEP_TIMEOUT, self.socket.next())
                .await
                .expect("the client sent no more bytes, and the packet is not whole")
                .expect("the client closed the connection before it sent a whole packet")
                .expect("the WebSocket of the broker failed");

            match message {
                Message::Binary(bytes) => self.buffer.extend_from_slice(&bytes),
                Message::Ping(_) | Message::Pong(_) => (),
                other => panic!("the client sent a message that carries no MQTT bytes: {other:?}"),
            }
        }
    }

    /// Writes one MQTT packet as one binary WebSocket message.
    async fn write_packet(&mut self, packet: &Packet) {
        let mut bytes = BytesMut::new();
        packet
            .write(&mut bytes, MAX_PACKET_SIZE)
            .expect("the broker built a packet it cannot write");

        self.socket
            .send(Message::Binary(bytes.freeze()))
            .await
            .expect("the broker could not send a packet");
    }

    /// Reads the CONNECT of the client and accepts the connection.
    pub async fn accept_connection(&mut self) {
        match self.read_packet().await {
            Packet::Connect(_) => (),
            other => {
                panic!("the first packet of an MQTT session is a CONNECT, and this is {other:?}")
            }
        }

        self.write_packet(&Packet::ConnAck(ConnAck::new(
            ConnectReturnCode::Success,
            false,
        )))
        .await;
    }

    /// Reads one SUBSCRIBE and gives its packet identifier and its topic.
    pub async fn read_subscribe(&mut self) -> Subscription {
        match self.read_packet().await {
            Packet::Subscribe(subscribe) => {
                let filter = subscribe
                    .filters
                    .first()
                    .expect("a SUBSCRIBE names at least one topic filter");

                Subscription {
                    pkid: subscribe.pkid,
                    topic: filter.path.clone(),
                }
            }
            other => panic!("the client sent {other:?} where a SUBSCRIBE belongs"),
        }
    }

    /// Answers one subscription with a grant of `qos`.
    pub async fn grant(&mut self, pkid: u16, qos: QoS) {
        self.write_packet(&Packet::SubAck(SubAck::new(
            pkid,
            vec![SubscribeReasonCode::Success(qos)],
        )))
        .await;
    }

    /// Answers one subscription with a refusal.
    pub async fn refuse(&mut self, pkid: u16) {
        self.write_packet(&Packet::SubAck(SubAck::new(
            pkid,
            vec![SubscribeReasonCode::Failure],
        )))
        .await;
    }

    /// Sends one message to the client.
    pub async fn publish(&mut self, topic: &str, payload: &[u8]) {
        self.write_packet(&Packet::Publish(Publish::new(
            topic,
            QoS::AtMostOnce,
            payload.to_vec(),
        )))
        .await;
    }

    /// Sends one message to the client, and waits for its PUBACK.
    ///
    /// The message has the quality of service "at least once". `rumqttc`
    /// flushes the PUBACK before it gives the message to the session. Thus,
    /// after this call, the next step of the session is the print of this
    /// message.
    pub async fn publish_acknowledged(&mut self, topic: &str, payload: &[u8]) {
        let mut publish = Publish::new(topic, QoS::AtLeastOnce, payload.to_vec());
        publish.pkid = PUBLISH_PKID;
        self.write_packet(&Packet::Publish(publish)).await;

        match self.read_packet().await {
            Packet::PubAck(ack) if ack.pkid == PUBLISH_PKID => (),
            other => panic!("the client sent {other:?} where a PUBACK belongs"),
        }
    }

    /// Reads the DISCONNECT of a clean shutdown.
    pub async fn read_disconnect(&mut self) {
        match self.read_packet().await {
            Packet::Disconnect => (),
            other => panic!("the client sent {other:?} where a DISCONNECT belongs"),
        }
    }

    /// Waits until the client closes the connection.
    ///
    /// The broker holds its end open, so the connection ends only when the run
    /// of the session ends. A client that sends another packet first fails the
    /// test, because a run that stopped sends nothing.
    pub async fn read_nothing_more(&mut self) {
        loop {
            let message = tokio::time::timeout(STEP_TIMEOUT, self.socket.next())
                .await
                .expect("the client held the connection open, and the run had to stop");

            match message {
                // The client closed the connection, in one way or the other.
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => (),
                Some(Ok(other)) => panic!("the client sent {other:?} after the run had to stop"),
            }
        }
    }
}
