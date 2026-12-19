use crate::devices::TvProtocol;
use crate::{CoreError, Result};
use serde_json::Value;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{sleep, timeout};

/// Normalizes a MAC address string to canonical `"AA:BB:CC:DD:EE:FF"`.
/// Rejects malformed strings, all-zeros, and broadcast addresses.
pub fn normalize_mac(raw: &str) -> Option<String> {
    let hex_only: String = raw
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.' | ' ' | '\t' | '\r' | '\n'))
        .collect();
    if hex_only.len() != 12 || !hex_only.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let upper = hex_only.to_ascii_uppercase();
    if upper == "000000000000" || upper == "FFFFFFFFFFFF" {
        return None;
    }
    Some(format!(
        "{}:{}:{}:{}:{}:{}",
        &upper[0..2],
        &upper[2..4],
        &upper[4..6],
        &upper[6..8],
        &upper[8..10],
        &upper[10..12]
    ))
}

pub fn parse_mac_bytes(mac: &str) -> Option<[u8; 6]> {
    let norm = normalize_mac(mac)?;
    let mut out = [0u8; 6];
    for (i, part) in norm.split(':').enumerate() {
        out[i] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(out)
}

/// Builds a standard 102-byte Wake-on-LAN Magic Packet (6x 0xFF + 16x MAC).
pub fn build_magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0xFFu8; 102];
    for i in 0..16 {
        let start = 6 + i * 6;
        pkt[start..start + 6].copy_from_slice(&mac);
    }
    pkt
}

/// Returns the /24 subnet broadcast IPv4 address for a non-loopback IPv4 host.
pub fn subnet_broadcast_v4(host: &str) -> Option<Ipv4Addr> {
    let ip: Ipv4Addr = host.trim().parse().ok()?;
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    let [a, b, c, _] = ip.octets();
    Some(Ipv4Addr::new(a, b, c, 255))
}

/// Sends a Wake-on-LAN Magic Packet (3 rounds, 80ms spacing) to global & subnet broadcast targets.
pub async fn send_magic_packet(mac_str: &str, host_hint: Option<&str>) -> Result<()> {
    let mac = parse_mac_bytes(mac_str)
        .ok_or_else(|| CoreError::Protocol("Địa chỉ MAC không hợp lệ".into()))?;
    let pkt = build_magic_packet(mac);
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    sock.set_broadcast(true)?;

    let mut targets: Vec<SocketAddr> = vec![
        SocketAddr::from((Ipv4Addr::BROADCAST, 9)),
        SocketAddr::from((Ipv4Addr::BROADCAST, 7)),
    ];
    if let Some(h) = host_hint {
        if let Some(sub_bcast) = subnet_broadcast_v4(h) {
            targets.push(SocketAddr::from((sub_bcast, 9)));
        }
        if let Ok(ip) = h.trim().parse::<Ipv4Addr>() {
            if !ip.is_unspecified() {
                targets.push(SocketAddr::from((ip, 9)));
            }
        }
    }

    let mut any_ok = false;
    for round in 0..3 {
        for addr in &targets {
            if sock.send_to(&pkt, addr).await.is_ok() {
                any_ok = true;
            }
        }
        if round < 2 {
            sleep(Duration::from_millis(80)).await;
        }
    }
    if any_ok {
        Ok(())
    } else {
        Err(CoreError::Protocol(
            "Không thể gửi gói Wake-on-LAN qua mạng cục bộ".into(),
        ))
    }
}

/// Extracts `device.wifiMac` (or top-level `wifiMac`/`mac`) from Samsung Tizen `/api/v2/` HTTP response.
pub fn extract_samsung_wifi_mac(http_response: &str) -> Option<String> {
    let body = http_response
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .or_else(|| http_response.split_once("\n\n").map(|(_, b)| b))
        .unwrap_or(http_response)
        .trim();
    let val: Value = serde_json::from_str(body).ok()?;
    let raw = val
        .get("device")
        .and_then(|d| d.get("wifiMac").or_else(|| d.get("mac")))
        .or_else(|| val.get("wifiMac"))
        .or_else(|| val.get("mac"))
        .and_then(|v| v.as_str())?;
    normalize_mac(raw)
}

/// Parses OS ARP table output (Windows `arp -a`, Linux `/proc/net/arp`, macOS `arp -n`)
/// and extracts the normalized MAC address matching `ip`.
pub fn parse_arp_output_for_ip(output: &str, ip: &str) -> Option<String> {
    let target = ip.trim();
    if target.is_empty() {
        return None;
    }
    let paren_target = format!("({target})");
    for line in output.lines() {
        let trimmed = line.trim();
        let has_ip = trimmed
            .split_whitespace()
            .any(|tok| tok == target || tok == paren_target);
        if !has_ip {
            continue;
        }
        for tok in trimmed.split_whitespace() {
            if let Some(mac) = parse_mac_token(tok) {
                return Some(mac);
            }
        }
    }
    None
}

fn parse_mac_token(token: &str) -> Option<String> {
    let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']'));
    let sep = if cleaned.contains(':') {
        ':'
    } else if cleaned.contains('-') {
        '-'
    } else {
        return None;
    };
    let parts: Vec<&str> = cleaned.split(sep).collect();
    if parts.len() != 6 {
        return None;
    }
    let mut normalized = String::with_capacity(12);
    for part in parts {
        if part.is_empty() || part.len() > 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        if part.len() == 1 {
            normalized.push('0');
        }
        normalized.push_str(part);
    }
    normalize_mac(&normalized)
}

/// Discovers the TV's MAC address via Samsung HTTP API (when applicable) and OS ARP table.
pub async fn discover_mac_for_host(host: &str, protocol: TvProtocol) -> Option<String> {
    let host_clean = host.trim();
    if host_clean.is_empty() || host_clean == "127.0.0.1" {
        return None;
    }
    if protocol == TvProtocol::SamsungTizen {
        if let Some(mac) = fetch_samsung_mac(host_clean).await {
            return Some(mac);
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        return lookup_os_arp_mac(host_clean).await;
    }
    #[cfg(target_os = "ios")]
    {
        None
    }
}

async fn fetch_samsung_mac(host: &str) -> Option<String> {
    let addr = format!("{host}:8001");
    let mut tcp = timeout(Duration::from_millis(1200), TcpStream::connect(&addr))
        .await
        .ok()?
        .ok()?;
    let req = format!("GET /api/v2/ HTTP/1.1\r\nHost: {host}:8001\r\nConnection: close\r\n\r\n");
    timeout(Duration::from_millis(1200), tcp.write_all(req.as_bytes()))
        .await
        .ok()?
        .ok()?;
    let mut buf = Vec::with_capacity(2048);
    let _ = timeout(Duration::from_millis(1200), tcp.read_to_end(&mut buf)).await;
    let text = String::from_utf8_lossy(&buf);
    extract_samsung_wifi_mac(&text)
}

#[cfg(not(target_os = "ios"))]
async fn lookup_os_arp_mac(host: &str) -> Option<String> {
    let ip = host.to_string();
    tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            let out = std::process::Command::new("arp")
                .args(["-a", &ip])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            parse_arp_output_for_ip(&text, &ip)
        }
        #[cfg(target_os = "linux")]
        {
            let text = std::fs::read_to_string("/proc/net/arp").ok()?;
            parse_arp_output_for_ip(&text, &ip)
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            let out = std::process::Command::new("arp")
                .args(["-n", &ip])
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            parse_arp_output_for_ip(&text, &ip)
        }
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_mac_valid_and_invalid() {
        assert_eq!(
            normalize_mac("aa-bb-cc-dd-ee-ff"),
            Some("AA:BB:CC:DD:EE:FF".into())
        );
        assert_eq!(
            normalize_mac("AA:bb:CC:11:22:33"),
            Some("AA:BB:CC:11:22:33".into())
        );
        assert_eq!(
            normalize_mac("aabb.ccdd.eeff"),
            Some("AA:BB:CC:DD:EE:FF".into())
        );
        assert_eq!(normalize_mac("00:00:00:00:00:00"), None);
        assert_eq!(normalize_mac("FF:FF:FF:FF:FF:FF"), None);
        assert_eq!(normalize_mac("invalid"), None);
        assert_eq!(normalize_mac("AA:BB:CC:DD:EE"), None);
    }

    #[test]
    fn test_build_magic_packet_layout() {
        let mac = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
        let pkt = build_magic_packet(mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        for i in 0..16 {
            let start = 6 + i * 6;
            assert_eq!(&pkt[start..start + 6], &mac);
        }
    }

    #[test]
    fn test_subnet_broadcast_v4() {
        assert_eq!(
            subnet_broadcast_v4("192.168.1.11"),
            Some(Ipv4Addr::new(192, 168, 1, 255))
        );
        assert_eq!(subnet_broadcast_v4("127.0.0.1"), None);
        assert_eq!(subnet_broadcast_v4("not-an-ip"), None);
    }

    #[test]
    fn test_extract_samsung_wifi_mac() {
        let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"device\":{\"name\":\"QLED\",\"wifiMac\":\"a4:30:7a:11:22:33\"}}";
        assert_eq!(
            extract_samsung_wifi_mac(resp),
            Some("A4:30:7A:11:22:33".into())
        );
        assert_eq!(extract_samsung_wifi_mac("HTTP/1.1 404 Not Found\r\n\r\n"), None);
    }

    #[test]
    fn test_parse_arp_output_windows_linux_macos() {
        let win = r#"
Interface: 192.168.1.10 --- 0x5
  Internet Address      Physical Address      Type
  192.168.1.18          d8-c4-97-ab-cd-ef     dynamic
  192.168.1.180         11-22-33-44-55-66     dynamic
"#;
        assert_eq!(
            parse_arp_output_for_ip(win, "192.168.1.18"),
            Some("D8:C4:97:AB:CD:EF".into())
        );

        let linux = "\
IP address       HW type     Flags       HW address            Mask     Device
192.168.1.11     0x1         0x2         aa:bb:cc:01:02:03     *        wlan0
";
        assert_eq!(
            parse_arp_output_for_ip(linux, "192.168.1.11"),
            Some("AA:BB:CC:01:02:03".into())
        );

        let macos = "? (192.168.1.11) at a:b:c:d:e:f on en0 ifscope [ethernet]\n";
        assert_eq!(
            parse_arp_output_for_ip(macos, "192.168.1.11"),
            Some("0A:0B:0C:0D:0E:0F".into())
        );
    }
}
