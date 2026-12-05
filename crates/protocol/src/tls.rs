use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha256;
use std::sync::{Arc, Mutex};

pub fn fingerprint_sha256(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

pub fn fingerprint_sha1(der: &[u8]) -> String {
    hex::encode(Sha1::digest(der))
}

#[allow(dead_code)]
pub fn format_fingerprint(hex_str: &str) -> String {
    hex_str
        .as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap_or("??").to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

#[derive(Debug)]
pub struct PendingCert {
    pub sha256: String,
    pub sha1: String,
}

#[derive(Debug)]
pub struct TofuVerifier {
    trusted: Mutex<Vec<String>>,
    pending: Mutex<Option<PendingCert>>,
}

impl TofuVerifier {
    pub fn new(trusted: Vec<String>) -> Self {
        Self {
            trusted: Mutex::new(
                trusted
                    .into_iter()
                    .map(|s| s.to_ascii_lowercase().replace(':', ""))
                    .collect(),
            ),
            pending: Mutex::new(None),
        }
    }

    pub fn pending(&self) -> Option<(String, String)> {
        self.pending
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|p| (p.sha256.clone(), p.sha1.clone())))
    }
}

impl ServerCertVerifier for TofuVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let sha256 = fingerprint_sha256(end_entity.as_ref());
        let sha1 = fingerprint_sha1(end_entity.as_ref());
        let trusted = self.trusted.lock().unwrap();
        if trusted
            .iter()
            .any(|item| item.len() == 64 && item == &sha256)
        {
            return Ok(ServerCertVerified::assertion());
        }
        drop(trusted);
        *self.pending.lock().unwrap() = Some(PendingCert {
            sha256: sha256.clone(),
            sha1,
        });
        Err(Error::InvalidCertificate(
            rustls::CertificateError::UnknownIssuer,
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn provider() -> &'static CryptoProvider {
    CryptoProvider::get_default().unwrap_or_else(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        CryptoProvider::get_default().expect("ring crypto provider")
    })
}

pub fn client_config(
    verifier: Arc<TofuVerifier>,
    cert_pem: Option<&str>,
    key_pem: Option<&str>,
    enable_sni: bool,
) -> Result<Arc<ClientConfig>, String> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier);
    let config = match (cert_pem, key_pem) {
        (Some(cert_pem), Some(key_pem)) => {
            let certs = rustls_pemfile::certs(&mut cert_pem.as_bytes())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("client cert: {e}"))?;
            let key = rustls_pemfile::private_key(&mut key_pem.as_bytes())
                .map_err(|e| format!("client key: {e}"))?
                .ok_or_else(|| "client key missing".to_string())?;
            builder
                .with_client_auth_cert(certs, key)
                .map_err(|e| format!("client auth: {e}"))?
        }
        _ => builder.with_no_client_auth(),
    };
    let mut config = config;
    config.enable_sni = enable_sni;
    Ok(Arc::new(config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_lowercase_hex() {
        let fp = fingerprint_sha256(b"abc");
        assert_eq!(fp.len(), 64);
        assert!(fp.chars().all(|c| c.is_ascii_hexdigit()));
        let pretty = format_fingerprint(&fp);
        assert!(pretty.contains(':'));
    }
}
