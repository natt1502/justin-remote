use crate::cert::ClientIdentity;
use crate::devices::{DeviceRecord, DeviceStore, TvProtocol};
use crate::discovery::{local_lan_ipv4, start_mdns_discovery, start_ssdp_scan};
use crate::justin_companion;
use crate::pairing::PairingManager;
use crate::proto::{direction_from_str, keycode_from_name};
use crate::remote::{RemoteCmd, RemoteManager, TextMode};
use crate::Result;
use axum::extract::ws::{Message as WsMsg, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path as AxumPath, State};
use axum::http::{header, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use tokio::net::TcpListener;

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const MANIFEST_JSON: &str = include_str!("../web/manifest.webmanifest");
const ICON_SVG: &str = include_str!("../web/icon.svg");

#[derive(Clone)]
pub struct HubContext {
    pub store: DeviceStore,
    pub pairing: PairingManager,
    pub remote: RemoteManager,
    pub port: u16,
}

impl HubContext {
    pub fn init(data_dir: &Path, port: u16, seed_local_tv: bool) -> Result<Self> {
        let identity = ClientIdentity::load_or_create(data_dir)?;
        let store = DeviceStore::load_or_init(data_dir)?;
        if seed_local_tv && store.get("local-tv").is_none() {
            let _ = store.upsert(DeviceRecord {
                id: "local-tv".into(),
                name: "TV hiện tại".into(),
                host: "127.0.0.1".into(),
                protocol: TvProtocol::AndroidTv,
                remote_port: 6466,
                pair_port: 6467,
                companion_port: 8788,
                paired: false,
                auth_token: None,
                last_seen_ms: 0,
                custom_name: false,
                mac_address: None,
            });
        }
        start_mdns_discovery(store.clone());
        start_ssdp_scan(store.clone());
        let pairing = PairingManager::new(identity.clone(), store.clone());
        let remote = RemoteManager::new(identity, store.clone());
        Ok(Self {
            store,
            pairing,
            remote,
            port,
        })
    }

    pub fn hub_url(&self) -> String {
        match local_lan_ipv4() {
            Some(ip) => format!("http://{ip}:{}", self.port),
            None => format!("http://127.0.0.1:{}", self.port),
        }
    }
}

pub fn qr_matrix(url: &str) -> Vec<String> {
    let Ok(code) = QrCode::new(url.as_bytes()) else {
        return Vec::new();
    };
    let width = code.width();
    let colors = code.to_colors();
    let mut rows = Vec::with_capacity(width);
    for y in 0..width {
        let mut row = String::with_capacity(width);
        for x in 0..width {
            row.push(if colors[y * width + x] == qrcode::Color::Dark {
                '1'
            } else {
                '0'
            });
        }
        rows.push(row);
    }
    rows
}

pub fn is_private_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return mapped.is_loopback() || mapped.is_private() || mapped.is_link_local();
            }
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

async fn lan_guard(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if !is_private_lan_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "LAN access only").into_response();
    }
    next.run(req).await
}

pub fn build_router(ctx: Arc<HubContext>) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async {
                (
                    [
                        (header::CACHE_CONTROL, "no-cache"),
                        (header::ETAG, "\"jr-v120\""),
                    ],
                    Html(INDEX_HTML),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "text/css; charset=utf-8"),
                        (header::CACHE_CONTROL, "no-cache"),
                        (header::ETAG, "\"jr-v120\""),
                    ],
                    APP_CSS,
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [
                        (
                            header::CONTENT_TYPE,
                            "application/javascript; charset=utf-8",
                        ),
                        (header::CACHE_CONTROL, "no-cache"),
                        (header::ETAG, "\"jr-v120\""),
                    ],
                    APP_JS,
                )
            }),
        )
        .route(
            "/manifest.webmanifest",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/manifest+json; charset=utf-8",
                    )],
                    MANIFEST_JSON,
                )
            }),
        )
        .route(
            "/icon.svg",
            get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml")], ICON_SVG) }),
        )
        .route("/qr.svg", get(get_qr_svg))
        .route("/api/devices", get(api_list_devices))
        .route("/api/devices/add", post(api_add_device))
        .route("/api/devices/discovered", post(api_discovered_device))
        .route("/api/devices/scan", post(api_scan_devices))
        .route(
            "/api/devices/:id",
            delete(api_delete_device).patch(api_rename_device),
        )
        .route("/api/devices/:id/wake", post(api_wake_device))
        .route("/api/devices/:id/pair/start", post(api_pair_start))
        .route("/api/devices/:id/pair/finish", post(api_pair_finish))
        .route("/api/justin/:id/status", get(api_justin_status))
        .route("/api/justin/:id/cmd", post(api_justin_cmd))
        .route("/ws", get(ws_handler))
        .layer(middleware::from_fn(lan_guard))
        .with_state(ctx)
}

pub async fn serve(ctx: Arc<HubContext>) -> Result<()> {
    let addr = SocketAddr::from(([0, 0, 0, 0], ctx.port));
    let listener = TcpListener::bind(addr).await?;
    serve_on_listener(listener, ctx).await
}

pub async fn serve_on_listener(listener: TcpListener, ctx: Arc<HubContext>) -> Result<()> {
    let app = build_router(ctx);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

pub async fn serve_on_loopback_ephemeral(
    ctx: Arc<HubContext>,
) -> Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let handle = tokio::spawn(async move {
        let _ = serve_on_listener(listener, ctx).await;
    });
    Ok((port, handle))
}

async fn get_qr_svg(State(ctx): State<Arc<HubContext>>) -> impl IntoResponse {
    let url = ctx.hub_url();
    let svg_str = QrCode::new(url.as_bytes())
        .map(|c| c.render::<svg::Color>().min_dimensions(240, 240).build())
        .unwrap_or_default();
    ([(header::CONTENT_TYPE, "image/svg+xml")], svg_str)
}

async fn api_list_devices(State(ctx): State<Arc<HubContext>>) -> Json<Vec<DeviceRecord>> {
    Json(ctx.store.list())
}

#[derive(Deserialize)]
struct AddDeviceBody {
    name: String,
    host: String,
    protocol: Option<TvProtocol>,
    remote_port: Option<u16>,
    pair_port: Option<u16>,
    companion_port: Option<u16>,
    mac_address: Option<String>,
}

async fn api_add_device(
    State(ctx): State<Arc<HubContext>>,
    Json(body): Json<AddDeviceBody>,
) -> impl IntoResponse {
    let mac_address = match body
        .mac_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match crate::wol::normalize_mac(raw) {
            Some(norm) => Some(norm),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "Địa chỉ MAC không hợp lệ (VD: AA:BB:CC:DD:EE:FF)"})),
                )
                    .into_response();
            }
        },
        None => None,
    };
    let host = body.host.trim().to_string();
    let raw_name = body.name.trim();
    let name = if raw_name.is_empty() {
        host.clone()
    } else {
        raw_name.to_string()
    };
    let custom_name = !raw_name.is_empty() && raw_name != host;
    let protocol = body.protocol.unwrap_or(TvProtocol::AndroidTv);
    let default_port = match protocol {
        TvProtocol::AndroidTv => 6466,
        TvProtocol::SamsungTizen => 8002,
        TvProtocol::LgWebos => 3001,
    };
    let id = format!("manual-{}", host.replace(['.', ':'], "-"));
    match ctx.store.upsert(DeviceRecord {
        id: id.clone(),
        name,
        host,
        protocol,
        remote_port: body.remote_port.unwrap_or(default_port),
        pair_port: body.pair_port.unwrap_or(6467),
        companion_port: body.companion_port.unwrap_or(8788),
        paired: false,
        auth_token: None,
        last_seen_ms: 0,
        custom_name,
        mac_address,
    }) {
        Ok(rec) => {
            if protocol != TvProtocol::AndroidTv {
                let _ = ctx.remote.ensure_connected(&id).await;
            }
            (StatusCode::OK, Json(serde_json::json!(rec))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct DiscoveredDeviceBody {
    id: String,
    name: String,
    host: String,
    protocol: Option<TvProtocol>,
    remote_port: Option<u16>,
}

async fn api_discovered_device(
    State(ctx): State<Arc<HubContext>>,
    Json(body): Json<DiscoveredDeviceBody>,
) -> impl IntoResponse {
    let protocol = body.protocol.unwrap_or(TvProtocol::AndroidTv);
    let default_port = match protocol {
        TvProtocol::AndroidTv => 6466,
        TvProtocol::SamsungTizen => 8002,
        TvProtocol::LgWebos => 3001,
    };
    match ctx.store.upsert_discovered_with_proto(
        &body.id,
        &body.name,
        body.host.trim(),
        body.remote_port.unwrap_or(default_port),
        protocol,
    ) {
        Ok(changed_id) => {
            if let Some(matched_id) = changed_id {
                ctx.remote.reconnect_device(&matched_id).await;
            }
            (StatusCode::OK, Json(serde_json::json!({"ok": true}))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

async fn api_scan_devices(State(ctx): State<Arc<HubContext>>) -> impl IntoResponse {
    start_mdns_discovery(ctx.store.clone());
    start_ssdp_scan(ctx.store.clone());
    Json(serde_json::json!({"ok": true}))
}

#[derive(Deserialize)]
struct UpdateDeviceBody {
    name: Option<String>,
    mac_address: Option<String>,
}

async fn api_rename_device(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<UpdateDeviceBody>,
) -> impl IntoResponse {
    if ctx.store.get(&id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Device not found"})),
        )
            .into_response();
    }
    if let Some(mac) = body.mac_address.as_deref() {
        if let Err(e) = ctx.store.set_mac_address(&id, Some(mac)) {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response();
        }
    }
    if let Some(name) = body.name.as_deref() {
        if let Err(e) = ctx.store.rename(&id, name) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response();
        }
    }
    match ctx.store.get(&id) {
        Some(rec) => (StatusCode::OK, Json(serde_json::json!(rec))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Device not found"})),
        )
            .into_response(),
    }
}

async fn api_wake_device(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    match ctx.remote.wake_device(&id, true).await {
        Ok(res) => (StatusCode::OK, Json(serde_json::json!(res))).into_response(),
        Err(crate::CoreError::NotFound(_)) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Device not found"})),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

async fn api_delete_device(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    ctx.remote.disconnect(&id).await;
    let removed = ctx.store.remove(&id).unwrap_or(false);
    Json(serde_json::json!({"removed": removed}))
}

async fn api_pair_start(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let Some(dev) = ctx.store.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Device not found"})),
        )
            .into_response();
    };
    if dev.protocol != TvProtocol::AndroidTv {
        let _ = ctx.remote.reconnect_device(&id).await;
        return (
            StatusCode::OK,
            Json(serde_json::json!({"ok": true, "mode": "tv_prompt"})),
        )
            .into_response();
    }
    match ctx.pairing.start_pairing(&id, "Justin Remote").await {
        Ok(()) => (
            StatusCode::OK,
            Json(serde_json::json!({"ok": true, "mode": "pin"})),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct FinishPairBody {
    pin: String,
}

async fn api_pair_finish(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<FinishPairBody>,
) -> impl IntoResponse {
    match ctx.pairing.finish_pairing(&id, &body.pin).await {
        Ok(()) => {
            let _ = ctx.remote.ensure_connected(&id).await;
            (StatusCode::OK, Json(serde_json::json!({"ok": true}))).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

async fn api_justin_status(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    let Some(dev) = ctx.store.get(&id) else {
        return Json(serde_json::json!({"active": false}));
    };
    let status = justin_companion::fetch_status(&dev.host, dev.companion_port)
        .await
        .unwrap_or_default();
    Json(serde_json::json!(status))
}

async fn api_justin_cmd(
    State(ctx): State<Arc<HubContext>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let Some(dev) = ctx.store.get(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Device not found"})),
        )
            .into_response();
    };
    match justin_companion::send_command(&dev.host, dev.companion_port, &body).await {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientWsMsg {
    SelectDevice {
        #[serde(rename = "deviceId")]
        device_id: String,
    },
    Key {
        #[serde(rename = "deviceId")]
        device_id: String,
        code: String,
        dir: Option<String>,
    },
    Text {
        #[serde(rename = "deviceId")]
        device_id: String,
        value: String,
        mode: Option<String>,
        #[serde(default)]
        submit: bool,
    },
    LaunchApp {
        #[serde(rename = "deviceId")]
        device_id: String,
        link: String,
    },
    JustinCmd {
        #[serde(rename = "deviceId")]
        device_id: String,
        action: String,
        value: Option<i64>,
    },
    ReleaseHolds {
        #[serde(rename = "deviceId")]
        device_id: String,
    },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerWsMsg<'a> {
    State {
        state: &'a crate::remote::TvRemoteState,
    },
    JustinState {
        status: justin_companion::JustinPlayerStatus,
    },
    Toast {
        message: String,
    },
}

async fn ws_handler(ws: WebSocketUpgrade, State(ctx): State<Arc<HubContext>>) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_ws(socket, ctx))
}

async fn handle_ws(socket: WebSocket, ctx: Arc<HubContext>) {
    let (mut sink, mut stream) = socket.split();
    let mut events = ctx.remote.subscribe();
    let mut selected_id = ctx
        .store
        .list()
        .first()
        .map(|d| d.id.clone())
        .unwrap_or_default();

    if !selected_id.is_empty() {
        let st = ctx
            .remote
            .ensure_connected(&selected_id)
            .await
            .unwrap_or_default();
        let _ = sink
            .send(WsMsg::Text(
                serde_json::to_string(&ServerWsMsg::State { state: &st }).unwrap_or_default(),
            ))
            .await;
    }

    let mut poll = tokio::time::interval(std::time::Duration::from_millis(1800));
    let mut last_justin_active = false;
    loop {
        tokio::select! {
            _ = poll.tick() => {
                if let Some(dev) = ctx.store.get(&selected_id) {
                    if let Some(j) = justin_companion::fetch_status(&dev.host, dev.companion_port).await {
                        last_justin_active = j.active;
                        let txt = serde_json::to_string(&ServerWsMsg::JustinState { status: j }).unwrap_or_default();
                        if sink.send(WsMsg::Text(txt)).await.is_err() { break; }
                    } else if last_justin_active {
                        last_justin_active = false;
                        let txt = serde_json::to_string(&ServerWsMsg::JustinState {
                            status: justin_companion::JustinPlayerStatus::default(),
                        }).unwrap_or_default();
                        if sink.send(WsMsg::Text(txt)).await.is_err() { break; }
                    }
                }
            }
            ev = events.recv() => {
                match ev {
                    Ok(st) => {
                        let txt = serde_json::to_string(&ServerWsMsg::State { state: &st }).unwrap_or_default();
                        if sink.send(WsMsg::Text(txt)).await.is_err() { break; }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            incoming = stream.next() => {
                let Some(Ok(msg)) = incoming else { break; };
                let WsMsg::Text(raw) = msg else { continue; };
                let Ok(cmd) = serde_json::from_str::<ClientWsMsg>(&raw) else { continue; };
                match cmd {
                    ClientWsMsg::SelectDevice { device_id } => {
                        selected_id = device_id.clone();
                        last_justin_active = false;
                        let reset_justin = serde_json::to_string(&ServerWsMsg::JustinState {
                            status: justin_companion::JustinPlayerStatus::default(),
                        }).unwrap_or_default();
                        let _ = sink.send(WsMsg::Text(reset_justin)).await;
                        let st = ctx.remote.ensure_connected(&device_id).await.unwrap_or_default();
                        let txt = serde_json::to_string(&ServerWsMsg::State { state: &st }).unwrap_or_default();
                        let _ = sink.send(WsMsg::Text(txt)).await;
                    }
                    ClientWsMsg::Key { device_id, code, dir } => {
                        if code.eq_ignore_ascii_case("POWER") {
                            let st = ctx.remote.get_state(&device_id).await;
                            if !st.connected {
                                if let Ok(res) = ctx.remote.wake_device(&device_id, false).await {
                                    let toast = serde_json::to_string(&ServerWsMsg::Toast { message: res.message }).unwrap_or_default();
                                    let _ = sink.send(WsMsg::Text(toast)).await;
                                }
                                continue;
                            }
                        }
                        if let Some(kc) = keycode_from_name(&code) {
                            let d = direction_from_str(dir.as_deref().unwrap_or("short"));
                            let _ = ctx.remote.send_cmd(&device_id, RemoteCmd::Key { key_code: kc, direction: d }).await;
                        }
                    }
                    ClientWsMsg::Text { device_id, value, mode, submit } => {
                        if mode.as_deref() == Some("justin_search") {
                            if let Some(dev) = ctx.store.get(&device_id) {
                                let payload = serde_json::json!({"action": "search", "query": value});
                                if justin_companion::send_command(&dev.host, dev.companion_port, &payload).await.is_err() {
                                    let encoded = percent_encode_query(&value);
                                    let _ = ctx.remote.send_cmd(&device_id, RemoteCmd::LaunchApp(format!("justintv://search?q={encoded}"))).await;
                                }
                            }
                        } else {
                            let parsed_mode = match mode.as_deref() {
                                Some("keys") => TextMode::Keys,
                                Some("ime") => TextMode::Ime,
                                _ => TextMode::Auto,
                            };
                            let _ = ctx
                                .remote
                                .send_cmd(
                                    &device_id,
                                    RemoteCmd::Text {
                                        text: value,
                                        mode: parsed_mode,
                                        submit,
                                    },
                                )
                                .await;
                        }
                    }
                    ClientWsMsg::LaunchApp { device_id, link } => {
                        launch_smart_app(&ctx, device_id, link).await;
                    }
                    ClientWsMsg::JustinCmd { device_id, action, value } => {
                        if let Some(dev) = ctx.store.get(&device_id) {
                            let payload = serde_json::json!({"action": action, "deltaMs": value});
                            if justin_companion::send_command(&dev.host, dev.companion_port, &payload).await.is_err() {
                                let toast = serde_json::to_string(&ServerWsMsg::Toast { message: "Justin TV chưa hỗ trợ hoặc chưa mở".into() }).unwrap_or_default();
                                let _ = sink.send(WsMsg::Text(toast)).await;
                            }
                        }
                    }
                    ClientWsMsg::ReleaseHolds { device_id } => {
                        let _ = ctx.remote.send_cmd(&device_id, RemoteCmd::ReleaseAllHolds).await;
                    }
                }
            }
        }
    }
    if !selected_id.is_empty() {
        let _ = ctx
            .remote
            .send_cmd(&selected_id, RemoteCmd::ReleaseAllHolds)
            .await;
    }
}

pub fn percent_encode_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn smart_youtube_candidates() -> [&'static str; 3] {
    [
        "market://launch?id=io.gh.reisxd.tizentube.cobalt",
        "market://launch?id=com.google.android.youtube.tv",
        "market://launch?id=org.smarttube.stable",
    ]
}

fn is_youtube_pkg(app: &str) -> bool {
    let low = app.to_ascii_lowercase();
    low.contains("tizentube") || low.contains("youtube") || low.contains("smarttube")
}

async fn launch_smart_app(ctx: &Arc<HubContext>, device_id: String, link: String) {
    let normalized = if link.contains("://") || link.contains(':') {
        link
    } else {
        format!("market://launch?id={link}")
    };
    let is_android = ctx
        .store
        .get(&device_id)
        .map(|d| d.protocol == TvProtocol::AndroidTv)
        .unwrap_or(true);
    if !is_android {
        let _ = ctx
            .remote
            .send_cmd(&device_id, RemoteCmd::LaunchApp(normalized))
            .await;
        return;
    }

    let remote = ctx.remote.clone();
    if normalized == "market://launch?id=com.google.android.youtube.tv"
        || normalized == "youtube:auto"
    {
        tokio::spawn(async move {
            let initial_app = remote.get_state(&device_id).await.current_app;
            if initial_app.as_deref().is_some_and(is_youtube_pkg) {
                return;
            }
            for candidate in smart_youtube_candidates() {
                let _ = remote
                    .send_cmd(&device_id, RemoteCmd::LaunchApp(candidate.into()))
                    .await;
                tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                let cur = remote.get_state(&device_id).await.current_app;
                if cur.as_deref().is_some_and(is_youtube_pkg) {
                    break;
                }
            }
        });
        return;
    }
    if normalized == "https://fptplay.vn" {
        tokio::spawn(async move {
            let initial_app = remote.get_state(&device_id).await.current_app;
            if initial_app
                .as_deref()
                .is_some_and(|a| a.contains("fplay") || a.contains("fptplay"))
            {
                return;
            }
            for candidate in [
                "market://launch?id=com.fplay.activity",
                "market://launch?id=com.fptplay.activity",
                "https://fptplay.vn",
            ] {
                let _ = remote
                    .send_cmd(&device_id, RemoteCmd::LaunchApp(candidate.into()))
                    .await;
                tokio::time::sleep(std::time::Duration::from_millis(650)).await;
                let cur = remote.get_state(&device_id).await.current_app;
                if cur
                    .as_deref()
                    .is_some_and(|a| a.contains("fplay") || a.contains("fptplay"))
                {
                    break;
                }
            }
        });
        return;
    }
    let _ = remote
        .send_cmd(&device_id, RemoteCmd::LaunchApp(normalized))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smart_youtube_candidates_order() {
        assert_eq!(
            smart_youtube_candidates(),
            [
                "market://launch?id=io.gh.reisxd.tizentube.cobalt",
                "market://launch?id=com.google.android.youtube.tv",
                "market://launch?id=org.smarttube.stable",
            ]
        );
    }

    #[test]
    fn test_lan_guard_allows_private_and_blocks_public() {
        assert!(is_private_lan_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_lan_ip("192.168.1.22".parse().unwrap()));
        assert!(is_private_lan_ip("10.0.0.5".parse().unwrap()));
        assert!(is_private_lan_ip("172.16.5.4".parse().unwrap()));
        assert!(!is_private_lan_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_private_lan_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_private_lan_ip("172.32.0.1".parse().unwrap()));
    }

    #[test]
    fn test_percent_encode_query_vietnamese() {
        assert_eq!(
            percent_encode_query("Mùa Hè & Đêm 2026"),
            "M%C3%B9a%20H%C3%A8%20%26%20%C4%90%C3%AAm%202026"
        );
    }
}
