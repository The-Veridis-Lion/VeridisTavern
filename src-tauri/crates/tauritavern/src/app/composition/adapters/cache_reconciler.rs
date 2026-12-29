use std::sync::Arc;

use async_trait::async_trait;

use tt_application::dto::chat_history_dto::ChatHistoryLocator;
use tt_application::services::character_service::CharacterService;
use tt_application::services::chat_history_coordinator::ChatHistoryCoordinator;
use tt_application::services::chat_service::ChatService;
use tt_application::services::group_chat_service::GroupChatService;
use tt_application::services::group_service::GroupService;
use tt_application::services::mcp_service::McpService;
use tt_application::services::secret_service::SecretService;
use tt_application::services::settings_service::SettingsService;
use tt_contracts::continuity::ContinuityStatus;
use tt_domain::errors::DomainError;
use tt_ports::continuity::ContinuityEvents;
use tt_ports::sync::DataChangeReconciler;

pub(in crate::app::composition) struct ServiceCacheReconciler {
    pub(in crate::app::composition) continuity_events: Arc<dyn ContinuityEvents>,
    pub(in crate::app::composition) character_service: Arc<CharacterService>,
    pub(in crate::app::composition) chat_service: Arc<ChatService>,
    pub(in crate::app::composition) group_chat_service: Arc<GroupChatService>,
    pub(in crate::app::composition) group_service: Arc<GroupService>,
    pub(in crate::app::composition) secret_service: Arc<SecretService>,
    pub(in crate::app::composition) settings_service: Arc<SettingsService>,
    pub(in crate::app::composition) mcp_service: Arc<McpService>,
    pub(in crate::app::composition) chat_history_coordinator: Arc<ChatHistoryCoordinator>,
}

#[async_trait]
impl ContinuityEvents for ServiceCacheReconciler {
    fn status(&self, status: ContinuityStatus) {
        self.continuity_events.status(status);
    }

    async fn changed(&self, paths: Vec<String>) -> Result<(), DomainError> {
        if paths.is_empty() {
            return Ok(());
        }
        // Invalidate only affected pending backups. The repository owns one
        // chat cache shared across all JSONL files, so clear it once per batch.
        let mut chats_changed = false;
        let mut cards_changed = false;
        let mut groups_changed = false;
        let mut settings_changed = false;
        for path in &paths {
            if let Some((character_id, file_name)) = path
                .strip_prefix("chats/")
                .and_then(|file| file.strip_suffix(".jsonl"))
                .and_then(|file| file.split_once('/'))
            {
                chats_changed = true;
                self.chat_history_coordinator
                    .invalidate(&ChatHistoryLocator::Character {
                        character_id: character_id.into(),
                        file_name: file_name.into(),
                    })
                    .await;
            } else if path.starts_with("characters/") && path.ends_with(".png") {
                cards_changed = true;
            } else if let Some(chat_id) = path
                .strip_prefix("group chats/")
                .and_then(|p| p.strip_suffix(".jsonl"))
            {
                groups_changed = true;
                self.chat_history_coordinator
                    .invalidate(&ChatHistoryLocator::Group {
                        chat_id: chat_id.into(),
                    })
                    .await;
            } else if path.starts_with("groups/") {
                groups_changed = true;
            } else if path.starts_with("settings/") || path.starts_with("User Avatars/") {
                settings_changed = true;
            }
        }
        if chats_changed {
            self.chat_service.clear_cache().await?;
        }
        if cards_changed {
            self.character_service.clear_cache().await?;
        }
        if groups_changed {
            self.group_chat_service.clear_cache().await?;
            self.group_service.clear_cache().await?;
        }
        if settings_changed {
            self.settings_service.reload().await?;
        }
        self.continuity_events.changed(paths).await
    }
}

#[async_trait]
impl DataChangeReconciler for ServiceCacheReconciler {
    async fn reconcile(&self, reason: &str) -> Result<(), DomainError> {
        tracing::info!(
            reason = reason,
            "Refreshing runtime caches after external data change"
        );

        self.chat_history_coordinator.invalidate_all_pending().await;
        self.mcp_service.clear_catalog_memory();

        self.character_service.clear_cache().await?;
        self.chat_service.clear_cache().await?;
        self.group_chat_service.clear_cache().await?;
        self.group_service.clear_cache().await?;
        self.secret_service.clear_cache().await?;
        self.settings_service.reload().await?;

        Ok(())
    }
}
