use futures_util::{SinkExt, StreamExt};
use justin_remote_core::cert::{
    ensure_ring_provider, extract_rsa_modulus_exponent, ClientIdentity,
};
use justin_remote_core::devices::{DeviceRecord, TvProtocol};
use justin_remote_core::proto::polo::{
    ConfigurationAck, Encoding, Options, OuterMessage, PairingRequestAck, SecretAck,
};
use justin_remote_core::proto::remote::{
    RemoteAppInfo, RemoteConfigure, RemoteDeviceInfo, RemoteImeKeyInject, RemoteImeShowRequest,
    RemoteMessage, RemotePingRequest, RemoteSetActive, RemoteSetVolumeLevel, RemoteStart,
    RemoteTextFieldStatus,
};
use justin_remote_core::proto::{
    encode_frame, FrameDecoder, ENCODING_HEX, FEATURE_MASK_ALL, STATUS_OK,
};
use justin_remote_core::web_hub::{serve_on_listener, HubContext};
use prost::Message;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message as WsClientMsg;

fn build_mock_tls_acceptor(id: &ClientIdentity) -> TlsAcceptor {
    ensure_ring_provider();
    let cert = CertificateDer::from(id.cert_der.clone());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(id.key_der.clone()));
    let cfg = ServerConfig::builder_with_provider(justin_remote_core::cert::ring_provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    TlsAcceptor::from(Arc::new(cfg))
}

#[tokio::test]
async fn test_mock_android_tv_v2_pairing_remote_ime_and_ws_e2e() {
    let server_id = ClientIdentity::generate().unwrap();
    let acceptor = build_mock_tls_acceptor(&server_id);
    let pair_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pair_port = pair_listener.local_addr().unwrap().port();
    let remote_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let remote_port = remote_listener.local_addr().unwrap().port();

    let tmp_dir = std::env::temp_dir().join(format!(
        "justin_remote_e2e_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let hub = Arc::new(HubContext::init(&tmp_dir, 0, false).unwrap());
    let client_cert_der = std::fs::read(tmp_dir.join("client_cert.der")).unwrap();

    // Compute exact expected PIN for this client+server cert pair
    let (cn, ce) = extract_rsa_modulus_exponent(&client_cert_der).unwrap();
    let (sn, se) = extract_rsa_modulus_exponent(&server_id.cert_der).unwrap();
    let suffix = [0x42u8, 0x99u8];
    let mut h = Sha256::new();
    h.update(&cn);
    h.update(&ce);
    h.update(&sn);
    h.update(&se);
    h.update(suffix);
    let expected_secret = h.finalize().to_vec();
    let pin = format!("{:02X}4299", expected_secret[0]);

    // 1. Spawn Mock Pairing Server (:6467)
    let pair_acc = acceptor.clone();
    let expected_secret_clone = expected_secret.clone();
    tokio::spawn(async move {
        let (tcp, _) = pair_listener.accept().await.unwrap();
        let mut tls = pair_acc.accept(tcp).await.unwrap();
        let mut dec = FrameDecoder::default();
        let mut buf = [0u8; 4096];

        // Read PairingRequest -> send Ack
        let req_bytes = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };
        let req = OuterMessage::decode(req_bytes.as_slice()).unwrap();
        assert_eq!(req.pairing_request.unwrap().service_name, "atvremote");
        let ack = OuterMessage {
            protocol_version: 2,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: Some(PairingRequestAck {
                server_name: Some("Mock TV".into()),
            }),
            options: None,
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        tls.write_all(&encode_frame(&ack)).await.unwrap();

        // Read Options -> send Options
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };
        let srv_opts = OuterMessage {
            protocol_version: 2,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: Some(Options {
                input_encodings: vec![],
                output_encodings: vec![Encoding {
                    encoding_type: ENCODING_HEX,
                    symbol_length: 6,
                }],
                preferred_role: None,
            }),
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        tls.write_all(&encode_frame(&srv_opts)).await.unwrap();

        // Read Configuration -> send ConfigurationAck
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };
        let cfg_ack = OuterMessage {
            protocol_version: 2,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: None,
            configuration: None,
            configuration_ack: Some(ConfigurationAck {}),
            secret: None,
            secret_ack: None,
        };
        tls.write_all(&encode_frame(&cfg_ack)).await.unwrap();

        // Read Secret -> verify SHA-256 -> send SecretAck
        let sec_bytes = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };
        let sec = OuterMessage::decode(sec_bytes.as_slice()).unwrap();
        assert_eq!(sec.secret.unwrap().secret, expected_secret_clone);
        let sec_ack = OuterMessage {
            protocol_version: 2,
            status: STATUS_OK,
            pairing_request: None,
            pairing_request_ack: None,
            options: None,
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: Some(SecretAck {
                secret: expected_secret_clone,
            }),
        };
        tls.write_all(&encode_frame(&sec_ack)).await.unwrap();
    });

    // 2. Spawn Mock Remote Server (:6466)
    let (obs_tx, mut obs_rx) = mpsc::channel::<RemoteMessage>(16);
    tokio::spawn(async move {
        let (tcp, _) = remote_listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        let mut dec = FrameDecoder::default();
        let mut buf = [0u8; 4096];

        let cfg = RemoteMessage {
            remote_configure: Some(RemoteConfigure {
                code1: 622,
                device_info: Some(RemoteDeviceInfo {
                    model: "MockTV".into(),
                    vendor: "TCL".into(),
                    unknown1: 1,
                    unknown2: "1".into(),
                    package_name: "tv".into(),
                    app_version: "11".into(),
                }),
            }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&cfg)).await.unwrap();

        // Expect client RemoteConfigure
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };

        let active = RemoteMessage {
            remote_set_active: Some(RemoteSetActive { active: 622 }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&active)).await.unwrap();

        // Expect client RemoteSetActive
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };

        // Send Ping + Start + VolumeLevel
        let ping = RemoteMessage {
            remote_ping_request: Some(RemotePingRequest { val1: 77, val2: 0 }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&ping)).await.unwrap();
        let vol = RemoteMessage {
            remote_set_volume_level: Some(RemoteSetVolumeLevel {
                volume_max: 100,
                volume_level: 38,
                volume_muted: false,
                ..Default::default()
            }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&vol)).await.unwrap();
        let start = RemoteMessage {
            remote_start: Some(RemoteStart { started: true }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&start)).await.unwrap();

        loop {
            while let Some(f) = dec.next_frame().unwrap() {
                let m = RemoteMessage::decode(f.as_slice()).unwrap();
                let _ = obs_tx.send(m).await;
            }
            let n = tls.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            dec.push(&buf[..n]);
        }
    });

    // 3. Start Web Hub on ephemeral port
    let web_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let web_port = web_listener.local_addr().unwrap().port();
    let hub_clone = hub.clone();
    tokio::spawn(async move {
        let _ = serve_on_listener(web_listener, hub_clone).await;
    });

    hub.store
        .upsert(DeviceRecord {
            id: "mock-tv".into(),
            name: "Mock TV".into(),
            host: "127.0.0.1".into(),
            protocol: TvProtocol::AndroidTv,
            remote_port,
            pair_port,
            companion_port: 18788,
            paired: false,
            auth_token: None,
            last_seen_ms: 0,
            custom_name: false,
            mac_address: None,
        })
        .unwrap();

    // 4. Pair with wrong PIN first, then correct PIN
    hub.pairing.start_pairing("mock-tv", "Test").await.unwrap();
    assert!(hub
        .pairing
        .finish_pairing("mock-tv", "000000")
        .await
        .is_err());
    hub.pairing.finish_pairing("mock-tv", &pin).await.unwrap();
    assert!(hub.store.get("mock-tv").unwrap().paired);

    // 5. Connect WebSocket client & send key + Vietnamese UTF-8 text + app launch
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{web_port}/ws"))
        .await
        .unwrap();

    ws.send(WsClientMsg::Text(
        r#"{"type":"select_device","deviceId":"mock-tv"}"#.into(),
    ))
    .await
    .unwrap();

    // Wait for volume push on WebSocket
    let mut got_volume = false;
    for _ in 0..8 {
        if let Some(Ok(WsClientMsg::Text(txt))) = ws.next().await {
            if txt.contains("\"volumeLevel\":38") {
                got_volume = true;
                break;
            }
        }
    }
    assert!(got_volume, "Expected RemoteSetVolumeLevel pushed over WS");

    ws.send(WsClientMsg::Text(
        r#"{"type":"key","deviceId":"mock-tv","code":"DPAD_UP","dir":"down"}"#.into(),
    ))
    .await
    .unwrap();
    ws.send(WsClientMsg::Text(
        r#"{"type":"key","deviceId":"mock-tv","code":"DPAD_UP","dir":"up"}"#.into(),
    ))
    .await
    .unwrap();
    ws.send(WsClientMsg::Text(
        r#"{"type":"text","deviceId":"mock-tv","value":"Tiếng Yêu Này, Anh Dịch Được Không?","mode":"ime"}"#.into(),
    ))
    .await
    .unwrap();
    ws.send(WsClientMsg::Text(
        r#"{"type":"launch_app","deviceId":"mock-tv","link":"market://launch?id=vn.justindo.tv"}"#
            .into(),
    ))
    .await
    .unwrap();

    let mut saw_pong = false;
    let mut saw_long_down = false;
    let mut saw_long_up = false;
    let mut saw_vn_text = false;
    let mut saw_launch = false;

    for _ in 0..10 {
        let Some(m) = tokio::time::timeout(std::time::Duration::from_secs(2), obs_rx.recv())
            .await
            .ok()
            .flatten()
        else {
            break;
        };
        if let Some(p) = m.remote_ping_response {
            if p.val1 == 77 {
                saw_pong = true;
            }
        }
        if let Some(k) = m.remote_key_inject {
            if k.key_code == 19 && k.direction == 1 {
                saw_long_down = true;
            }
            if k.key_code == 19 && k.direction == 2 {
                saw_long_up = true;
            }
        }
        if let Some(ime) = m.remote_ime_batch_edit {
            if let Some(ed) = ime.edit_info.first() {
                if let Some(tf) = &ed.text_field_status {
                    if tf.value == "Tiếng Yêu Này, Anh Dịch Được Không?" {
                        saw_vn_text = true;
                    }
                }
            }
        }
        if let Some(app) = m.remote_app_link_launch_request {
            if app.app_link == "market://launch?id=vn.justindo.tv" {
                saw_launch = true;
            }
        }
        if saw_pong && saw_long_down && saw_long_up && saw_vn_text && saw_launch {
            break;
        }
    }

    assert_eq!(FEATURE_MASK_ALL, 615);

    assert!(saw_pong, "Missing RemotePingResponse");
    assert!(
        saw_long_down && saw_long_up,
        "Missing START_LONG / END_LONG"
    );
    assert!(saw_vn_text, "Missing Vietnamese UTF-8 text");
    assert!(saw_launch, "Missing RemoteAppLinkLaunchRequest");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn test_patch_mac_and_wake_endpoint() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn http_req(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let b = body.unwrap_or("");
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).await.unwrap();
        let text = String::from_utf8_lossy(&resp).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(0);
        let body_out = text
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        (status, body_out)
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "justin_remote_wol_e2e_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let hub = Arc::new(HubContext::init(&tmp_dir, 0, false).unwrap());
    hub.store
        .upsert_discovered_with_proto(
            "wake-tv",
            "TCL Living",
            "127.0.0.1",
            6466,
            TvProtocol::AndroidTv,
        )
        .unwrap();

    let (port, handle) = justin_remote_core::web_hub::serve_on_loopback_ephemeral(hub.clone())
        .await
        .unwrap();

    // Invalid MAC rejected
    let (st_bad, _) = http_req(
        port,
        "PATCH",
        "/api/devices/wake-tv",
        Some(r#"{"mac_address":"bad"}"#),
    )
    .await;
    assert_eq!(st_bad, 400);

    // Valid MAC normalized & persisted
    let (st_ok, body_ok) = http_req(
        port,
        "PATCH",
        "/api/devices/wake-tv",
        Some(r#"{"mac_address":"aa-bb-cc-11-22-33"}"#),
    )
    .await;
    assert_eq!(st_ok, 200);
    assert!(body_ok.contains(r#""mac_address":"AA:BB:CC:11:22:33""#));

    // Rename keeps MAC intact
    let (st_ren, body_ren) = http_req(
        port,
        "PATCH",
        "/api/devices/wake-tv",
        Some(r#"{"name":"TV Phòng Ngủ"}"#),
    )
    .await;
    assert_eq!(st_ren, 200);
    assert!(body_ren.contains(r#""mac_address":"AA:BB:CC:11:22:33""#));
    assert!(body_ren.contains("TV Phòng Ngủ"));

    // Wake endpoint sends WoL
    let (st_wake, body_wake) = http_req(port, "POST", "/api/devices/wake-tv/wake", None).await;
    assert_eq!(st_wake, 200);
    assert!(body_wake.contains(r#""wolSent":true"#));

    handle.abort();
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn test_auto_text_mode_switches_between_keys_and_ime() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "justin_remote_ime_fallback_e2e_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let hub = Arc::new(HubContext::init(&tmp_dir, 0, false).unwrap());
    let server_id = ClientIdentity::load_or_create(&tmp_dir.join("tv_srv")).unwrap();
    let acceptor = build_mock_tls_acceptor(&server_id);

    let remote_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let remote_port = remote_listener.local_addr().unwrap().port();
    let (obs_tx, mut obs_rx) = mpsc::channel::<RemoteMessage>(128);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<RemoteMessage>(16);

    tokio::spawn(async move {
        let (tcp, _) = remote_listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        let mut dec = FrameDecoder::default();
        let mut buf = [0u8; 4096];

        let cfg = RemoteMessage {
            remote_configure: Some(RemoteConfigure {
                code1: 622,
                device_info: Some(RemoteDeviceInfo {
                    model: "Stremio TV".into(),
                    vendor: "Mock".into(),
                    unknown1: 1,
                    unknown2: "1".into(),
                    package_name: "tv".into(),
                    app_version: "1".into(),
                }),
            }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&cfg)).await.unwrap();
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };

        let active = RemoteMessage {
            remote_set_active: Some(RemoteSetActive { active: 622 }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&active)).await.unwrap();
        let _ = loop {
            if let Some(f) = dec.next_frame().unwrap() {
                break f;
            }
            let n = tls.read(&mut buf).await.unwrap();
            dec.push(&buf[..n]);
        };

        // Announce Stremio Origin is focused with NO text field open
        let app_msg = RemoteMessage {
            remote_ime_key_inject: Some(RemoteImeKeyInject {
                app_info: Some(RemoteAppInfo {
                    counter: 5,
                    label: "Stremio Origin".into(),
                    app_package: "app.stremioorigin.tv".into(),
                }),
                text_field_status: None,
            }),
            ..Default::default()
        };
        tls.write_all(&encode_frame(&app_msg)).await.unwrap();

        loop {
            while let Some(f) = dec.next_frame().unwrap() {
                let m = RemoteMessage::decode(f.as_slice()).unwrap();
                let _ = obs_tx.send(m).await;
            }
            tokio::select! {
                n_res = tls.read(&mut buf) => {
                    let n = n_res.unwrap();
                    if n == 0 { break; }
                    dec.push(&buf[..n]);
                }
                maybe_out = ctrl_rx.recv() => {
                    let Some(out) = maybe_out else { break; };
                    tls.write_all(&encode_frame(&out)).await.unwrap();
                    tls.flush().await.unwrap();
                }
            }
        }
    });

    let web_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let web_port = web_listener.local_addr().unwrap().port();
    let hub_clone = hub.clone();
    tokio::spawn(async move {
        let _ = serve_on_listener(web_listener, hub_clone).await;
    });

    hub.store
        .upsert(DeviceRecord {
            id: "stremio-tv".into(),
            name: "Stremio TV".into(),
            host: "127.0.0.1".into(),
            protocol: TvProtocol::AndroidTv,
            remote_port,
            pair_port: 0,
            companion_port: 18788,
            paired: true,
            auth_token: None,
            last_seen_ms: 0,
            custom_name: false,
            mac_address: None,
        })
        .unwrap();

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{web_port}/ws"))
        .await
        .unwrap();
    ws.send(WsClientMsg::Text(
        r#"{"type":"select_device","deviceId":"stremio-tv"}"#.into(),
    ))
    .await
    .unwrap();

    // Wait until current_app=app.stremioorigin.tv arrives on WS
    let mut saw_app = false;
    for _ in 0..8 {
        if let Some(Ok(WsClientMsg::Text(txt))) = ws.next().await {
            if txt.contains("app.stremioorigin.tv") {
                saw_app = true;
                break;
            }
        }
    }
    assert!(saw_app, "Expected app.stremioorigin.tv state");

    // 1. Send auto text with submit=true while ime_active=false on Stremio Origin
    ws.send(WsClientMsg::Text(
        r#"{"type":"text","deviceId":"stremio-tv","value":"Bác Sĩ","mode":"auto","submit":true}"#
            .into(),
    ))
    .await
    .unwrap();

    let mut short_keys = Vec::new();
    let mut saw_batch_while_closed = false;
    while let Ok(Some(m)) =
        tokio::time::timeout(std::time::Duration::from_millis(500), obs_rx.recv()).await
    {
        if m.remote_ime_batch_edit.is_some() {
            saw_batch_while_closed = true;
        }
        if let Some(k) = m.remote_key_inject {
            if k.direction == 3 {
                short_keys.push(k.key_code);
            }
        }
    }
    assert!(!saw_batch_while_closed, "Must NOT send IME batch when IME closed");
    // Expected folded "Bac Si": B=30, a=29, c=31, ' '=62, S=47, i=37 (no digits 7..=16, no ENTER 66)
    assert_eq!(short_keys, vec![30, 29, 31, 62, 47, 37]);

    // 2. Open IME field with counter_field=77
    ctrl_tx
        .send(RemoteMessage {
            remote_ime_show_request: Some(RemoteImeShowRequest {
                remote_text_field_status: Some(RemoteTextFieldStatus {
                    counter_field: 77,
                    value: String::new(),
                    start: 0,
                    end: 0,
                    int5: 1,
                    label: "Search".into(),
                }),
            }),
            ..Default::default()
        })
        .await
        .unwrap();

    let mut saw_ime_true = false;
    for _ in 0..8 {
        if let Some(Ok(WsClientMsg::Text(txt))) = ws.next().await {
            if txt.contains("\"imeActive\":true") {
                saw_ime_true = true;
                break;
            }
        }
    }
    assert!(saw_ime_true, "Expected imeActive:true");

    ws.send(WsClientMsg::Text(
        r#"{"type":"text","deviceId":"stremio-tv","value":"Tiếng Việt","mode":"auto"}"#.into(),
    ))
    .await
    .unwrap();

    let mut got_ime_counters = None;
    while let Ok(Some(m)) =
        tokio::time::timeout(std::time::Duration::from_millis(300), obs_rx.recv()).await
    {
        if let Some(b) = m.remote_ime_batch_edit {
            got_ime_counters = Some((b.ime_counter, b.field_counter));
            break;
        }
    }
    assert_eq!(got_ime_counters, Some((5, 77)));

    // 3. Close IME field (remote_text_field_status: None) -> Auto falls back to Keys
    ctrl_tx
        .send(RemoteMessage {
            remote_ime_show_request: Some(RemoteImeShowRequest {
                remote_text_field_status: None,
            }),
            ..Default::default()
        })
        .await
        .unwrap();

    let mut saw_ime_false = false;
    for _ in 0..8 {
        if let Some(Ok(WsClientMsg::Text(txt))) = ws.next().await {
            if txt.contains("\"imeActive\":false") {
                saw_ime_false = true;
                break;
            }
        }
    }
    assert!(saw_ime_false, "Expected imeActive:false after close");

    ws.send(WsClientMsg::Text(
        r#"{"type":"text","deviceId":"stremio-tv","value":"ab","mode":"auto"}"#.into(),
    ))
    .await
    .unwrap();

    let mut keys_after_close = Vec::new();
    while let Ok(Some(m)) =
        tokio::time::timeout(std::time::Duration::from_millis(300), obs_rx.recv()).await
    {
        if let Some(k) = m.remote_key_inject {
            if k.direction == 3 {
                keys_after_close.push(k.key_code);
            }
        }
    }
    assert_eq!(keys_after_close, vec![29, 30]);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
