# Justin Remote Rust — Constraints & Invariants

1. Zero `#[allow(` in Rust source files.
2. Zero `.unwrap()` or `.expect()` in production Rust code (only allowed inside `#[cfg(test)]` / `tests/`).
3. Each Rust source module stays concise (`< 350` lines).
4. Pure Rust TLS (`rustls` with `ring` provider) — no OpenSSL / `aws-lc-rs` CMake build dependencies so Windows GNU and Android NDK compile cleanly.
5. Strict LAN-only IP guard (`127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `::1`, `fc00::/7`, `fe80::/10`).
6. Zero ADB commands against user's live TVs during build/verification.
