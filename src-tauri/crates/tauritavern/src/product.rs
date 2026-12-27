use tt_contracts::host::HostPlatform;
use tt_domain::models::update::UpdateChannel;

use crate::platform::identity::HOST_IDENTITY;

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const USER_AGENT: &str = concat!("VeridisTavern/", env!("CARGO_PKG_VERSION"));
pub(crate) const APP_UPDATES_ENABLED: bool = match HOST_IDENTITY.platform {
    HostPlatform::Windows | HostPlatform::Macos | HostPlatform::Android | HostPlatform::Ios => true,
    HostPlatform::Linux | HostPlatform::Ohos => false,
};
/// How the AI Horde identifies a client: `name:version:contact`.
pub(crate) const HORDE_CLIENT_AGENT: &str = concat!(
    "VeridisTavern:",
    env!("CARGO_PKG_VERSION"),
    ":https://github.com/The-Veridis-Lion/VeridisTavern"
);
pub(crate) const GIT_REVISION: &str = env!("TAURITAVERN_GIT_REVISION");
pub(crate) const GIT_BRANCH: &str = env!("TAURITAVERN_GIT_BRANCH");

pub(crate) fn optional_build_value(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

pub(crate) fn default_update_channel() -> UpdateChannel {
    UpdateChannel::Stable
}
