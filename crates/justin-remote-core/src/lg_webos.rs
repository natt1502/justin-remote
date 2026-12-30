use crate::cert::ClientIdentity;
use crate::devices::{DeviceRecord, DeviceStore};
use crate::remote::{RemoteCmd, TvRemoteState};
use crate::{CoreError, Result};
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

pub fn map_lg_button(key_code: i32) -> Option<&'static str> {
    match key_code {
        3 => Some("HOME"),
        4 | 67 => Some("BACK"),
        19 => Some("UP"),
        20 => Some("DOWN"),
        21 => Some("LEFT"),
        22 => Some("RIGHT"),
        23 | 66 => Some("ENTER"),
        82 => Some("MENU"),
        85 | 126 => Some("PLAY"),
        89 => Some("REWIND"),
        90 => Some("FASTFORWARD"),
        127 => Some("PAUSE"),
        _ => None,
    }
}

pub fn build_register_payload(client_key: Option<&str>) -> String {
    let mut payload = json!({
        "forcePairing": false,
        "manifest": {
            "appVersion": "1.0",
            "manifestVersion": 1,
            "permissions": [
                "LAUNCH",
                "CONTROL_AUDIO",
                "CONTROL_INPUT_TEXT",
                "CONTROL_INPUT_JOYSTICK",
                "CONTROL_POWER",
                "READ_RUNNING_APPS"
            ]
        }
    });
    if let Some(key) = client_key.filter(|k| !k.is_empty()) {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("client-key".into(), serde_json::Value::String(key.into()));
        }
    }
    json!({
        "id": "reg_0",
        "type": "register",
        "payload": payload
    })
    .to_string()
}

pub async fn run_session(
    dev: &DeviceRecord,
    identity: &ClientIdentity,
    store: &DeviceStore,
    state: &Arc<Mutex<TvRemoteState>>,
    events: &broadcast::Sender<TvRemoteState>,
    rx: &mut mpsc::Receiver<RemoteCmd>,
) -> Result<bool> {
    let port = if dev.remote_port == 6466 {
        3001
    } else {
        dev.remote_port
    };
    match connect_wss(dev, identity, port).await {
        Ok(ws) => serve_ws(ws, dev, store, state, events, rx).await,
        Err(_) => {
            let tcp = timeout(
                Duration::from_secs(4),
                TcpStream::connect((dev.host.as_str(), 3000)),
            )
            .await
            .map_err(|_| CoreError::Timeout("LG TV kết nối quá hạn".into()))??;
            let url = format!("ws://{}:3000", dev.host);
            let (ws, _) = tokio_tungstenite::client_async(url, tcp)
                .await
                .map_err(|e| CoreError::Protocol(format!("LG WS error: {e}")))?;
            serve_ws(ws, dev, store, state, events, rx).await
        }
    }
}

async fn connect_wss(
    dev: &DeviceRecord,
    identity: &ClientIdentity,
    port: u16,
) -> Result<tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>> {
    let url = format!("wss://{}:{port}", dev.host);
    let (tls_cfg, _) = identity.to_rustls_config()?;
    let connector = TlsConnector::from(Arc::new(tls_cfg));
    let tcp = timeout(
        Duration::from_secs(4),
        TcpStream::connect((dev.host.as_str(), port)),
    )
    .await
    .map_err(|_| CoreError::Timeout("LG TV WSS quá hạn".into()))??;
    let sni = ServerName::try_from("lgwebostv.local".to_string())
        .map_err(|e| CoreError::Cert(format!("Invalid SNI: {e}")))?;
    let tls = timeout(Duration::from_secs(4), connector.connect(sni, tcp))
        .await
        .map_err(|_| CoreError::Timeout("LG TLS quá hạn".into()))??;
    let (ws, _) = tokio_tungstenite::client_async(url, tls)
        .await
        .map_err(|e| CoreError::Protocol(format!("LG WSS error: {e}")))?;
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
    let reg = build_register_payload(dev.auth_token.as_deref());
    ws.send(WsMsg::Text(reg))
        .await
        .map_err(|e| CoreError::Protocol(format!("LG register send failed: {e}")))?;

    let mut req_id = 1u32;
    let mut muted = false;
    let mut registered = false;

    loop {
        tokio::select! {
            incoming = ws.next() => {
                let Some(Ok(msg)) = incoming else { return Ok(false); };
                if let WsMsg::Text(txt) = msg {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if val.get("type").and_then(|v| v.as_str()) == Some("registered") {
                            if let Some(key) = val.pointer("/payload/client-key").and_then(|v| v.as_str()) {
                                let _ = store.set_auth_token(&dev.id, Some(key.to_string()));
                            }
                            registered = true;
                            let mut g = state.lock().await;
                            g.connected = true;
                            g.connecting = false;
                            g.last_error = None;
                            let _ = events.send(g.clone());
                        }
                    }
                } else if matches!(msg, WsMsg::Close(_)) {
                    return Ok(false);
                }
            }
            maybe_cmd = rx.recv() => {
                let Some(cmd) = maybe_cmd else { return Ok(true); };
                if !registered { continue; }
                req_id = req_id.wrapping_add(1);
                if let Some(json_str) = cmd_to_ssap(cmd, req_id, &mut muted) {
                    if ws.send(WsMsg::Text(json_str)).await.is_err() {
                        return Ok(false);
                    }
                }
            }
        }
    }
}

fn cmd_to_ssap(cmd: RemoteCmd, req_id: u32, muted: &mut bool) -> Option<String> {
    match cmd {
        RemoteCmd::Key {
            key_code,
            direction,
        } => {
            if direction == 2 {
                return None;
            }
            let (uri, payload) = match key_code {
                24 => ("ssap://audio/volumeUp", json!({})),
                25 => ("ssap://audio/volumeDown", json!({})),
                164 => {
                    *muted = !*muted;
                    ("ssap://audio/setMute", json!({ "mute": *muted }))
                }
                26 => ("ssap://system/turnOff", json!({})),
                178 => (
                    "ssap://system.launcher/launch",
                    json!({ "id": "com.webos.app.externalinput" }),
                ),
                other => {
                    let btn = map_lg_button(other)?;
                    (
                        "ssap://com.webos.service.networkinput/sendButton",
                        json!({ "name": btn }),
                    )
                }
            };
            Some(
                json!({
                    "id": format!("c_{req_id}"),
                    "type": "request",
                    "uri": uri,
                    "payload": payload
                })
                .to_string(),
            )
        }
        RemoteCmd::Text { text, .. } => {
            let nfc: String = text.nfc().collect();
            if nfc.is_empty() {
                return None;
            }
            Some(
                json!({
                    "id": format!("c_{req_id}"),
                    "type": "request",
                    "uri": "ssap://com.webos.service.ime/insertText",
                    "payload": { "text": nfc, "replace": 0 }
                })
                .to_string(),
            )
        }
        RemoteCmd::LaunchApp(link) => {
            let app_id = if link.contains("youtube") || link.contains("tizentube") {
                "youtube.leanback.v4"
            } else if link.contains("netflix") {
                "netflix"
            } else if link.contains("fpt") {
                "com.fptplay.lg"
            } else {
                return None;
            };
            Some(
                json!({
                    "id": format!("c_{req_id}"),
                    "type": "request",
                    "uri": "ssap://system.launcher/launch",
                    "payload": { "id": app_id }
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
    fn test_lg_register_and_ssap_commands() {
        let reg = build_register_payload(Some("abc-key"));
        assert!(reg.contains("\"client-key\":\"abc-key\""));
        let mut muted = false;
        let vol = cmd_to_ssap(
            RemoteCmd::Key {
                key_code: 24,
                direction: 3,
            },
            2,
            &mut muted,
        )
        .unwrap();
        assert!(vol.contains("ssap://audio/volumeUp"));
        let txt = cmd_to_ssap(
            RemoteCmd::Text {
                text: "Hoa\u{0300}ng".into(),
                mode: crate::remote::TextMode::Auto,
                submit: false,
            },
            3,
            &mut muted,
        )
        .unwrap();
        assert!(txt.contains("Hoàng"));
    }
}
