use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ttsync_contract::peer::{DeviceId, Permissions};
use url::Url;

use tt_domain::errors::DomainError;
use tt_domain::models::lan_sync::LanPairTarget;

pub(super) fn validate_https_base_url(value: &str) -> Result<(), DomainError> {
    let parsed = Url::parse(value).map_err(|error| DomainError::InvalidData(error.to_string()))?;
    if parsed.scheme() != "https" {
        return Err(DomainError::InvalidData(
            "LAN Sync base URL must use https".to_string(),
        ));
    }
    if parsed.host_str().is_none() {
        return Err(DomainError::InvalidData(
            "LAN Sync base URL is missing host".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DomainError::InvalidData(
            "LAN Sync base URL must not include credentials".to_string(),
        ));
    }
    if !matches!(parsed.path(), "" | "/") || parsed.query().is_some() || parsed.fragment().is_some()
    {
        return Err(DomainError::InvalidData(
            "LAN Sync base URL must be an origin".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn host_for_pairing_prompt(base_url: &str) -> Result<String, DomainError> {
    let parsed =
        Url::parse(base_url).map_err(|error| DomainError::InvalidData(error.to_string()))?;
    parsed
        .host_str()
        .map(str::to_string)
        .ok_or_else(|| DomainError::InvalidData("LAN Sync base URL is missing host".to_string()))
}

pub(super) fn pair_target(
    device_id: Option<DeviceId>,
    device_name: Option<String>,
    base_urls: Vec<String>,
    spki_sha256: String,
) -> Result<LanPairTarget, DomainError> {
    let first = base_urls
        .first()
        .ok_or_else(|| DomainError::InvalidData("LAN Sync device has no address".to_string()))?;
    Ok(LanPairTarget {
        device_id,
        device_name,
        host: host_for_pairing_prompt(first)?,
        base_urls,
        spki_sha256,
    })
}

pub(super) fn default_lan_permissions() -> Permissions {
    Permissions {
        read: true,
        write: false,
        mirror_delete: true,
    }
}

pub(super) fn decode_device_pubkey_b64url(value: &str) -> Result<Vec<u8>, DomainError> {
    let public_key = URL_SAFE_NO_PAD
        .decode(value.as_bytes())
        .map_err(|error| DomainError::InvalidData(error.to_string()))?;
    if public_key.len() != 32 {
        return Err(DomainError::InvalidData(
            "LAN Sync device public key must be 32 bytes".to_string(),
        ));
    }

    Ok(public_key)
}

pub(super) fn device_pubkey_b64url(seed: &str) -> Result<String, DomainError> {
    ttsync_core::crypto::device_pubkey_b64url(seed)
        .map_err(|error| DomainError::InvalidData(error.to_string()))
}

pub(super) fn parse_device_id(device_id: &str) -> Result<DeviceId, DomainError> {
    DeviceId::new(device_id.to_string())
        .map_err(|error| DomainError::InvalidData(error.to_string()))
}

pub(super) fn parse_manual_address(address: &str) -> Result<String, DomainError> {
    let address = address.trim().trim_end_matches('/');
    let address = address.strip_prefix("https://").unwrap_or(address);
    let socket = address.parse::<std::net::SocketAddrV4>().map_err(|_| {
        DomainError::InvalidData(
            "Enter an IP address and port, for example 192.168.1.10:50000".to_string(),
        )
    })?;
    if socket.port() == 0
        || socket.ip().is_unspecified()
        || socket.ip().is_multicast()
        || socket.ip().is_broadcast()
    {
        return Err(DomainError::InvalidData(
            "Invalid LAN device address or port".to_string(),
        ));
    }
    Ok(format!("https://{socket}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_rejects_non_origin_values() {
        for value in [
            "http://127.0.0.1:50000",
            "https://127.0.0.1:50000/path",
            "https://127.0.0.1:50000?x=1",
            "https://127.0.0.1:50000#fragment",
            "https://user@127.0.0.1:50000",
        ] {
            assert!(matches!(
                validate_https_base_url(value),
                Err(DomainError::InvalidData(_))
            ));
        }
    }

    #[test]
    fn device_pubkey_requires_32_bytes() {
        let encoded = URL_SAFE_NO_PAD.encode([7u8; 32]);
        assert_eq!(
            decode_device_pubkey_b64url(&encoded).unwrap(),
            vec![7u8; 32]
        );

        let short = URL_SAFE_NO_PAD.encode([7u8; 31]);
        assert!(matches!(
            decode_device_pubkey_b64url(&short),
            Err(DomainError::InvalidData(_))
        ));
    }
}
