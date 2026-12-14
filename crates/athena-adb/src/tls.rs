//! TLS as ADB uses it: version 1.3 only, this app's certificate offered to `adbd`, and `adbd`'s own certificate taken as it is.
//!
//! Taking any server certificate is what the `adb` client itself does, and it is safe here for both uses. Pairing is
//! authenticated by SPAKE2 over a password bound to this very TLS session (the exported keying material is part of it), so a
//! machine in the middle would hold a session whose keys the phone's `adbd` never agrees to. A connection after pairing goes to
//! the phone's own address, found on the phone, and `adbd` admits only the key it was paired with: what this side proves is its
//! own key, and the other side is the phone itself.
use crate::key::AdbKey;
use rustls::{
    ClientConfig, DigitallySignedStruct, ServerConfig, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::CryptoProvider,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};
use std::sync::Arc;

// ring is the provider the rest of the build already uses (iroh), and it builds for Android without CMake. Its deprecation is
// about post-quantum key exchange, which `adbd` does not offer: it agrees on X25519 either way.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn identity(key: &AdbKey) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
    (
        vec![CertificateDer::from(key.certificate().to_vec())],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.pkcs8().to_vec())),
    )
}

/// What this app uses to reach `adbd`: its key offered, `adbd`'s certificate not judged (see the module).
pub(crate) fn client(key: &AdbKey) -> Result<Arc<ClientConfig>, rustls::Error> {
    let provider = provider();
    let verifier = Arc::new(AnyServer(provider.clone()));
    let (chain, private) = identity(key);
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(chain, private)?;
    Ok(Arc::new(config))
}

/// The pairing server's side, as `adbd` plays it; used to prove pairing against the real `adb` client.
pub(crate) fn server(key: &AdbKey) -> Result<Arc<ServerConfig>, rustls::Error> {
    let (chain, private) = identity(key);
    let config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chain, private)?;
    Ok(Arc::new(config))
}

/// Takes the server's certificate as it is, and still checks that the server holds the key of the certificate it sent: the
/// handshake's own signature is verified as usual.
#[derive(Debug)]
struct AnyServer(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyServer {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
