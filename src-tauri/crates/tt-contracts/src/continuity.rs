use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContinuitySelection {
    pub device_ids: Vec<String>,
    pub chats: bool,
    pub characters: bool,
}

impl Default for ContinuitySelection {
    fn default() -> Self {
        Self {
            device_ids: Vec::new(),
            chats: true,
            characters: true,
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
