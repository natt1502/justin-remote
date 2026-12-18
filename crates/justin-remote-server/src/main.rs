use justin_remote_core::web_hub::{serve, HubContext};
use qrcode::render::unicode;
use qrcode::QrCode;
use std::path::PathBuf;
use std::sync::Arc;

fn resolve_args() -> (PathBuf, u16) {
    let mut args = std::env::args().skip(1);
    let mut port: u16 = 8787;
    let mut data_dir: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                if let Some(val) = args.next().and_then(|v| v.parse::<u16>().ok()) {
                    port = val;
                }
            }
            "--data-dir" => {
                if let Some(val) = args.next() {
                    data_dir = Some(PathBuf::from(val));
                }
            }
            _ => {}
        }
    }

    let dir = data_dir.unwrap_or_else(|| {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("justin-remote")
    });
    (dir, port)
}

#[tokio::main]
async fn main() {
    let (data_dir, port) = resolve_args();
    let ctx = match HubContext::init(&data_dir, port, false) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("Không thể khởi tạo Justin Remote: {e}");
            std::process::exit(1);
        }
    };

    let url = ctx.hub_url();
    println!("====================================================");
    println!("  JUSTIN REMOTE RUST (iPhone PWA + Android TV v2)");
    println!("  Mở trên iPhone Safari: {url}");
    println!("  Thư mục lưu chứng chỉ: {}", data_dir.display());
    println!("====================================================");
    if let Ok(code) = QrCode::new(url.as_bytes()) {
        let qr = code
            .render::<unicode::Dense1x2>()
            .dark_color(unicode::Dense1x2::Light)
            .light_color(unicode::Dense1x2::Dark)
            .quiet_zone(true)
            .build();
        println!("{qr}");
    }
    println!("Nhấn Ctrl+C để dừng...");

    if let Err(e) = serve(ctx).await {
        eprintln!("Lỗi server: {e}");
        std::process::exit(1);
    }
}
