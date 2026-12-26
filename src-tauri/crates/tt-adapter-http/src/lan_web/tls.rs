use std::{path::Path, sync::Arc, time::Duration};

use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use rustls::{
    RootCertStore, ServerConfig,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
};
use tokio::io::AsyncReadExt;
use x509_parser::{certificate::Validity, parse_x509_certificate};

use super::WebConfig;

const MAX_PEM_BYTES: u64 = 1024 * 1024;

pub(super) async fn read_pem(path: &Path, role: &str) -> Result<Vec<u8>, String> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| format!("Cannot open {role}: {e}"))?;
    if !file
        .metadata()
        .await
        .map_err(|e| format!("Cannot inspect {role}: {e}"))?
        .is_file()
    {
        return Err(format!("Expected a regular file for {role}"));
    }
    let mut data = Vec::new();
    file.take(MAX_PEM_BYTES + 1)
        .read_to_end(&mut data)
        .await
        .map_err(|e| format!("Cannot read {role}: {e}"))?;
    if data.len() as u64 > MAX_PEM_BYTES {
        return Err(format!("{role} file exceeds 1 MiB"));
    }
    Ok(data)
}

fn certificates(data: &[u8], role: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    CertificateDer::pem_slice_iter(data)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| format!("Invalid {role} PEM"))
}

pub(super) async fn load(config: &WebConfig) -> Result<(RustlsAcceptor, Vec<Validity>), String> {
    if let Some(prepared) = &config.prepared {
        prepared.check_files(config).await?;
    }
    let chain = read_pem(&config.certificate, "server certificate").await?;
    let root = read_pem(&config.trusted_ca, "trusted CA").await?;
    let key = read_pem(&config.private_key, "private key").await?;
    if let Some(prepared) = &config.prepared {
        prepared.check_root(&root)?;
    }
    prepare(config.address, &chain, &root, &key)
}

pub(super) fn prepare(
    address: std::net::Ipv4Addr,
    chain: &[u8],
    root: &[u8],
    key: &[u8],
) -> Result<(RustlsAcceptor, Vec<Validity>), String> {
    let chain = certificates(chain, "server certificate")?;
    let (leaf, issuers) = chain.split_first().ok_or("No server certificate in PEM")?;
    let anchors = certificates(root, "trusted CA")?;
    let [anchor] = anchors.as_slice() else {
        return Err("Select exactly one trusted CA certificate".into());
    };

    // webpki validates the chain, but treats its trust anchor as an explicit grant.
    // Check the selected CA's role and validity too, including during service lifetime.
    let mut dates = Vec::with_capacity(1 + chain.len());
    for (index, der) in std::iter::once(anchor).chain(chain.iter()).enumerate() {
        let (rest, cert) = parse_x509_certificate(der).map_err(|_| "Invalid X.509 certificate")?;
        if !rest.is_empty() || !cert.validity().is_valid() {
            return Err("A certificate is invalid, expired or not yet valid".into());
        }
        if index == 0
            && (!cert.is_ca()
                || cert
                    .key_usage()
                    .map_err(|_| "Invalid CA key usage")?
                    .is_some_and(|usage| !usage.value.key_cert_sign()))
        {
            return Err("The trusted certificate is not a signing CA".into());
        }
        dates.push(cert.validity().clone());
    }
    let mut roots = RootCertStore::empty();
    roots
        .add(anchor.clone())
        .map_err(|e| format!("Invalid trusted CA: {e}"))?;
    let provider = Arc::new(aws_lc_rs::default_provider());
    WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .map_err(|e| format!("Cannot configure CA verification: {e}"))?
        .verify_server_cert(
            leaf,
            issuers,
            &ServerName::IpAddress(address.into()),
            &[],
            UnixTime::now(),
        )
        .map_err(|e| format!("Certificate chain or IP SAN does not match {address}: {e}"))?;

    let mut keys = PrivateKeyDer::pem_slice_iter(key);
    let Some(Ok(key)) = keys.next() else {
        return Err("Expected a supported, unencrypted PEM private key".into());
    };
    if keys.next().is_some() {
        return Err("Select a single PEM private key".into());
    }
    let mut server = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS setup failed: {e}"))?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| format!("Invalid private key or certificate mismatch: {e}"))?;
    server.alpn_protocols = vec![b"http/1.1".to_vec()];
    let tls = RustlsAcceptor::new(RustlsConfig::from_config(Arc::new(server)))
        .handshake_timeout(Duration::from_secs(5));
    Ok((tls, dates))
}
