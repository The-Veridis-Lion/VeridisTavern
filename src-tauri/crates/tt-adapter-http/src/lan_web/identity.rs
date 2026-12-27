//! Per-address HTTPS identities. The issuing key lives only long enough to sign
//! one server certificate. Only the public root is available for phone setup.
use std::{
    fs::{self, DirBuilder, Metadata, OpenOptions},
    io::{ErrorKind, Write},
    net::Ipv4Addr,
    path::{Component, Path, PathBuf},
};

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};

use super::{WebConfig, selected_interface, tls};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedCertificate {
    pub certificate: PathBuf,
    pub private_key: PathBuf,
    pub trusted_ca: PathBuf,
    pub fingerprint: String,
    #[serde(skip)]
    pub address: Ipv4Addr,
    #[serde(skip)]
    root_der: Vec<u8>,
}

impl PreparedCertificate {
    pub(super) async fn check_files(&self, config: &WebConfig) -> Result<(), String> {
        if self.address != config.address
            || self.certificate != config.certificate
            || self.private_key != config.private_key
            || self.trusted_ca != config.trusted_ca
        {
            return Err("Prepare the certificate for the selected LAN address again".into());
        }
        let files = self.clone();
        tokio::task::spawn_blocking(move || files.check_storage())
            .await
            .map_err(|e| format!("Cannot check certificate directory: {e}"))?
    }

    fn check_storage(&self) -> Result<(), String> {
        let dir = self
            .private_key
            .parent()
            .ok_or("Invalid certificate directory")?;
        check_path(dir)?;
        check_private_mode(dir, true)?;
        for file in [&self.certificate, &self.trusted_ca, &self.private_key] {
            let meta = fs::symlink_metadata(file)
                .map_err(|e| format!("Incomplete local certificate set: {e}"))?;
            if !meta.is_file() || redirected(&meta) {
                return Err("A local certificate file is not a regular file".into());
            }
            #[cfg(unix)]
            let links = {
                use std::os::unix::fs::MetadataExt;
                meta.nlink()
            };
            #[cfg(windows)]
            let links = {
                let handle = fs::File::open(file).map_err(|e| e.to_string())?;
                winapi_util::file::information(&handle)
                    .map_err(|e| e.to_string())?
                    .number_of_links()
            };
            #[cfg(any(unix, windows))]
            if links != 1 {
                return Err("Linked certificate files are not supported".into());
            }
        }
        check_private_mode(&self.private_key, false)
    }

    pub(super) fn check_root(&self, pem: &[u8]) -> Result<(), String> {
        if public_der(pem)? != self.root_der {
            return Err(
                "The prepared root certificate changed. Check its fingerprint again.".into(),
            );
        }
        Ok(())
    }

    pub async fn export_root(&self, target: PathBuf) -> Result<(), String> {
        if !target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cer"))
        {
            return Err("Choose a new .cer file for the public root certificate".into());
        }
        // Export the exact DER whose fingerprint the desktop displayed, never
        // the contents of a path supplied by a renderer or an arbitrary PEM.
        let der = self.root_der.clone();
        tokio::task::spawn_blocking(move || {
            check_path(target.parent().ok_or("Invalid export destination")?)?;
            write_new(&target, &der)
        })
        .await
        .map_err(|e| format!("Cannot export public certificate: {e}"))?
    }
}

fn redirected(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn check_path(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() || dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Expected a local absolute directory".into());
    }
    #[cfg(windows)]
    if !matches!(dir.components().next(), Some(Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err("Select a local disk for certificate storage".into());
    }
    for part in dir.ancestors() {
        let meta = fs::symlink_metadata(part)
            .map_err(|e| format!("Cannot inspect certificate directory: {e}"))?;
        if !meta.is_dir() || redirected(&meta) {
            return Err("Certificate directories must not contain links or junctions".into());
        }
    }
    Ok(())
}

fn check_private_mode(_path: &Path, _directory: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::symlink_metadata(_path)
            .map_err(|e| e.to_string())?
            .permissions();
        let expected = if _directory { 0o700 } else { 0o600 };
        if permissions.mode() & 0o777 != expected {
            return Err(
                "Use mode 0700 for certificate directories and 0600 for the server key".into(),
            );
        }
    }
    Ok(())
}

// Return true only to the creator. Never overwrite a partial or invalid identity.
fn ensure_dir(dir: &Path) -> Result<bool, String> {
    check_path(dir.parent().ok_or("Invalid certificate directory")?)?;
    let builder = DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    match builder.create(dir) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            check_path(dir)?;
            Ok(false)
        }
        Err(e) => Err(format!("Cannot create certificate directory: {e}")),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("Cannot create a new certificate file: {e}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Cannot finish writing a certificate file: {e}"))
}

fn public_der(pem: &[u8]) -> Result<Vec<u8>, String> {
    let der = CertificateDer::from_pem_slice(pem).map_err(|_| "Invalid local root PEM")?;
    let (_, root) =
        x509_parser::parse_x509_certificate(&der).map_err(|_| "Invalid local root certificate")?;
    if root.issuer() != root.subject() || root.verify_signature(None).is_err() {
        return Err("The local root certificate is not self-signed".into());
    }
    Ok(der.to_vec())
}

fn issue(files: &PreparedCertificate) -> Result<(), String> {
    let now = OffsetDateTime::now_utc();
    let params = |name: &str| {
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        params.distinguished_name.push(
            DnType::CommonName,
            format!("VeridisTavern {name} {}", files.address),
        );
        params.not_before = now - Duration::minutes(5);
        params.not_after = now + Duration::days(180);
        params
    };
    let mut ca = params("LAN CA");
    ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let mut server = params("LAN");
    server.subject_alt_names = vec![rcgen::SanType::IpAddress(files.address.into())];
    server.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    server.use_authority_key_identifier_extension = true;
    let key = KeyPair::generate().map_err(|e| e.to_string())?;
    let (root, leaf) = {
        let issuer_key = KeyPair::generate().map_err(|e| e.to_string())?;
        let root = ca.self_signed(&issuer_key).map_err(|e| e.to_string())?;
        let leaf = server
            .signed_by(&key, &Issuer::new(ca, issuer_key))
            .map_err(|e| e.to_string())?;
        (root, leaf)
    };
    write_new(&files.private_key, key.serialize_pem().as_bytes())?;
    write_new(&files.certificate, leaf.pem().as_bytes())?;
    write_new(&files.trusted_ca, root.pem().as_bytes())
}

fn open_files(
    app_local: PathBuf,
    data_root: PathBuf,
    address: Ipv4Addr,
    create: bool,
) -> Result<Option<PreparedCertificate>, String> {
    let base = app_local.join("lan-web-certificates");
    if base.starts_with(&data_root) || data_root.starts_with(&base) {
        return Err("HTTPS identity storage must be separate from chat data".into());
    }
    if create {
        ensure_dir(&app_local)?;
        ensure_dir(&base)?;
    } else {
        // A lookup is read-only, including on a new installation.
        for path in [&app_local, &base] {
            match fs::symlink_metadata(path) {
                Ok(_) => check_path(path)?,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(format!("Cannot inspect certificate directory: {e}")),
            }
        }
    }
    check_private_mode(&base, true)?;
    let base_real = fs::canonicalize(&base).map_err(|e| e.to_string())?;
    let data_real = fs::canonicalize(&data_root).map_err(|e| e.to_string())?;
    if base_real.starts_with(&data_real) || data_real.starts_with(&base_real) {
        return Err("HTTPS identity storage overlaps chat data".into());
    }
    let dir = base.join(address.to_string());
    let files = PreparedCertificate {
        certificate: dir.join("server.pem"),
        private_key: dir.join("server-key.pem"),
        trusted_ca: dir.join("root.pem"),
        fingerprint: String::new(),
        address,
        root_der: Vec::new(),
    };
    if create {
        if ensure_dir(&dir)? {
            issue(&files)?;
        }
    } else {
        match fs::symlink_metadata(&dir) {
            Ok(_) => check_path(&dir)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Cannot inspect certificate directory: {e}")),
        }
    }
    files.check_storage()?;
    Ok(Some(files))
}

pub(super) async fn prepare_local(
    app_local: PathBuf,
    data_root: PathBuf,
    address: Ipv4Addr,
    create: bool,
) -> Result<Option<PreparedCertificate>, String> {
    let Some(mut files) =
        tokio::task::spawn_blocking(move || open_files(app_local, data_root, address, create))
            .await
            .map_err(|e| format!("Certificate preparation failed: {e}"))??
    else {
        return Ok(None);
    };
    let chain = tls::read_pem(&files.certificate, "server certificate").await?;
    let root = tls::read_pem(&files.trusted_ca, "trusted CA").await?;
    let key = tls::read_pem(&files.private_key, "private key").await?;
    tls::prepare(address, &chain, &root, &key)?;
    files.root_der = public_der(&root)?;
    files.fingerprint = Sha256::digest(&files.root_der)
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    Ok(Some(files))
}

pub async fn prepare_certificate(
    app_local: PathBuf,
    data_root: PathBuf,
    address: Ipv4Addr,
) -> Result<PreparedCertificate, String> {
    selected_interface(address).await?;
    prepare_local(app_local, data_root, address, true)
        .await?
        .ok_or("Certificate preparation did not create an identity".into())
}

/// Inspect only the existing identity for the selected address, validating
/// storage, chain, IP SAN, validity, private key and public root fingerprint.
pub async fn lookup_certificate(
    app_local: PathBuf,
    data_root: PathBuf,
    address: Ipv4Addr,
) -> Result<Option<PreparedCertificate>, String> {
    selected_interface(address).await?;
    prepare_local(app_local, data_root, address, false).await
}
