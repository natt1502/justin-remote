use justin_remote_core::web_hub::{serve_on_loopback_ephemeral, HubContext};
use std::ffi::{c_char, CStr};
use std::path::Path;
use std::sync::{Arc, OnceLock};

struct IosHub {
    _rt: tokio::runtime::Runtime,
    port: u16,
}

static HUB: OnceLock<IosHub> = OnceLock::new();

/// Starts the local loopback Axum/AndroidTV Remote v2 hub for iOS.
///
/// # Safety
/// `data_dir` must be a valid NUL-terminated UTF-8 C string pointer.
#[no_mangle]
pub unsafe extern "C" fn jr_start_ios_hub(data_dir: *const c_char) -> u16 {
    if let Some(existing) = HUB.get() {
        return existing.port;
    }
    if data_dir.is_null() {
        return 0;
    }
    let Ok(dir_str) = CStr::from_ptr(data_dir).to_str() else {
        return 0;
    };
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    else {
        return 0;
    };
    let Ok(ctx) = HubContext::init(Path::new(dir_str), 0, false) else {
        return 0;
    };
    let Ok((port, _)) = rt.block_on(serve_on_loopback_ephemeral(Arc::new(ctx))) else {
        return 0;
    };
    let _ = HUB.set(IosHub { _rt: rt, port });
    HUB.get().map(|h| h.port).unwrap_or(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::io::{Read, Write};

    #[test]
    fn test_ios_hub_starts_on_loopback_ephemeral_port() {
        let dir = std::env::temp_dir().join(format!(
            "justin_ios_hub_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let c_dir = CString::new(dir.to_string_lossy().as_ref()).unwrap();
        let port = unsafe { jr_start_ios_hub(c_dir.as_ptr()) };
        assert!(port > 0);
        // Calling twice returns same port idempotently
        let port2 = unsafe { jr_start_ios_hub(c_dir.as_ptr()) };
        assert_eq!(port, port2);

        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(b"GET /api/devices HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).unwrap();
        let resp = String::from_utf8_lossy(&buf);
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
