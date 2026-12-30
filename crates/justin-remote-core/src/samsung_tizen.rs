use crate::cert::ClientIdentity;
use crate::devices::{DeviceRecord, DeviceStore};
use crate::remote::{RemoteCmd, TvRemoteState};
use crate::{CoreError, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::ServerName;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, Mutex};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use unicode_normalization::UnicodeNormalization;

pub fn map_samsung_key(key_code: i32) -> Option<&'static str> {
    match key_code {
        3 => Some("KEY_HOME"),
        4 => Some("KEY_RETURN"),
        19 => Some("KEY_UP"),
        20 => Some("KEY_DOWN"),
        21 => Some("KEY_LEFT"),
        22 => Some("KEY_RIGHT"),
        23 | 66 => Some("KEY_ENTER"),
        24 => Some("KEY_VOLUP"),
        25 => Some("KEY_VOLDOWN"),
        26 => Some("KEY_POWER"),
        67 => Some("KEY_RETURN"),
        82 => Some("KEY_MENU"),
        85 | 126 | 127 => Some("KEY_PLAY"),
        89 => Some("KEY_REWIND"),
        90 => Some("KEY_FF"),
        164 => Some("KEY_MUTE"),
        178 => Some("KEY_SOURCE"),
        _ => None,
    }
}

pub fn build_ws_url(scheme: &str, host: &str, port: u16, token: Option<&str>) -> String {
    let name_b64 = B64.encode("Justin Remote");
    match token.filter(|t| !t.is_empty()) {
        Some(tok) => format!(
            "{scheme}://{host}:{port}/api/v2/channels/samsung.remote.control?name={name_b64}&token={tok}"
        ),
        None => format!(
            "{scheme}://{host}:{port}/api/v2/channels/samsung.remote.control?name={name_b64}"
        ),
    }
}

pub async fn run_session(
    dev: &DeviceRecord,
    identity: &ClientIdentity,
    store: &DeviceStore,
    state: &Arc<Mutex<TvRemoteState>>,
    events: &broadcast::Sender<TvRemoteState>,
    rx: &mut mpsc::Receiver<RemoteCmd>,
) -> Result<bool> {
    let token = dev.auth_token.as_deref();
    let ws_stream = match connect_wss(dev, identity, token).await {
        Ok(s) => s,
        Err(_) => {
            let url = build_ws_url("ws", &dev.host, 8001, token);
            let tcp = timeout(
                Duration::from_secs(4),
                TcpStream::connect((dev.host.as_str(), 8001)),
            )
            .await
            .map_err(|_| CoreError::Timeout("Samsung TV kết nối quá hạn".into()))??;
            let (ws, _) = tokio_tungstenite::client_async(url, tcp)
                .await
                .map_err(|e| CoreError::Protocol(format!("Samsung WS error: {e}")))?;
            return serve_ws(ws, dev, store, state, events, rx).await;
        }
    };
    serve_ws(ws_stream, dev, store, state, events, rx).await
}

async fn connect_wss(
    dev: &DeviceRecord,
    identity: &ClientIdentity,
    token: Option<&str>,
) -> Result<tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>> {
    let port = if dev.remote_port == 6466 {
        8002
    } else {
        dev.remote_port
    };
    let url = build_ws_url("wss", &dev.host, port, token);
    let (tls_cfg, _) = identity.to_rustls_config()?;
    let connector = TlsConnector::from(Arc::new(tls_cfg));
    let tcp = timeout(
        Duration::from_secs(4),
        TcpStream::connect((dev.host.as_str(), port)),
    )
    .await
    .map_err(|_| CoreError::Timeout("Samsung TV WSS quá hạn".into()))??;
    let sni = ServerName::try_from("samsung.tv.local".to_string())
        .map_err(|e| CoreError::Cert(format!("Invalid SNI: {e}")))?;
    let tls = timeout(Duration::from_secs(4), connector.connect(sni, tcp))
        .await
        .map_err(|_| CoreError::Timeout("Samsung TLS quá hạn".into()))??;
    let (ws, _) = tokio_tungstenite::client_async(url, tls)
        .await
        .map_err(|e| CoreError::Protocol(format!("Samsung WSS error: {e}")))?;
    Ok(ws)
}

async fn serve_ws<S>(
    mut ws: tokio_tungstenite::WebSocketStream<S>,
    dev: &DeviceRecord,
    store: &DeviceStore,
    state: &Arc<Mutex<TvRemoteState>>,
    events: &broadcast::Sender<TvRemoteState>,
    rx: &mut mpsc::Receiver<RemoteCmd>,
) -> Result<bool>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    {
        let mut g = state.lock().await;
        g.connected = true;
        g.connecting = false;
        g.last_error = None;
        let _ = events.send(g.clone());
    }

    loop {
        tokio::select! {
            incoming = ws.next() => {
                let Some(Ok(msg)) = incoming else { return Ok(false); };
                if let WsMsg::Text(txt) = msg {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if let Some(tok) = val.pointer("/data/token").and_then(|v| v.as_str()) {
                            let _ = store.set_auth_token(&dev.id, Some(tok.to_string()));
                        }
                    }
                } else if matches!(msg, WsMsg::Close(_)) {
                    return Ok(false);
                }
            }
            maybe_cmd = rx.recv() => {
                let Some(cmd) = maybe_cmd else { return Ok(true); };
                if let Some(payload) = cmd_to_json(cmd) {
                    if ws.send(WsMsg::Text(payload)).await.is_err() {
                        return Ok(false);
                    }
                }
            }
        }
    }
}

fn cmd_to_json(cmd: RemoteCmd) -> Option<String> {
    match cmd {
        RemoteCmd::Key {
            key_code,
            direction,
        } => {
            let key = map_samsung_key(key_code)?;
            let cmd_str = match direction {
                1 => "Press",
                2 => "Release",
                _ => "Click",
            };
            Some(
                json!({
                    "method": "ms.remote.control",
                    "params": {
                        "Cmd": cmd_str,
                        "DataOfCmd": key,
                        "Option": "false",
                        "TypeOfRemote": "SendRemoteKey"
                    }
                })
                .to_string(),
            )
        }
        RemoteCmd::Text { text, .. } => {
            let nfc: String = text.nfc().collect();
            if nfc.is_empty() {
                return None;
            }
            let encoded = B64.encode(nfc.as_bytes());
            Some(
                json!({
                    "method": "ms.remote.control",
                    "params": {
                        "Cmd": encoded,
                        "DataOfCmd": "base64",
                        "TypeOfRemote": "SendInputString"
                    }
                })
                .to_string(),
            )
        }
        RemoteCmd::LaunchApp(link) => {
            let app_id = if link.contains("youtube") || link.contains("tizentube") {
                "111299001912"
            } else if link.contains("netflix") {
                "3201907018807"
            } else if link.contains("fpt") {
                "3201606009684"
            } else {
                return None;
            };
            Some(
                json!({
                    "method": "ms.channel.emit",
                    "params": {
                        "event": "ed.apps.launch",
                        "to": "host",
                        "data": { "appId": app_id, "action_type": "DEEP_LINK" }
                    }
                })
                .to_string(),
            )
        }
        RemoteCmd::ReleaseAllHolds => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_samsung_key_mapping_and_url() {
        assert_eq!(map_samsung_key(24), Some("KEY_VOLUP"));
        assert_eq!(map_samsung_key(4), Some("KEY_RETURN"));
        let url = build_ws_url("wss", "192.168.1.50", 8002, Some("tok123"));
        assert!(url.contains("wss://192.168.1.50:8002/api/v2/channels/samsung.remote.control"));
        assert!(url.contains("&token=tok123"));
    }

    #[test]
    fn test_samsung_text_payload_normalizes_nfc() {
        let decomposed = "Hoa\u{0300}ng Ho\u{0302}n";
        let out = cmd_to_json(RemoteCmd::Text {
            text: decomposed.into(),
            mode: crate::remote::TextMode::Auto,
            submit: false,
        })
        .unwrap();
        let val: serde_json::Value = serde_json::from_str(&out).unwrap();
        let b64 = val.pointer("/params/Cmd").unwrap().as_str().unwrap();
        let decoded = String::from_utf8(B64.decode(b64).unwrap()).unwrap();
        assert_eq!(decoded, "Hoàng Hôn");
    }
}
