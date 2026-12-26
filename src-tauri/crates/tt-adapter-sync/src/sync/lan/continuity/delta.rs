//! Reuse unchanged message bytes. The header (including metadata) and
//! the mutable last turn are not prerequisites for a prefix match.
use super::{DomainError, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prefix {
    len: usize,
    hash: String,
}

pub(super) fn digest(bytes: &[u8]) -> String {
    {
        use std::fmt::Write;
        Sha256::digest(bytes)
            .iter()
            .fold(String::with_capacity(64), |mut s, b| {
                write!(&mut s, "{b:02x}").unwrap();
                s
            })
    }
}

fn split(data: &[u8]) -> Option<(&[u8], &[u8])> {
    Some(data.split_at(data.iter().position(|&b| b == b'\n')? + 1))
}

pub(super) fn prefix(local: &[u8]) -> Option<Prefix> {
    let (_, body) = split(local)?;
    let last = body.iter().rposition(|c| !matches!(c, b'\r' | b'\n'))?;
    let len = body[..last].iter().rposition(|&c| c == b'\n')? + 1;
    Some(Prefix {
        len,
        hash: digest(&body[..len]),
    })
}

pub(super) fn encode(data: Vec<u8>, prefix: Option<&Prefix>) -> Vec<u8> {
    if let Some(p) = prefix
        && let Some((header, body)) = split(&data)
        && let Some(known) = body.get(..p.len)
        && p.len > 4
        && digest(known) == p.hash
    {
        let mut out = Vec::with_capacity(5 + data.len() - p.len);
        out.push(1);
        out.extend_from_slice(&(header.len() as u32).to_be_bytes());
        out.extend_from_slice(header);
        out.extend_from_slice(&body[p.len..]);
        return out;
    }
    let mut out = Vec::with_capacity(data.len() + 1);
    out.push(0);
    out.extend_from_slice(&data);
    out
}

pub(super) fn decode(
    raw: Vec<u8>,
    local: &[u8],
    prefix: Option<&Prefix>,
    expected: &str,
) -> Result<Vec<u8>> {
    let invalid = || DomainError::InvalidData("Invalid continuity file".into());
    let restored = match raw.first() {
        Some(0) => raw[1..].to_vec(),
        Some(1) if raw.len() >= 5 => {
            let offset = 5 + u32::from_be_bytes(raw[1..5].try_into().unwrap()) as usize;
            let known = prefix.ok_or_else(invalid)?;
            if offset > raw.len() || raw.len() - 5 + known.len > 128 * 1024 * 1024 {
                return Err(invalid());
            }
            let (_, body) = split(local).ok_or_else(invalid)?;
            [
                &raw[5..offset],
                body.get(..known.len).ok_or_else(invalid)?,
                &raw[offset..],
            ]
            .concat()
        }
        _ => return Err(invalid()),
    };
    if restored.len() > 128 * 1024 * 1024 || digest(&restored) != expected {
        return Err(invalid());
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reuses_long_history_even_when_metadata_changes() {
        let body = "a long message\n".repeat(1000);
        let local = format!("header\n{body}old\n");
        let edited = format!("new header\n{body}new\nplus\n");
        let prefix = prefix(local.as_bytes()).unwrap();
        let bytes = encode(edited.as_bytes().to_vec(), Some(&prefix));
        assert!(bytes.len() < 45);
        assert_eq!(
            decode(
                bytes,
                local.as_bytes(),
                Some(&prefix),
                &digest(edited.as_bytes())
            )
            .unwrap(),
            edited.as_bytes()
        );
        let other = b"different\nhistory".to_vec();
        let full = encode(other.clone(), Some(&prefix));
        assert_eq!(full[0], 0);
        assert!(decode(full, local.as_bytes(), Some(&prefix), "wrong").is_err());
    }
}
