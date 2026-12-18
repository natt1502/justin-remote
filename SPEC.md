# Justin Remote Rust — Specification (v1.0.0)

## Mục tiêu
Phần mềm điều khiển Android TV thuần Rust (`justin-remote-core` + `justin-remote-server`) tối ưu cho iPhone Safari PWA cài ra màn hình chính, hỗ trợ cả FPT Play Box + và TV TCL (Android TV 11) qua giao thức **Android TV Remote Protocol v2** (mTLS + Protobuf + mDNS) và kết nối tùy chọn tới **Justin TV Companion (:8788)**.

## Kiến trúc
- `crates/justin-remote-core`: Thư viện lõi dùng chung cho cả Windows PC (`justin-remote.exe`) và Android TV NDK (`justin-tv-rust` với `default-features = false`).
- `crates/justin-remote-server`: Binary Windows/Desktop khởi động Axum WebSocket/HTTP Hub (`:8787`), in URL LAN + QR code terminal.
- `web/`: Giao diện iPhone Safari PWA OLED Dark Cinema (`< 80 KB`), nhúng trực tiếp bằng `include_str!`.
