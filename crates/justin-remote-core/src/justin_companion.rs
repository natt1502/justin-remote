use crate::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct JustinPlayerStatus {
    pub active: bool,
    pub title: String,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub is_playing: bool,
    pub active_sub: Option<String>,
    pub ai_sub_active: bool,
    pub dub_enabled: bool,
    pub dub_voice: Option<String>,
}

pub async fn fetch_status(host: &str, port: u16) -> Option<JustinPlayerStatus> {
    let req = format!("GET /status HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    let body = send_http(host, port, req.as_bytes()).await.ok()?;
    serde_json::from_str::<JustinPlayerStatus>(&body).ok()
}

pub async fn send_command(
    host: &str,
    port: u16,
    payload: &serde_json::Value,
) -> Result<serde_json::Value> {
    let json_body = serde_json::to_string(payload)?;
    let req = format!(
        "POST /cmd HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        json_body.len(),
        json_body
    );
    let body = send_http(host, port, req.as_bytes()).await?;
    Ok(serde_json::from_str(&body).unwrap_or(serde_json::json!({"ok": true})))
}

async fn send_http(host: &str, port: u16, raw_req: &[u8]) -> Result<String> {
    let addr = format!("{host}:{port}");
    let mut tcp = timeout(Duration::from_millis(400), TcpStream::connect(&addr))
        .await
        .map_err(|_| CoreError::Timeout("Justin Companion offline".into()))??;
    timeout(Duration::from_millis(400), tcp.write_all(raw_req))
        .await
        .map_err(|_| CoreError::Timeout("Companion write timeout".into()))??;

    let mut resp = Vec::with_capacity(2048);
    let _ = timeout(Duration::from_millis(600), tcp.read_to_end(&mut resp)).await;
    let text = String::from_utf8_lossy(&resp);
    let Some((_, body)) = text.split_once("\r\n\r\n") else {
        return Err(CoreError::Protocol(
            "Invalid HTTP response from Companion".into(),
        ));
    };
    Ok(body.trim().to_string())
}
