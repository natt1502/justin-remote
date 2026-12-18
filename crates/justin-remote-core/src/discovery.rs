use crate::devices::{DeviceStore, TvProtocol};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
        _ => None,
    }
}

pub fn start_ssdp_scan(store: DeviceStore) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await else {
            return;
        };
        let _ = sock.set_broadcast(true);
        let msearch = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";
        let target: SocketAddr = ([239, 255, 255, 250], 1900).into();
        let _ = sock.send_to(msearch, target).await;

        let mut buf = [0u8; 2048];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while tokio::time::Instant::now() < deadline {
            let Ok(Ok((n, peer))) =
                tokio::time::timeout(Duration::from_millis(500), sock.recv_from(&mut buf)).await
            else {
                continue;
            };
            let ip = peer.ip().to_string();
            let resp = String::from_utf8_lossy(&buf[..n]);
            if let Some((proto, label, port)) = parse_ssdp_tv(&resp) {
                let id = format!("{}-{}", label.to_lowercase(), ip.replace('.', "-"));
                let _ = store.upsert_discovered_with_proto(&id, label, &ip, port, proto);
            }
        }
    });
}

pub fn parse_ssdp_tv(resp: &str) -> Option<(TvProtocol, &'static str, u16)> {
    let low = resp.to_ascii_lowercase();
    if low.contains("samsung") || low.contains("dial-multiscreen") && low.contains("tizen") {
        return Some((TvProtocol::SamsungTizen, "Samsung TV", 8002));
    }
    if low.contains("webos") || low.contains("lge") && low.contains("tv") {
        return Some((TvProtocol::LgWebos, "LG webOS TV", 3001));
    }
    None
}

#[cfg(feature = "mdns")]
pub fn start_mdns_discovery(store: DeviceStore) {
    use mdns_sd::{ServiceDaemon, ServiceEvent};

    std::thread::Builder::new()
        .name("justin-mdns".into())
        .spawn(move || {
            let Ok(mdns) = ServiceDaemon::new() else {
                return;
            };
            let Ok(receiver) = mdns.browse("_androidtvremote2._tcp.local.") else {
                return;
            };
            while let Ok(event) = receiver.recv() {
                if let ServiceEvent::ServiceResolved(info) = event {
                    let v4 = info
                        .get_addresses_v4()
                        .into_iter()
                        .find(|ip| !ip.is_loopback() && !ip.is_link_local());
                    let Some(ip) = v4 else {
                        continue;
                    };
                    let fullname = info.get_fullname();
                    let friendly = fullname
                        .split('.')
                        .next()
                        .unwrap_or("Android TV")
                        .trim()
                        .to_string();
                    let id = sanitize_id(&friendly, ip);
                    let port = if info.get_port() > 0 {
                        info.get_port()
                    } else {
                        6466
                    };
                    let _ = store.upsert_discovered(&id, &friendly, &ip.to_string(), port);
                }
            }
        })
        .ok();
}

#[cfg(not(feature = "mdns"))]
pub fn start_mdns_discovery(_store: DeviceStore) {}

#[cfg(feature = "mdns")]
fn sanitize_id(name: &str, ip: &Ipv4Addr) -> String {
    let slug: String = name
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() {
                Some(c.to_ascii_lowercase())
            } else if c == ' ' || c == '-' || c == '_' {
                Some('-')
            } else {
                None
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("tv-{}", ip.to_string().replace('.', "-"))
    } else {
        trimmed.to_string()
    }
}
