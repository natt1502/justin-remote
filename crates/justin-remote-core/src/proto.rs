use crate::{CoreError, Result};
use prost::Message;

pub const MAX_FRAME_LEN: usize = 256 * 1024;
pub const PAIRING_PROTOCOL_VERSION: u32 = 2;
pub const STATUS_OK: i32 = 200;
pub const ROLE_INPUT: i32 = 1;
pub const ENCODING_HEX: i32 = 3;
pub const FEATURE_MASK_ALL: i32 = 615; // PING(1) | KEY(2) | IME(4) | POWER(32) | VOLUME(64) | APP_LINK(512)

pub mod polo {
    use prost::Message;

    #[derive(Clone, PartialEq, Message)]
    pub struct OuterMessage {
        #[prost(uint32, required, tag = "1")]
        pub protocol_version: u32,
        #[prost(int32, required, tag = "2")]
        pub status: i32,
        #[prost(message, optional, tag = "10")]
        pub pairing_request: Option<PairingRequest>,
        #[prost(message, optional, tag = "11")]
        pub pairing_request_ack: Option<PairingRequestAck>,
        #[prost(message, optional, tag = "20")]
        pub options: Option<Options>,
        #[prost(message, optional, tag = "30")]
        pub configuration: Option<Configuration>,
        #[prost(message, optional, tag = "31")]
        pub configuration_ack: Option<ConfigurationAck>,
        #[prost(message, optional, tag = "40")]
        pub secret: Option<Secret>,
        #[prost(message, optional, tag = "41")]
        pub secret_ack: Option<SecretAck>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct PairingRequest {
        #[prost(string, required, tag = "1")]
        pub service_name: String,
        #[prost(string, optional, tag = "2")]
        pub client_name: Option<String>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct PairingRequestAck {
        #[prost(string, optional, tag = "1")]
        pub server_name: Option<String>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct Encoding {
        #[prost(int32, required, tag = "1")]
        pub encoding_type: i32,
        #[prost(uint32, required, tag = "2")]
        pub symbol_length: u32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct Options {
        #[prost(message, repeated, tag = "1")]
        pub input_encodings: Vec<Encoding>,
        #[prost(message, repeated, tag = "2")]
        pub output_encodings: Vec<Encoding>,
        #[prost(int32, optional, tag = "3")]
        pub preferred_role: Option<i32>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct Configuration {
        #[prost(message, required, tag = "1")]
        pub encoding: Encoding,
        #[prost(int32, required, tag = "2")]
        pub client_role: i32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct ConfigurationAck {}

    #[derive(Clone, PartialEq, Message)]
    pub struct Secret {
        #[prost(bytes = "vec", required, tag = "1")]
        pub secret: Vec<u8>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct SecretAck {
        #[prost(bytes = "vec", required, tag = "1")]
        pub secret: Vec<u8>,
    }
}

pub mod remote {
    use prost::Message;

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteAppLinkLaunchRequest {
        #[prost(string, tag = "1")]
        pub app_link: String,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteSetVolumeLevel {
        #[prost(uint32, tag = "1")]
        pub unknown1: u32,
        #[prost(uint32, tag = "2")]
        pub unknown2: u32,
        #[prost(string, tag = "3")]
        pub player_model: String,
        #[prost(uint32, tag = "4")]
        pub unknown4: u32,
        #[prost(uint32, tag = "5")]
        pub unknown5: u32,
        #[prost(uint32, tag = "6")]
        pub volume_max: u32,
        #[prost(uint32, tag = "7")]
        pub volume_level: u32,
        #[prost(bool, tag = "8")]
        pub volume_muted: bool,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteStart {
        #[prost(bool, tag = "1")]
        pub started: bool,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteTextFieldStatus {
        #[prost(int32, tag = "1")]
        pub counter_field: i32,
        #[prost(string, tag = "2")]
        pub value: String,
        #[prost(int32, tag = "3")]
        pub start: i32,
        #[prost(int32, tag = "4")]
        pub end: i32,
        #[prost(int32, tag = "5")]
        pub int5: i32,
        #[prost(string, tag = "6")]
        pub label: String,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteImeShowRequest {
        #[prost(message, optional, tag = "2")]
        pub remote_text_field_status: Option<RemoteTextFieldStatus>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteImeObject {
        #[prost(int32, tag = "1")]
        pub start: i32,
        #[prost(int32, tag = "2")]
        pub end: i32,
        #[prost(string, tag = "3")]
        pub value: String,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteEditInfo {
        #[prost(int32, tag = "1")]
        pub insert: i32,
        #[prost(message, optional, tag = "2")]
        pub text_field_status: Option<RemoteImeObject>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteImeBatchEdit {
        #[prost(int32, tag = "1")]
        pub ime_counter: i32,
        #[prost(int32, tag = "2")]
        pub field_counter: i32,
        #[prost(message, repeated, tag = "3")]
        pub edit_info: Vec<RemoteEditInfo>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteAppInfo {
        #[prost(int32, tag = "1")]
        pub counter: i32,
        #[prost(string, tag = "10")]
        pub label: String,
        #[prost(string, tag = "12")]
        pub app_package: String,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteImeKeyInject {
        #[prost(message, optional, tag = "1")]
        pub app_info: Option<RemoteAppInfo>,
        #[prost(message, optional, tag = "2")]
        pub text_field_status: Option<RemoteTextFieldStatus>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteKeyInject {
        #[prost(int32, tag = "1")]
        pub key_code: i32,
        #[prost(int32, tag = "2")]
        pub direction: i32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemotePingRequest {
        #[prost(int32, tag = "1")]
        pub val1: i32,
        #[prost(int32, tag = "2")]
        pub val2: i32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemotePingResponse {
        #[prost(int32, tag = "1")]
        pub val1: i32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteSetActive {
        #[prost(int32, tag = "1")]
        pub active: i32,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteDeviceInfo {
        #[prost(string, tag = "1")]
        pub model: String,
        #[prost(string, tag = "2")]
        pub vendor: String,
        #[prost(int32, tag = "3")]
        pub unknown1: i32,
        #[prost(string, tag = "4")]
        pub unknown2: String,
        #[prost(string, tag = "5")]
        pub package_name: String,
        #[prost(string, tag = "6")]
        pub app_version: String,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteConfigure {
        #[prost(int32, tag = "1")]
        pub code1: i32,
        #[prost(message, optional, tag = "2")]
        pub device_info: Option<RemoteDeviceInfo>,
    }

    #[derive(Clone, PartialEq, Message)]
    pub struct RemoteMessage {
        #[prost(message, optional, tag = "1")]
        pub remote_configure: Option<RemoteConfigure>,
        #[prost(message, optional, tag = "2")]
        pub remote_set_active: Option<RemoteSetActive>,
        #[prost(message, optional, tag = "8")]
        pub remote_ping_request: Option<RemotePingRequest>,
        #[prost(message, optional, tag = "9")]
        pub remote_ping_response: Option<RemotePingResponse>,
        #[prost(message, optional, tag = "10")]
        pub remote_key_inject: Option<RemoteKeyInject>,
        #[prost(message, optional, tag = "20")]
        pub remote_ime_key_inject: Option<RemoteImeKeyInject>,
        #[prost(message, optional, tag = "21")]
        pub remote_ime_batch_edit: Option<RemoteImeBatchEdit>,
        #[prost(message, optional, tag = "22")]
        pub remote_ime_show_request: Option<RemoteImeShowRequest>,
        #[prost(message, optional, tag = "40")]
        pub remote_start: Option<RemoteStart>,
        #[prost(message, optional, tag = "50")]
        pub remote_set_volume_level: Option<RemoteSetVolumeLevel>,
        #[prost(message, optional, tag = "90")]
        pub remote_app_link_launch_request: Option<RemoteAppLinkLaunchRequest>,
    }
}

pub fn encode_frame<M: Message>(msg: &M) -> Vec<u8> {
    let payload = msg.encode_to_vec();
    let mut out = Vec::with_capacity(payload.len() + 5);
    prost::encode_length_delimiter(payload.len(), &mut out).ok();
    out.extend_from_slice(&payload);
    out
}

#[derive(Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        if self.buf.is_empty() {
            return Ok(None);
        }
        let mut len: usize = 0;
        let mut shift = 0u32;
        let mut header_len = 0usize;
        let mut completed = false;
        for (idx, &b) in self.buf.iter().enumerate() {
            if idx >= 5 {
                self.buf.clear();
                return Err(CoreError::Protocol("Varint frame length too long".into()));
            }
            len |= ((b & 0x7f) as usize) << shift;
            header_len = idx + 1;
            if (b & 0x80) == 0 {
                completed = true;
                break;
            }
            shift += 7;
        }
        if !completed {
            return Ok(None);
        }
        if len > MAX_FRAME_LEN {
            self.buf.clear();
            return Err(CoreError::Protocol(format!(
                "Frame size {len} exceeds max {MAX_FRAME_LEN}"
            )));
        }
        let total = header_len + len;
        if self.buf.len() < total {
            return Ok(None);
        }
        let frame = self.buf[header_len..total].to_vec();
        self.buf.drain(..total);
        Ok(Some(frame))
    }
}

pub fn keycode_from_name(name: &str) -> Option<i32> {
    match name.trim().to_ascii_uppercase().as_str() {
        "HOME" => Some(3),
        "BACK" => Some(4),
        "DPAD_UP" | "UP" => Some(19),
        "DPAD_DOWN" | "DOWN" => Some(20),
        "DPAD_LEFT" | "LEFT" => Some(21),
        "DPAD_RIGHT" | "RIGHT" => Some(22),
        "DPAD_CENTER" | "CENTER" | "OK" | "SELECT" => Some(23),
        "VOLUME_UP" | "VOL_UP" => Some(24),
        "VOLUME_DOWN" | "VOL_DOWN" => Some(25),
        "POWER" => Some(26),
        "SLEEP" => Some(223),
        "WAKEUP" | "WAKE" => Some(224),
        "ENTER" => Some(66),
        "DEL" | "BACKSPACE" => Some(67),
        "MENU" => Some(82),
        "SEARCH" => Some(84),
        "MEDIA_PLAY_PAUSE" | "PLAY_PAUSE" => Some(85),
        "MEDIA_NEXT" | "NEXT" => Some(87),
        "MEDIA_PREVIOUS" | "PREVIOUS" => Some(88),
        "MEDIA_REWIND" | "REWIND" => Some(89),
        "MEDIA_FAST_FORWARD" | "FAST_FORWARD" => Some(90),
        "MEDIA_PLAY" | "PLAY" => Some(126),
        "MEDIA_PAUSE" | "PAUSE" => Some(127),
        "VOLUME_MUTE" | "MUTE" => Some(164),
        "INFO" => Some(165),
        "CHANNEL_UP" | "CH_UP" => Some(166),
        "CHANNEL_DOWN" | "CH_DOWN" => Some(167),
        "SETTINGS" => Some(176),
        "TV_INPUT" | "HDMI" => Some(178),
        _ => None,
    }
}

pub fn direction_from_str(dir: &str) -> i32 {
    match dir.trim().to_ascii_lowercase().as_str() {
        "down" | "start" | "start_long" => 1,
        "up" | "end" | "end_long" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_decoder_handles_byte_fragmentation_and_max_limit() {
        let msg = polo::OuterMessage {
            protocol_version: 2,
            status: 200,
            pairing_request: Some(polo::PairingRequest {
                service_name: "atvremote".into(),
                client_name: Some("Justin iPhone".into()),
            }),
            pairing_request_ack: None,
            options: None,
            configuration: None,
            configuration_ack: None,
            secret: None,
            secret_ack: None,
        };
        let encoded = encode_frame(&msg);
        let mut decoder = FrameDecoder::default();
        for &b in &encoded[..encoded.len() - 1] {
            decoder.push(&[b]);
            assert!(decoder.next_frame().unwrap().is_none());
        }
        decoder.push(&[encoded[encoded.len() - 1]]);
        let frame = decoder.next_frame().unwrap().unwrap();
        let decoded = polo::OuterMessage::decode(frame.as_slice()).unwrap();
        assert_eq!(decoded, msg);

        // Oversized frame rejection
        let mut bad = FrameDecoder::default();
        let mut hdr = Vec::new();
        prost::encode_length_delimiter(MAX_FRAME_LEN + 1, &mut hdr).unwrap();
        bad.push(&hdr);
        assert!(bad.next_frame().is_err());
    }
}
