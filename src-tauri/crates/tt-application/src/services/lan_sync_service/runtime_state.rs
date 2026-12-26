use tokio::sync::Mutex;
use ttsync_contract::sync::SyncMode;

#[derive(Default)]
pub struct LanSyncRuntimeState {
    sync_mode_override: Mutex<Option<SyncMode>>,
    pairing_code: Mutex<Option<Code>>,
}

impl LanSyncRuntimeState {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_sync_mode_override(&self) -> Option<SyncMode> {
        *self.sync_mode_override.lock().await
    }

    pub async fn set_sync_mode_override(&self, mode: Option<SyncMode>) {
        *self.sync_mode_override.lock().await = mode;
    }
}

use rand::RngExt;
use std::time::{Duration, Instant};
use tt_domain::errors::DomainError;

const LIFETIME: Duration = Duration::from_secs(300);
struct Code {
    value: String,
    created: Instant,
    remaining: u8,
}

pub(super) fn invalid_code() -> DomainError {
    DomainError::AuthenticationError("Invalid or expired pairing code".into())
}

pub(super) fn validate_code(code: &str) -> Result<(), DomainError> {
    if code.len() == 6 && code.bytes().all(|d| d.is_ascii_digit()) {
        Ok(())
    } else {
        Err(invalid_code())
    }
}

impl LanSyncRuntimeState {
    pub(super) async fn issue_code(&self) -> (String, u64) {
        let mut slot = self.pairing_code.lock().await;
        let value = loop {
            let value = format!("{:06}", rand::rng().random_range(0..1_000_000u32));
            if slot.as_ref().is_none_or(|old| old.value != value) {
                break value;
            }
        };
        *slot = Some(Code {
            value: value.clone(),
            created: Instant::now(),
            remaining: 5,
        });
        (value, super::now_ms() + LIFETIME.as_millis() as u64)
    }
    pub(super) async fn clear_code(&self) {
        *self.pairing_code.lock().await = None;
    }
    pub(super) async fn consume_code(&self, supplied: &str) -> Result<(), DomainError> {
        validate_code(supplied)?;
        // Consume before displaying consent. Concurrent attempts cannot reuse a
        // grant while the owner is still deciding whether to accept the device.
        let mut slot = self.pairing_code.lock().await;
        let mut active = slot.take().ok_or_else(invalid_code)?;
        if active.created.elapsed() >= LIFETIME {
            return Err(invalid_code());
        }
        if active.value != supplied {
            active.remaining -= 1;
            if active.remaining != 0 {
                *slot = Some(active);
            }
            return Err(invalid_code());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn code_rotation_expiry_lockout_and_single_use() {
        let s = LanSyncRuntimeState::new();
        let (old, _) = s.issue_code().await;
        let (new, _) = s.issue_code().await;
        assert!(s.consume_code(&old).await.is_err());
        let (a, b) = tokio::join!(s.consume_code(&new), s.consume_code(&new));
        assert_ne!(a.is_ok(), b.is_ok());
        let (code, _) = s.issue_code().await;
        s.pairing_code.lock().await.as_mut().unwrap().created -= LIFETIME;
        assert!(s.consume_code(&code).await.is_err());
        let (code, _) = s.issue_code().await;
        let wrong = if code == "123456" { "123457" } else { "123456" };
        for _ in 0..5 {
            assert!(s.consume_code(wrong).await.is_err());
        }
        assert!(s.consume_code(&code).await.is_err());
        let (code, _) = s.issue_code().await;
        s.clear_code().await;
        assert!(s.consume_code(&code).await.is_err());
    }
}
