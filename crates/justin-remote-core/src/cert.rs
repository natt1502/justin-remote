use crate::{CoreError, Result};
use rand_core::OsRng;
use rcgen::{CertificateParams, DistinguishedName, KeyPair};
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::pkcs8::EncodePrivateKey;
use rsa::RsaPrivateKey;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, Once};
use x509_parser::prelude::*;

static RING_INIT: Once = Once::new();

pub type CapturedCert = Arc<Mutex<Option<Vec<u8>>>>;

#[expect(deprecated)]
pub fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn ensure_ring_provider() {
    RING_INIT.call_once(|| {
        let _ = (*ring_provider()).clone().install_default();
    });
}

#[derive(Clone)]
pub struct ClientIdentity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl ClientIdentity {
    pub fn generate() -> Result<Self> {
        let rsa_key = RsaPrivateKey::new(&mut OsRng, 2048)
            .map_err(|e| CoreError::Cert(format!("RSA keygen failed: {e}")))?;
        let pkcs8_der = rsa_key
            .to_pkcs8_der()
            .map_err(|e| CoreError::Cert(format!("PKCS8 encode failed: {e}")))?;
        let pkcs8_pem = rsa_key
            .to_pkcs8_pem(rsa::pkcs8::LineEnding::LF)
            .map_err(|e| CoreError::Cert(format!("PKCS8 PEM failed: {e}")))?;
        let key_pair = KeyPair::from_pem(&pkcs8_pem)
            .map_err(|e| CoreError::Cert(format!("rcgen KeyPair failed: {e}")))?;
        let mut params = CertificateParams::new(vec!["justin-remote.local".into()])
            .map_err(|e| CoreError::Cert(format!("Cert params failed: {e}")))?;
        let mut dn = DistinguishedName::new();
        dn.push(rcgen::DnType::CommonName, "Justin Remote");
        params.distinguished_name = dn;
        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| CoreError::Cert(format!("Self-sign failed: {e}")))?;
        Ok(Self {
            cert_der: cert.der().to_vec(),
            key_der: pkcs8_der.as_bytes().to_vec(),
        })
    }

    pub fn load_or_create(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)?;
        let cert_path = data_dir.join("client_cert.der");
        let key_path = data_dir.join("client_key.der");
        if cert_path.exists() && key_path.exists() {
            let cert_der = fs::read(&cert_path)?;
            let key_der = fs::read(&key_path)?;
            if !cert_der.is_empty() && !key_der.is_empty() {
                return Ok(Self { cert_der, key_der });
            }
        }
        let id = Self::generate()?;
        let cert_tmp = data_dir.join("client_cert.der.tmp");
        let key_tmp = data_dir.join("client_key.der.tmp");
        fs::write(&cert_tmp, &id.cert_der)?;
        fs::write(&key_tmp, &id.key_der)?;
        fs::rename(&cert_tmp, &cert_path)?;
        fs::rename(&key_tmp, &key_path)?;
        Ok(id)
    }

    pub fn to_rustls_config(&self) -> Result<(ClientConfig, CapturedCert)> {
        ensure_ring_provider();
        let captured = Arc::new(Mutex::new(None));
        let verifier = Arc::new(CaptureServerCertVerifier {
            captured: captured.clone(),
        });
        let cert = CertificateDer::from(self.cert_der.clone());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone()));
        let cfg = ClientConfig::builder_with_provider(ring_provider())
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(vec![cert], key)?;
        Ok((cfg, captured))
    }
}

#[derive(Debug)]
struct CaptureServerCertVerifier {
    captured: Arc<Mutex<Option<Vec<u8>>>>,
}

impl ServerCertVerifier for CaptureServerCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if let Ok(mut guard) = self.captured.lock() {
            *guard = Some(end_entity.as_ref().to_vec());
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
        ]
    }
}

fn strip_leading_zeros(bytes: &[u8]) -> Vec<u8> {
    let first_non_zero = bytes.iter().position(|&b| b != 0);
    match first_non_zero {
        Some(idx) => bytes[idx..].to_vec(),
        None => vec![0],
    }
}

pub fn extract_rsa_modulus_exponent(cert_der: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let (_, cert) = X509Certificate::from_der(cert_der)
        .map_err(|e| CoreError::Cert(format!("Invalid X509 DER: {e}")))?;
    let spki = cert.public_key();
    let pub_key = rsa::RsaPublicKey::from_pkcs1_der(spki.subject_public_key.data.as_ref())
        .map_err(|e| CoreError::Cert(format!("Server cert is not RSA PKCS#1: {e}")))?;
    use rsa::traits::PublicKeyParts;
    let n = strip_leading_zeros(&pub_key.n().to_bytes_be());
    let e = strip_leading_zeros(&pub_key.e().to_bytes_be());
    Ok((n, e))
}

pub fn compute_pairing_secret(
    client_der: &[u8],
    server_der: &[u8],
    pin_hex: &str,
) -> Result<Vec<u8>> {
    let pin = pin_hex.trim();
    if pin.len() != 6 || !pin.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CoreError::InvalidPin(
            "Mã PIN phải gồm đúng 6 ký tự hệ 16 (0-9, A-F)".into(),
        ));
    }
    let prefix = hex::decode(&pin[0..2])
        .map_err(|_| CoreError::InvalidPin("Ký tự PIN không hợp lệ".into()))?;
    let suffix = hex::decode(&pin[2..6])
        .map_err(|_| CoreError::InvalidPin("Ký tự PIN không hợp lệ".into()))?;
    let (cn, ce) = extract_rsa_modulus_exponent(client_der)?;
    let (sn, se) = extract_rsa_modulus_exponent(server_der)?;

    let mut hasher = Sha256::new();
    hasher.update(&cn);
    hasher.update(&ce);
    hasher.update(&sn);
    hasher.update(&se);
    hasher.update(&suffix);
    let digest = hasher.finalize().to_vec();

    if digest.first().copied() != prefix.first().copied() {
        return Err(CoreError::InvalidPin(
            "Mã PIN sai (không khớp checksum trên TV)".into(),
        ));
    }
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pairing_secret_matches_and_rejects_bad_pin() {
        let client = ClientIdentity::generate().unwrap();
        let server = ClientIdentity::generate().unwrap();
        let (cn, ce) = extract_rsa_modulus_exponent(&client.cert_der).unwrap();
        let (sn, se) = extract_rsa_modulus_exponent(&server.cert_der).unwrap();

        let suffix = [0xABu8, 0xCDu8];
        let mut h = Sha256::new();
        h.update(&cn);
        h.update(&ce);
        h.update(&sn);
        h.update(&se);
        h.update(suffix);
        let expected = h.finalize().to_vec();
        let pin = format!("{:02X}ABCD", expected[0]);

        let secret = compute_pairing_secret(&client.cert_der, &server.cert_der, &pin).unwrap();
        assert_eq!(secret, expected);

        let bad_checksum = format!("{:02X}ABCD", expected[0].wrapping_add(1));
        assert!(compute_pairing_secret(&client.cert_der, &server.cert_der, &bad_checksum).is_err());
        assert!(compute_pairing_secret(&client.cert_der, &server.cert_der, "12345").is_err());
        assert!(compute_pairing_secret(&client.cert_der, &server.cert_der, "ZZZZZZ").is_err());
    }
}
