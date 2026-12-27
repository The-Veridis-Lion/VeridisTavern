use async_trait::async_trait;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;

use crate::platform::identity::HOST_IDENTITY;
use tt_adapter_http::github::classify_github_rate_limit;
use tt_adapter_http::{HttpClientPool, HttpClientProfile, upstream};
use tt_contracts::host::HostPlatform;
use tt_domain::errors::DomainError;
use tt_domain::models::update::{ReleaseInfo, UpdateChannel, UpdatePackage};
use tt_ports::repositories::update_repository::UpdateRepository;

const GITHUB_API_LATEST_RELEASE: &str =
    "https://api.github.com/repos/The-Veridis-Lion/VeridisTavern/releases/latest";
const GITHUB_API_CANARY_RELEASE: &str =
    "https://api.github.com/repos/The-Veridis-Lion/VeridisTavern/releases/tags/Canary";
const GITHUB_API_CANARY_COMMIT: &str =
    "https://api.github.com/repos/The-Veridis-Lion/VeridisTavern/commits/Canary";

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    state: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubCommit {
    sha: String,
}

pub struct GitHubUpdateRepository {
    http_clients: Arc<HttpClientPool>,
}

impl GitHubUpdateRepository {
    pub fn new(http_clients: Arc<HttpClientPool>) -> Self {
        Self { http_clients }
    }

    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, DomainError> {
        let client = self.http_clients.client(HttpClientProfile::Default)?;
        let response = client
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(upstream::request_failure)?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if let Some(domain_error) = classify_github_rate_limit(status, &body) {
                return Err(domain_error);
            }

            let snippet = body.trim();
            let suffix = if snippet.is_empty() {
                String::new()
            } else {
                format!(" ({snippet})")
            };

            return Err(DomainError::InternalError(format!(
                "GitHub API error: HTTP {}{}",
                status, suffix
            )));
        }

        let body = upstream::read_body(response).await?;
        serde_json::from_slice(&body).map_err(|error| {
            DomainError::InternalError(format!("Failed to parse GitHub response: {error}"))
        })
    }
}

#[async_trait]
impl UpdateRepository for GitHubUpdateRepository {
    async fn get_release(&self, channel: UpdateChannel) -> Result<ReleaseInfo, DomainError> {
        let response: GitHubRelease = self
            .get_json(match channel {
                UpdateChannel::Stable => GITHUB_API_LATEST_RELEASE,
                UpdateChannel::Canary => GITHUB_API_CANARY_RELEASE,
            })
            .await?;

        match channel {
            UpdateChannel::Stable if response.prerelease => {
                return Err(DomainError::InvalidData(
                    "Stable update endpoint returned a prerelease".to_string(),
                ));
            }
            UpdateChannel::Canary if !response.prerelease => {
                return Err(DomainError::InvalidData(
                    "Canary update endpoint returned a stable release".to_string(),
                ));
            }
            _ => {}
        }

        let version =
            (channel == UpdateChannel::Stable).then(|| parse_version_from_tag(&response.tag_name));
        let package = version.as_deref().and_then(|version| {
            select_package(
                &response,
                version,
                HOST_IDENTITY.platform,
                std::env::consts::ARCH,
                cfg!(target_abi = "sim"),
            )
        });
        let source_revision = if channel == UpdateChannel::Canary {
            Some(
                self.get_json::<GitHubCommit>(GITHUB_API_CANARY_COMMIT)
                    .await?
                    .sha,
            )
        } else {
            None
        };

        Ok(ReleaseInfo {
            tag_name: response.tag_name,
            version,
            source_revision,
            name: response.name.unwrap_or_default(),
            body: response.body.unwrap_or_default(),
            html_url: response.html_url,
            prerelease: response.prerelease,
            published_at: response.published_at.unwrap_or_default(),
            package,
        })
    }
}

fn select_package(
    release: &GitHubRelease,
    version: &str,
    platform: HostPlatform,
    arch: &str,
    simulator: bool,
) -> Option<UpdatePackage> {
    let suffixes: &[&str] = match platform {
        HostPlatform::Windows => match arch {
            "x86_64" => &["Windows-x64-Setup.exe"],
            "aarch64" => &["Windows-arm64-Setup.exe"],
            _ => &[],
        },
        HostPlatform::Macos => match arch {
            "x86_64" => &["macOS-Universal.dmg", "macOS-x64.dmg"],
            "aarch64" => &["macOS-Universal.dmg", "macOS-arm64.dmg"],
            _ => &[],
        },
        HostPlatform::Android => match arch {
            "aarch64" => &["Android-arm64-v8a.apk"],
            "x86_64" => &["Android-x86_64.apk"],
            _ => &[],
        },
        HostPlatform::Ios if arch == "aarch64" && !simulator => &["iPhone.ipa"],
        HostPlatform::Ios | HostPlatform::Linux | HostPlatform::Ohos => &[],
    };

    suffixes.iter().find_map(|suffix| {
        let name = format!("VeridisTavern-{version}-{suffix}");
        let expected_url = format!(
            "https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/{}/{name}",
            release.tag_name
        );
        release
            .assets
            .iter()
            .find(|asset| {
                asset.name == name
                    && asset.state == "uploaded"
                    && asset.browser_download_url == expected_url
            })
            .map(|asset| UpdatePackage {
                name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
            })
    })
}

fn parse_version_from_tag(tag: &str) -> String {
    let tag = tag.trim();
    let Some(start) = tag.find(|c: char| c.is_ascii_digit()) else {
        return tag.to_string();
    };

    let candidate = &tag[start..];
    let end = candidate
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(candidate.len());
    candidate[..end].to_string()
}

#[cfg(test)]
mod tests {
    use super::{GitHubRelease, parse_version_from_tag, select_package};
    use serde_json::json;
    use tt_contracts::host::HostPlatform;

    #[test]
    fn mobile_auto_branch_suffix_keeps_release_version() {
        assert_eq!(
            parse_version_from_tag("mobile-auto-v1.4.0-next-2.0.0"),
            "1.4.0"
        );
    }

    #[test]
    fn current_release_selects_only_the_installer_for_the_running_app() {
        use HostPlatform::{Android, Ios, Macos, Windows};

        let names = [
            "VeridisTavern-1.0.3-Windows-x64-Setup.exe",
            "VeridisTavern-1.0.3-macOS-Universal.dmg",
            "VeridisTavern-1.0.3-Android-arm64-v8a.apk",
            "VeridisTavern-1.0.3-iPhone.ipa",
            "VeridisTavern-1.0.3-Android-x86_64-debug.apk",
            "VeridisTavern-1.0.3-Windows-arm64-Setup.exe.sha256",
        ];
        let release: GitHubRelease = serde_json::from_value(json!({
            "tag_name": "v1.0.3",
            "prerelease": false,
            "html_url": "https://github.com/The-Veridis-Lion/VeridisTavern/releases/tag/v1.0.3",
            "assets": names.map(|name| json!({
                "name": name,
                "state": "uploaded",
                "browser_download_url": format!(
                    "https://github.com/The-Veridis-Lion/VeridisTavern/releases/download/v1.0.3/{name}"
                )
            })),
        }))
        .unwrap();

        for (platform, arch, simulator, expected) in [
            (Windows, "x86_64", false, Some(names[0])),
            (Windows, "aarch64", false, None),
            (Macos, "x86_64", false, Some(names[1])),
            (Macos, "aarch64", false, Some(names[1])),
            (Android, "aarch64", false, Some(names[2])),
            (Android, "x86_64", false, None),
            (Ios, "aarch64", false, Some(names[3])),
            (Ios, "aarch64", true, None),
        ] {
            let package = select_package(&release, "1.0.3", platform, arch, simulator);
            assert_eq!(
                package.as_ref().map(|package| package.name.as_str()),
                expected
            );
        }
    }
}
