//! The opt-in update check (Settings → General → Updates).
//!
//! Pulsar has no updater: a newer version is installed by hand from the
//! Releases page. When the user turns the check on (or chooses "Check now"),
//! Pulsar asks GitHub for the latest published release, one HTTPS request
//! to [`LATEST_RELEASE_API`] carrying nothing but a `User-Agent`. Drafts and
//! pre-releases aren't "latest", so they are never offered. Nothing is
//! downloaded or installed; the result only links to the release page.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Where Pulsar is published. Opening links is limited to pages under it.
pub const RELEASES_PAGE: &str = "https://github.com/IntrixTheName/pulsar-music-library/releases";

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/IntrixTheName/pulsar-music-library/releases/latest";

const TIMEOUT: Duration = Duration::from_secs(15);

/// The result of a check.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// This build's version.
    pub current: String,
    /// The latest release's version, e.g. "0.5.0" (`None` when nothing is published).
    pub latest: Option<String>,
    /// `latest` is newer than `current`.
    pub newer: bool,
    /// The release's page (or the Releases page when nothing is published).
    pub url: String,
    /// When it was published (ISO 8601), if known.
    pub published_at: Option<String>,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    published_at: Option<String>,
}

/// The version in a release tag: `app-v0.5.0`, `v0.5.0` or `0.5.0` → `0.5.0`.
pub fn tag_version(tag: &str) -> &str {
    let tag = tag.trim();
    let tag = tag.strip_prefix("app-").unwrap_or(tag);
    tag.strip_prefix('v').or_else(|| tag.strip_prefix('V')).unwrap_or(tag)
}

/// `major.minor.patch` as numbers; a pre-release suffix (`-beta.1`) or build
/// metadata is ignored, and missing parts count as 0.
pub(crate) fn version_key(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

/// `latest` is a newer version than `current`. Unparseable versions are never newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (version_key(latest), version_key(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// A URL Pulsar may open for the user: the Releases page or a page under it.
pub fn is_release_url(url: &str) -> bool {
    url == RELEASES_PAGE || url.strip_prefix(RELEASES_PAGE).is_some_and(|rest| rest.starts_with('/'))
}

fn agent(current: &str) -> ureq::Agent {
    // The operating system's certificate store; no root list ships with Pulsar.
    let certs = rustls_native_certs::load_native_certs();
    for e in &certs.errors {
        log::warn!("update check: a system certificate couldn't be loaded: {e}");
    }
    let roots: Vec<ureq::tls::Certificate<'static>> =
        certs.certs.into_iter().map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned()).collect();
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::new_with_certs(&roots))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .user_agent(format!("Pulsar/{current}"))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// Ask GitHub for the latest release and compare it with `current`.
pub fn check(current: &str) -> AppResult<UpdateCheck> {
    check_at(LATEST_RELEASE_API, current)
}

fn check_at(api: &str, current: &str) -> AppResult<UpdateCheck> {
    let mut response = agent(current)
        .get(api)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| AppError::Other(format!("couldn't reach GitHub: {e}")))?;
    let status = response.status().as_u16();
    if status == 404 {
        // No published release yet.
        return Ok(UpdateCheck {
            current: current.to_string(),
            latest: None,
            newer: false,
            url: RELEASES_PAGE.to_string(),
            published_at: None,
        });
    }
    if status == 403 || status == 429 {
        return Err(AppError::Other("GitHub is limiting requests from this network; try again later".into()));
    }
    if status != 200 {
        return Err(AppError::Other(format!("GitHub answered with status {status}")));
    }
    let release: Release = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_json()
        .map_err(|e| AppError::Other(format!("GitHub's answer couldn't be read: {e}")))?;
    let latest = tag_version(&release.tag_name).to_string();
    let url = if is_release_url(&release.html_url) {
        release.html_url
    } else {
        RELEASES_PAGE.to_string()
    };
    let newer = is_newer(&latest, current);
    log::info!("update check: latest release {latest}, this is {current}{}", if newer { " (newer available)" } else { "" });
    Ok(UpdateCheck { current: current.to_string(), latest: Some(latest), newer, url, published_at: release.published_at })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_versions() {
        assert_eq!(tag_version("app-v0.5.0"), "0.5.0");
        assert_eq!(tag_version("v1.2.3"), "1.2.3");
        assert_eq!(tag_version("0.6.0"), "0.6.0");
        assert!(is_newer("0.5.0", "0.4.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(!is_newer("0.5.0", "0.5.0"));
        assert!(!is_newer("0.4.9", "0.5.0"));
        assert!(!is_newer("0.5.0-beta.1", "0.5.0"));
        assert!(!is_newer("garbage", "0.5.0"));
    }

    /// Reaches GitHub: `cargo test --lib updates -- --ignored`.
    #[test]
    #[ignore]
    fn live_check() {
        let result = check("0.0.1").expect("the check should reach GitHub");
        assert_eq!(result.current, "0.0.1");
        assert!(is_release_url(&result.url));
        if let Some(latest) = &result.latest {
            assert!(result.newer, "{latest} should be newer than 0.0.1");
        }
        // A public repository with releases: TLS and the JSON both work.
        let other = check_at("https://api.github.com/repos/tauri-apps/tauri/releases/latest", "0.0.1").unwrap();
        assert!(other.latest.is_some(), "{other:?}");
        // Not one of Pulsar's pages, so it falls back to the Releases page.
        assert_eq!(other.url, RELEASES_PAGE);
    }

    #[test]
    fn only_release_pages_open() {
        assert!(is_release_url(RELEASES_PAGE));
        assert!(is_release_url(&format!("{RELEASES_PAGE}/tag/app-v0.5.0")));
        assert!(!is_release_url(&format!("{RELEASES_PAGE}.evil.com/x")));
        assert!(!is_release_url("https://example.com/releases"));
    }
}
