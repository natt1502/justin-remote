use crate::cert::{compute_pairing_secret, ClientIdentity};
use crate::devices::DeviceStore;
use crate::proto::polo::{Configuration, Encoding, Options, OuterMessage, PairingRequest, Secret};
use crate::proto::{
    encode_frame, FrameDecoder, ENCODING_HEX, PAIRING_PROTOCOL_VERSION, ROLE_INPUT, STATUS_OK,
};
use crate::{CoreError, Result};
use prost::Message;
use rustls::pki_types::ServerName;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

struct ActivePairing {
    stream: TlsStream<TcpStream>,
    decoder: FrameDecoder,
    server_cert_der: Vec<u8>,
    device_id: String,
}

#[derive(Clone)]
pub struct PairingManager {
    identity: ClientIdentity,
    store: DeviceStore,
    sessions: Arc<Mutex<HashMap<String, ActivePairing>>>,
}

impl PairingManager {
    pub fn new(identity: ClientIdentity, store: DeviceStore) -> Self {
        Self {
            identity,
            store,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn start_pairing(&self, device_id: &str, client_name: &str) -> Result<()> {
        let dev = self
            .store
            .get(device_id)
            .ok_or_else(|| CoreError::NotFound(device_id.to_string()))?;

        let (tls_cfg, captured_cert) = self.identity.to_rustls_config()?;
        let connector = TlsConnector::from(Arc::new(tls_cfg));
        let addr = format!("{}:{}", dev.host, dev.pair_port);
        let tcp = timeout(Duration::from_secs(5), TcpStream::connect(&addr))
            .await
            .map_err(|_| CoreError::Timeout(format!("Kết nối ghép đôi tới {addr} quá hạn")))??;
        let _ = tcp.set_nodelay(true);

        let server_name = ServerName::try_from("androidtvremote2.local".to_string())
            .map_err(|e| CoreError::Cert(format!("Invalid SNI: {e}")))?;
        let mut tls = timeout(Duration::from_secs(5), connector.connect(server_name, tcp))
            .await
            .map_err(|_| CoreError::Timeout("TLS handshake ghép đôi quá hạn".into()))??;

        let server_cert_der = captured_cert
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| CoreError::Cert("Không lấy được chứng chỉ từ TV".into()))?;

        let mut decoder = FrameDecoder::default();

        // 1. PairingRequest
        let req = OuterMessage {
            protocol_version: PAIRING_PROTOCOL_VERSION,
            status: STATUS_OK,
            pairing_request: Some(PairingRequest {
                service_name: "atvremote".into(),
                client_name: Some(client_name.to_string()),
            }),
            pairing_request_ack: None,
            options: None,
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        send_polo(&mut tls, &req).await?;
        let ack = read_polo(&mut tls, &mut decoder).await?;
        if ack.pairing_request_ack.is_none() {
            return Err(CoreError::Protocol(
                "TV không phản hồi PairingRequestAck".into(),
            ));
        }

        // 2. Options
        let opts = OuterMessage {
            protocol_version: PAIRING_PROTOCOL_VERSION,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: Some(Options {
                input_encodings: vec![Encoding {
                    encoding_type: ENCODING_HEX,
                    symbol_length: 6,
                }],
                output_encodings: vec![],
                preferred_role: Some(ROLE_INPUT),
            }),
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        send_polo(&mut tls, &opts).await?;
        let srv_opts = read_polo(&mut tls, &mut decoder).await?;
        if srv_opts.options.is_none() {
            return Err(CoreError::Protocol("TV không gửi Options".into()));
        }

        // 3. Configuration -> TV displays 6-char hex PIN
        let cfg = OuterMessage {
            protocol_version: PAIRING_PROTOCOL_VERSION,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: None,
            configuration: Some(Configuration {
                encoding: Encoding {
                    encoding_type: ENCODING_HEX,
                    symbol_length: 6,
                },
                client_role: ROLE_INPUT,
            }),
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        send_polo(&mut tls, &cfg).await?;
        let cfg_ack = read_polo(&mut tls, &mut decoder).await?;
        if cfg_ack.configuration_ack.is_none() {
            return Err(CoreError::Protocol("TV từ chối cấu hình ghép đôi".into()));
        }

        let session = ActivePairing {
            stream: tls,
            decoder,
            server_cert_der,
            device_id: dev.id.clone(),
        };
        self.sessions.lock().await.insert(dev.id, session);
        Ok(())
    }

    pub async fn finish_pairing(&self, device_id: &str, pin_hex: &str) -> Result<()> {
        let mut session = self
            .sessions
            .lock()
            .await
            .remove(device_id)
            .ok_or_else(|| CoreError::Protocol("Phiên ghép đôi chưa mở hoặc đã hết hạn".into()))?;

        let secret_bytes = match compute_pairing_secret(
            &self.identity.cert_der,
            &session.server_cert_der,
            pin_hex,
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                // Keep session alive so user can retry PIN typo without restarting
                self.sessions
                    .lock()
                    .await
                    .insert(device_id.to_string(), session);
                return Err(err);
            }
        };

        let msg = OuterMessage {
            protocol_version: PAIRING_PROTOCOL_VERSION,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: None,
            configuration: None,
            configuration_ack: None,
            secret: Some(Secret {
                secret: secret_bytes,
            }),
            secret_ack: None,
        };
        send_polo(&mut session.stream, &msg).await?;
        let ack = read_polo(&mut session.stream, &mut session.decoder).await?;
        if ack.secret_ack.is_none() {
            return Err(CoreError::InvalidPin("TV từ chối mã PIN".into()));
        }
        let _ = session.stream.shutdown().await;
        self.store.set_paired(&session.device_id, true)?;
        Ok(())
    }
}

async fn send_polo(tls: &mut TlsStream<TcpStream>, msg: &OuterMessage) -> Result<()> {
    let bytes = encode_frame(msg);
    tls.write_all(&bytes).await?;
    tls.flush().await?;
    Ok(())
}

async fn read_polo(
    tls: &mut TlsStream<TcpStream>,
    decoder: &mut FrameDecoder,
) -> Result<OuterMessage> {
    let mut buf = [0u8; 4096];
    loop {
        if let Some(frame) = decoder.next_frame()? {
            let msg = OuterMessage::decode(frame.as_slice())?;
            if msg.status != STATUS_OK {
                return Err(CoreError::Protocol(format!(
                    "TV trả về mã lỗi ghép đôi {}",
                    msg.status
                )));
            }
            return Ok(msg);
        }
        let n = timeout(Duration::from_secs(10), tls.read(&mut buf))
            .await
            .map_err(|_| CoreError::Timeout("Hết thời gian chờ TV phản hồi ghép đôi".into()))??;
        if n == 0 {
            return Err(CoreError::Protocol("TV đã đóng kết nối ghép đôi".into()));
        }
        decoder.push(&buf[..n]);
    }
}
