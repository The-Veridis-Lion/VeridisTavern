use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArchiveAction {
    Status,
    Allow,
    Revoke,
    Copy,
    Transfer,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveReport {
    pub allowed: bool,
    pub transferred: usize,
    pub reused: usize,
    pub retained: usize,
    pub conflicts: usize,
    pub freed_bytes: u64,
    pub issue: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContinuitySelection {
    pub device_ids: Vec<String>,
    pub chats: bool,
    pub characters: bool,
    #[serde(default)]
    pub worlds: bool,
    #[serde(default)]
    pub dataset_ids: Vec<String>,
}

impl Default for ContinuitySelection {
    fn default() -> Self {
        Self {
            device_ids: Vec::new(),
            chats: true,
            characters: true,
            worlds: false,
            dataset_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuityStatus {
    pub enabled: bool,
    pub state: String,
    pub last_sync_ms: Option<u64>,
    #[serde(flatten)]
    pub selection: ContinuitySelection,
}
