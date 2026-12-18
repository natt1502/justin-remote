use crate::devices::DeviceStore;
use std::net::{Ipv4Addr, UdpSocket};

pub fn local_lan_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
        _ => None,
    }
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
