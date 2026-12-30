use crate::cert::ClientIdentity;
use crate::devices::{DeviceRecord, DeviceStore, TvProtocol};
use crate::proto::remote::{
    RemoteAppLinkLaunchRequest, RemoteConfigure, RemoteDeviceInfo, RemoteEditInfo,
    RemoteImeBatchEdit, RemoteImeObject, RemoteKeyInject, RemoteMessage, RemotePingResponse,
    RemoteSetActive,
};
use crate::proto::{
    char_to_android_key, encode_frame, fold_vietnamese_ascii, FrameDecoder, FEATURE_MASK_ALL,
    KEYCODE_ENTER, KEYCODE_SHIFT_LEFT,
};
use crate::{lg_webos, samsung_tizen, wol, CoreError, Result};
use prost::Message;
use rustls::pki_types::ServerName;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, Mutex};
use tokio::time::{sleep, timeout};
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TvRemoteState {
    pub device_id: String,
    pub connected: bool,
    pub connecting: bool,
    pub is_on: Option<bool>,
    pub volume_level: Option<u32>,
    pub volume_max: Option<u32>,
    pub volume_muted: Option<bool>,
    pub current_app: Option<String>,
    pub ime_active: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WakeResult {
    pub wol_sent: bool,
    pub key_sent: bool,
    pub mac_address: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextMode {
    #[default]
    Auto,
    Ime,
    Keys,
}

#[derive(Debug, Clone)]
pub enum RemoteCmd {
    Key {
        key_code: i32,
        direction: i32,
    },
    Text {
        text: String,
        mode: TextMode,
        submit: bool,
    },
    LaunchApp(String),
    ReleaseAllHolds,
}

struct SessionHandle {
    tx: mpsc::Sender<RemoteCmd>,
    state: Arc<Mutex<TvRemoteState>>,
}

#[derive(Clone)]
pub struct RemoteManager {
    identity: ClientIdentity,
    store: DeviceStore,
    sessions: Arc<Mutex<HashMap<String, SessionHandle>>>,
    events: broadcast::Sender<TvRemoteState>,
}

impl RemoteManager {
    pub fn new(identity: ClientIdentity, store: DeviceStore) -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            identity,
            store,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TvRemoteState> {
        self.events.subscribe()
    }

    pub async fn ensure_connected(&self, device_id: &str) -> Result<TvRemoteState> {
        let dev = self
            .store
            .get(device_id)
            .ok_or_else(|| CoreError::NotFound(device_id.to_string()))?;

        let mut guard = self.sessions.lock().await;
        if let Some(existing) = guard.get(device_id) {
            return Ok(existing.state.lock().await.clone());
        }

        let init_state = TvRemoteState {
            device_id: dev.id.clone(),
            connecting: dev.paired || dev.protocol != TvProtocol::AndroidTv,
            ..Default::default()
        };
        let state = Arc::new(Mutex::new(init_state.clone()));
        let (tx, rx) = mpsc::channel(64);
        guard.insert(
            dev.id.clone(),
            SessionHandle {
                tx,
                state: state.clone(),
            },
        );
        drop(guard);

        let identity = self.identity.clone();
        let store = self.store.clone();
        let events = self.events.clone();
        tokio::spawn(async move {
            run_remote_loop(dev, identity, store, state, events, rx).await;
        });

        Ok(init_state)
    }

    pub async fn reconnect_device(&self, device_id: &str) {
        self.disconnect(device_id).await;
        let _ = self.ensure_connected(device_id).await;
    }

    pub async fn get_state(&self, device_id: &str) -> TvRemoteState {
        let guard = self.sessions.lock().await;
        if let Some(h) = guard.get(device_id) {
            return h.state.lock().await.clone();
        }
        TvRemoteState {
            device_id: device_id.to_string(),
            ..Default::default()
        }
    }

    pub async fn send_cmd(&self, device_id: &str, cmd: RemoteCmd) -> Result<()> {
        let _ = self.ensure_connected(device_id).await?;
        let tx = {
            let guard = self.sessions.lock().await;
            guard
                .get(device_id)
                .map(|h| h.tx.clone())
                .ok_or_else(|| CoreError::NotFound(device_id.to_string()))?
        };
        tx.send(cmd)
            .await
            .map_err(|_| CoreError::Protocol("Phiên điều khiển đã đóng".into()))
    }

    pub async fn disconnect(&self, device_id: &str) {
        if let Some(h) = self.sessions.lock().await.remove(device_id) {
            let _ = h.tx.try_send(RemoteCmd::ReleaseAllHolds);
        }
    }

    pub async fn wake_device(&self, device_id: &str, wake_only: bool) -> Result<WakeResult> {
        let dev = self
            .store
            .get(device_id)
            .ok_or_else(|| CoreError::NotFound(device_id.to_string()))?;
        let st = self.get_state(device_id).await;
        if st.connected {
            if wake_only {
                let mut wol_sent = false;
                if let Some(mac) = dev.mac_address.as_deref() {
                    wol_sent = wol::send_magic_packet(mac, Some(&dev.host)).await.is_ok();
                }
                let key_sent = if dev.protocol == TvProtocol::AndroidTv {
                    self.send_cmd(
                        device_id,
                        RemoteCmd::Key {
                            key_code: 224,
                            direction: 3,
                        },
                    )
                    .await
                    .is_ok()
                } else {
                    false
                };
                return Ok(WakeResult {
                    wol_sent,
                    key_sent,
                    mac_address: dev.mac_address,
                    message: format!("Đã gửi lệnh đánh thức tới {}", dev.name),
                });
            } else {
                let key_sent = self
                    .send_cmd(
                        device_id,
                        RemoteCmd::Key {
                            key_code: 26,
                            direction: 3,
                        },
                    )
                    .await
                    .is_ok();
                return Ok(WakeResult {
                    wol_sent: false,
                    key_sent,
                    mac_address: dev.mac_address,
                    message: format!("Đã gửi lệnh Nguồn tới {}", dev.name),
                });
            }
        }

        let mut wol_sent = false;
        if let Some(mac) = dev.mac_address.as_deref() {
            wol_sent = wol::send_magic_packet(mac, Some(&dev.host)).await.is_ok();
        }
        self.reconnect_device(device_id).await;

        if wol_sent && dev.protocol == TvProtocol::AndroidTv {
            let mgr = self.clone();
            let id = dev.id.clone();
            tokio::spawn(async move {
                for _ in 0..20 {
                    sleep(Duration::from_millis(400)).await;
                    if mgr.get_state(&id).await.connected {
                        let _ = mgr
                            .send_cmd(
                                &id,
                                RemoteCmd::Key {
                                    key_code: 224,
                                    direction: 3,
                                },
                            )
                            .await;
                        break;
                    }
                }
            });
        }

        let message = if wol_sent {
            format!("Đã gửi tín hiệu bật nguồn (WoL) tới {}…", dev.name)
        } else if dev.mac_address.is_none() {
            "TV đang tắt — hãy nhập địa chỉ MAC trong mục Thiết bị (+) để bật nguồn qua mạng (WoL)".into()
        } else {
            format!("Không gửi được gói Wake-on-LAN tới {}", dev.name)
        };
        Ok(WakeResult {
            wol_sent,
            key_sent: false,
            mac_address: dev.mac_address,
            message,
        })
    }
}

async fn run_remote_loop(
    initial_dev: DeviceRecord,
    identity: ClientIdentity,
    store: DeviceStore,
    state: Arc<Mutex<TvRemoteState>>,
    events: broadcast::Sender<TvRemoteState>,
    mut rx: mpsc::Receiver<RemoteCmd>,
) {
    let mut backoff_ms = 500u64;
    let mut last_mac_probe: Option<(String, tokio::time::Instant)> = None;
    while let Some(dev) = store.get(&initial_dev.id) {
        if dev.mac_address.is_none() && dev.host != "127.0.0.1" {
            let should_probe = match &last_mac_probe {
                Some((h, at)) => h != &dev.host || at.elapsed() > Duration::from_secs(60),
                None => true,
            };
            if should_probe {
                last_mac_probe = Some((dev.host.clone(), tokio::time::Instant::now()));
                let store_c = store.clone();
                let dev_id = dev.id.clone();
                let host = dev.host.clone();
                let proto = dev.protocol;
                tokio::spawn(async move {
                    sleep(Duration::from_millis(1500)).await;
                    if let Some(mac) = wol::discover_mac_for_host(&host, proto).await {
                        let _ = store_c.set_mac_if_empty(&dev_id, &mac);
                    }
                });
            }
        }
        if dev.protocol == TvProtocol::AndroidTv && !dev.paired {
            update_state(&state, &events, |s| {
                s.connected = false;
                s.connecting = false;
                s.last_error = Some("TV chưa ghép đôi".into());
            })
            .await;
            tokio::select! {
                cmd = rx.recv() => {
                    if cmd.is_none() { break; }
                }
                _ = sleep(Duration::from_millis(1000)) => {}
            }
            continue;
        }

        update_state(&state, &events, |s| {
            s.connecting = true;
            s.last_error = None;
        })
        .await;

        let res = match dev.protocol {
            TvProtocol::AndroidTv => {
                connect_and_serve(&dev, &identity, &state, &events, &mut rx).await
            }
            TvProtocol::SamsungTizen => {
                samsung_tizen::run_session(&dev, &identity, &store, &state, &events, &mut rx).await
            }
            TvProtocol::LgWebos => {
                lg_webos::run_session(&dev, &identity, &store, &state, &events, &mut rx).await
            }
        };

        match res {
            Ok(should_stop) => {
                if should_stop {
                    break;
                }
                update_state(&state, &events, |s| {
                    s.connected = false;
                    s.connecting = false;
                })
                .await;
                backoff_ms = 500;
            }
            Err(err) => {
                let msg = err.to_string();
                update_state(&state, &events, |s| {
                    s.connected = false;
                    s.connecting = false;
                    s.last_error = Some(msg);
                })
                .await;
            }
        }

        tokio::select! {
            cmd = rx.recv() => {
                if cmd.is_none() { break; }
            }
            _ = sleep(Duration::from_millis(backoff_ms)) => {}
        }
        backoff_ms = (backoff_ms * 2).min(5000);
    }
}

async fn connect_and_serve(
    dev: &DeviceRecord,
    identity: &ClientIdentity,
    state: &Arc<Mutex<TvRemoteState>>,
    events: &broadcast::Sender<TvRemoteState>,
    rx: &mut mpsc::Receiver<RemoteCmd>,
) -> Result<bool> {
    let (tls_cfg, _) = identity.to_rustls_config()?;
    let connector = TlsConnector::from(Arc::new(tls_cfg));
    let addr = format!("{}:{}", dev.host, dev.remote_port);
    let tcp = timeout(Duration::from_secs(4), TcpStream::connect(&addr))
        .await
        .map_err(|_| CoreError::Timeout(format!("Kết nối tới {addr} quá hạn")))??;
    let _ = tcp.set_nodelay(true);

    let server_name = ServerName::try_from("androidtvremote2.local".to_string())
        .map_err(|e| CoreError::Cert(format!("Invalid SNI: {e}")))?;
    let mut tls = timeout(Duration::from_secs(4), connector.connect(server_name, tcp))
        .await
        .map_err(|_| CoreError::Timeout("TLS handshake quá hạn".into()))??;

    let mut decoder = FrameDecoder::default();
    let mut read_buf = [0u8; 4096];
    let mut active_hold_key: Option<i32> = None;
    let mut ctx = ServerSessionCtx {
        active_features: FEATURE_MASK_ALL,
        configured: false,
        ime_counter: 0,
        field_counter: 0,
        has_ime_counter: false,
        has_field_counter: false,
        ime_active: false,
        current_app: None,
        state,
        events,
    };

    loop {
        while let Some(frame) = decoder.next_frame()? {
            let msg = RemoteMessage::decode(frame.as_slice())?;
            handle_server_message(&mut tls, msg, &mut ctx).await?;
        }

        tokio::select! {
            read_res = tls.read(&mut read_buf) => {
                let n = read_res?;
                if n == 0 {
                    return Ok(false);
                }
                decoder.push(&read_buf[..n]);
            }
            maybe_cmd = rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    if let Some(kc) = active_hold_key.take() {
                        let _ = send_remote_cmd(&mut tls, RemoteCmd::Key { key_code: kc, direction: 2 }, &ctx).await;
                    }
                    return Ok(true);
                };
                if !ctx.configured {
                    continue;
                }
                match cmd {
                    RemoteCmd::ReleaseAllHolds => {
                        if let Some(kc) = active_hold_key.take() {
                            send_remote_cmd(&mut tls, RemoteCmd::Key { key_code: kc, direction: 2 }, &ctx).await?;
                        }
                    }
                    RemoteCmd::Key { key_code, direction: 1 } => {
                        active_hold_key = Some(key_code);
                        send_remote_cmd(&mut tls, RemoteCmd::Key { key_code, direction: 1 }, &ctx).await?;
                    }
                    RemoteCmd::Key { key_code, direction: 2 } => {
                        if active_hold_key == Some(key_code) {
                            active_hold_key = None;
                        }
                        send_remote_cmd(&mut tls, RemoteCmd::Key { key_code, direction: 2 }, &ctx).await?;
                    }
                    other => {
                        send_remote_cmd(&mut tls, other, &ctx).await?;
                    }
                }
            }
        }
    }
}

struct ServerSessionCtx<'a> {
    active_features: i32,
    configured: bool,
    ime_counter: i32,
    field_counter: i32,
    has_ime_counter: bool,
    has_field_counter: bool,
    ime_active: bool,
    current_app: Option<String>,
    state: &'a Arc<Mutex<TvRemoteState>>,
    events: &'a broadcast::Sender<TvRemoteState>,
}

async fn handle_server_message(
    tls: &mut TlsStream<TcpStream>,
    msg: RemoteMessage,
    ctx: &mut ServerSessionCtx<'_>,
) -> Result<()> {
    let active_features = &mut ctx.active_features;
    let configured = &mut ctx.configured;
    let ime_counter = &mut ctx.ime_counter;
    let field_counter = &mut ctx.field_counter;
    let has_ime_counter = &mut ctx.has_ime_counter;
    let has_field_counter = &mut ctx.has_field_counter;
    let ime_active = &mut ctx.ime_active;
    let current_app = &mut ctx.current_app;
    let state = ctx.state;
    let events = ctx.events;
    if let Some(cfg) = msg.remote_configure {
        let supported = if cfg.code1 != 0 {
            cfg.code1
        } else {
            FEATURE_MASK_ALL
        };
        *active_features = FEATURE_MASK_ALL & supported;
        if *active_features == 0 {
            *active_features = FEATURE_MASK_ALL;
        }
        let reply = RemoteMessage {
            remote_configure: Some(RemoteConfigure {
                code1: *active_features,
                device_info: Some(RemoteDeviceInfo {
                    model: "Justin Remote".into(),
                    vendor: "Justin".into(),
                    unknown1: 1,
                    unknown2: "1".into(),
                    package_name: "atvremote".into(),
                    app_version: "1.3.2".into(),
                }),
            }),
            ..Default::default()
        };
        send_remote(tls, &reply).await?;
    } else if msg.remote_set_active.is_some() {
        let reply = RemoteMessage {
            remote_set_active: Some(RemoteSetActive {
                active: *active_features,
            }),
            ..Default::default()
        };
        send_remote(tls, &reply).await?;
        *configured = true;
        update_state(state, events, |s| {
            s.connected = true;
            s.connecting = false;
            s.last_error = None;
        })
        .await;
    } else if let Some(ping) = msg.remote_ping_request {
        let pong = RemoteMessage {
            remote_ping_response: Some(RemotePingResponse { val1: ping.val1 }),
            ..Default::default()
        };
        send_remote(tls, &pong).await?;
    } else if let Some(start) = msg.remote_start {
        update_state(state, events, |s| {
            s.is_on = Some(start.started);
        })
        .await;
    } else if let Some(vol) = msg.remote_set_volume_level {
        update_state(state, events, |s| {
            s.volume_level = Some(vol.volume_level);
            s.volume_max = Some(vol.volume_max);
            s.volume_muted = Some(vol.volume_muted);
        })
        .await;
    } else if let Some(inject) = msg.remote_ime_key_inject {
        let mut app_changed = false;
        if let Some(app) = inject.app_info {
            if app.counter != 0 {
                *ime_counter = app.counter;
                *has_ime_counter = true;
            }
            if !app.app_package.is_empty() {
                if current_app.as_deref() != Some(app.app_package.as_str()) {
                    app_changed = true;
                }
                *current_app = Some(app.app_package);
            }
        }
        if let Some(tf) = inject.text_field_status {
            *field_counter = tf.counter_field;
            *has_field_counter = tf.counter_field != 0;
            *ime_active = true;
        } else if app_changed {
            *ime_active = false;
        }
        let next_app = current_app.clone();
        let next_ime = *ime_active;
        update_state(state, events, |s| {
            s.current_app = next_app;
            s.ime_active = next_ime;
        })
        .await;
    } else if let Some(show) = msg.remote_ime_show_request {
        if let Some(tf) = show.remote_text_field_status {
            *field_counter = tf.counter_field;
            *has_field_counter = true;
            *ime_active = true;
        } else {
            *ime_active = false;
        }
        let next_ime = *ime_active;
        update_state(state, events, |s| {
            s.ime_active = next_ime;
        })
        .await;
    } else if let Some(batch) = msg.remote_ime_batch_edit {
        if !*has_ime_counter && batch.ime_counter != 0 {
            *ime_counter = batch.ime_counter;
        }
        if !*has_field_counter && batch.field_counter != 0 {
            *field_counter = batch.field_counter;
        }
    }
    Ok(())
}

async fn send_text_as_keystrokes(tls: &mut TlsStream<TcpStream>, text: &str) -> Result<()> {
    let folded = fold_vietnamese_ascii(text);
    for ch in folded.chars() {
        let Some((key_code, needs_shift)) = char_to_android_key(ch) else {
            continue;
        };
        if needs_shift {
            let shift_down = RemoteMessage {
                remote_key_inject: Some(RemoteKeyInject {
                    key_code: KEYCODE_SHIFT_LEFT,
                    direction: 1,
                }),
                ..Default::default()
            };
            send_remote(tls, &shift_down).await?;
            sleep(Duration::from_millis(10)).await;
        }
        let key_tap = RemoteMessage {
            remote_key_inject: Some(RemoteKeyInject {
                key_code,
                direction: 3,
            }),
            ..Default::default()
        };
        send_remote(tls, &key_tap).await?;
        if needs_shift {
            sleep(Duration::from_millis(10)).await;
            let shift_up = RemoteMessage {
                remote_key_inject: Some(RemoteKeyInject {
                    key_code: KEYCODE_SHIFT_LEFT,
                    direction: 2,
                }),
                ..Default::default()
            };
            send_remote(tls, &shift_up).await?;
        }
        sleep(Duration::from_millis(25)).await;
    }
    Ok(())
}

async fn send_remote_cmd(
    tls: &mut TlsStream<TcpStream>,
    cmd: RemoteCmd,
    ctx: &ServerSessionCtx<'_>,
) -> Result<()> {
    match cmd {
        RemoteCmd::Key {
            key_code,
            direction,
        } => {
            let msg = RemoteMessage {
                remote_key_inject: Some(RemoteKeyInject {
                    key_code,
                    direction,
                }),
                ..Default::default()
            };
            send_remote(tls, &msg).await
        }
        RemoteCmd::Text { text, mode, submit } => {
            let nfc: String = text.nfc().collect();
            if nfc.is_empty() {
                return Ok(());
            }
            let use_keys = match mode {
                TextMode::Keys => true,
                TextMode::Ime => false,
                TextMode::Auto => !ctx.ime_active,
            };
            if use_keys {
                send_text_as_keystrokes(tls, &nfc).await?;
            } else {
                let utf16_len = nfc.encode_utf16().count() as i32;
                let msg = RemoteMessage {
                    remote_ime_batch_edit: Some(RemoteImeBatchEdit {
                        ime_counter: ctx.ime_counter,
                        field_counter: ctx.field_counter,
                        edit_info: vec![RemoteEditInfo {
                            insert: 1,
                            text_field_status: Some(RemoteImeObject {
                                start: utf16_len,
                                end: utf16_len,
                                value: nfc,
                            }),
                        }],
                    }),
                    ..Default::default()
                };
                send_remote(tls, &msg).await?;
            }
            if submit {
                let is_stremio_origin_custom_kb =
                    !ctx.ime_active && ctx.current_app.as_deref() == Some("app.stremioorigin.tv");
                if !is_stremio_origin_custom_kb {
                    sleep(Duration::from_millis(80)).await;
                    let enter = RemoteMessage {
                        remote_key_inject: Some(RemoteKeyInject {
                            key_code: KEYCODE_ENTER,
                            direction: 3,
                        }),
                        ..Default::default()
                    };
                    send_remote(tls, &enter).await?;
                }
            }
            Ok(())
        }
        RemoteCmd::LaunchApp(app_link) => {
            let msg = RemoteMessage {
                remote_app_link_launch_request: Some(RemoteAppLinkLaunchRequest { app_link }),
                ..Default::default()
            };
            send_remote(tls, &msg).await
        }
        RemoteCmd::ReleaseAllHolds => Ok(()),
    }
}

async fn send_remote(tls: &mut TlsStream<TcpStream>, msg: &RemoteMessage) -> Result<()> {
    let bytes = encode_frame(msg);
    tls.write_all(&bytes).await?;
    tls.flush().await?;
    Ok(())
}

async fn update_state(
    state: &Arc<Mutex<TvRemoteState>>,
    events: &broadcast::Sender<TvRemoteState>,
    f: impl FnOnce(&mut TvRemoteState),
) {
    let snapshot = {
        let mut guard = state.lock().await;
        f(&mut guard);
        guard.clone()
    };
    let _ = events.send(snapshot);
}
