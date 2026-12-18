use thiserror::Error;

pub type Result<T> = std::result::Result<T, CoreError>;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Protobuf decode error: {0}")]
    ProtoDecode(#[from] prost::DecodeError),

    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),

    #[error("Certificate error: {0}")]
    Cert(String),

    #[error("Invalid pairing PIN: {0}")]
    InvalidPin(String),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Device not found: {0}")]
    NotFound(String),

    #[error("Timeout: {0}")]
    Timeout(String),
}
