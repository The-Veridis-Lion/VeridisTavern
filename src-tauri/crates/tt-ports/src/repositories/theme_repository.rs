use async_trait::async_trait;
use tt_domain::errors::DomainError;
use tt_domain::models::theme::Theme;

/// Repository interface for managing themes
#[async_trait]
pub trait ThemeRepository: Send + Sync {
    async fn get_theme(&self, name: &str) -> Result<Option<serde_json::Value>, DomainError>;

    /// Save a theme
    async fn save_theme(&self, theme: &Theme) -> Result<(), DomainError>;

    /// Delete a theme
    async fn delete_theme(&self, name: &str) -> Result<(), DomainError>;
}
