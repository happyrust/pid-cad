//! Native downloads go directly to the selected service. Public integrations
//! are opt-in. A drawing is input data, never authority to choose a server.
#![cfg(not(target_arch = "wasm32"))]

use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

pub(crate) const PUBLIC_DISABLED: &str = "未启用公网服务，已跳过联网请求。";

pub(crate) fn public_enabled() -> bool {
    std::env::var_os("AUTOPID_PUBLIC_HTTP").is_some_and(|value| value == "1")
}

pub(crate) fn require_public() -> Result<(), String> {
    if public_enabled() {
        Ok(())
    } else {
        Err(PUBLIC_DISABLED.to_owned())
    }
}

// Shared by the existing manual font source and the image loader. The legacy
// empty font source selects GitHub's API. Deny it before resolution by default.
pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    make_agent(timeout, false)
}

// Only the opt-in marketplace needs release-asset redirects.
pub(crate) fn public_agent(timeout: Duration) -> ureq::Agent {
    make_agent(timeout, true)
}

fn make_agent(timeout: Duration, marketplace: bool) -> ureq::Agent {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .tls_config(tls)
        .proxy(None)
        .max_redirects(0);
    if marketplace && public_enabled() {
        config.max_redirects(10).build().into()
    } else {
        config.middleware(guard_download).build().into()
    }
}

fn blocked_download(uri: &ureq::http::Uri) -> bool {
    uri.host().is_some_and(|host| {
        host.trim_end_matches('.')
            .eq_ignore_ascii_case("api.github.com")
    }) && !public_enabled()
}

fn guard_download(
    request: ureq::http::Request<ureq::SendBody>,
    next: ureq::middleware::MiddlewareNext,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    if blocked_download(request.uri()) {
        return Err(ureq::Error::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            PUBLIC_DISABLED,
        )));
    }
    let response = next.handle(request)?;
    // max_redirects(0) alone returns the 3xx body as a successful response.
    if response.status().is_redirection() {
        return Err(ureq::Error::RedirectFailed);
    }
    Ok(response)
}

// Use the same canonical URL for the comparison and the actual GET. In
// particular, never pass a differently parsed authority to the HTTP client.
pub(crate) fn image_url(raw: &str, configured: Option<&str>) -> Option<url::Url> {
    fn parse(value: &str) -> Option<url::Url> {
        if value.contains('\\') || value.chars().any(char::is_control) {
            return None;
        }
        let parsed = url::Url::parse(value).ok()?;
        (matches!(parsed.scheme(), "http" | "https")
            && parsed.host().is_some()
            && parsed.username().is_empty()
            && parsed.password().is_none())
        .then_some(parsed)
    }
    let configured = configured?.trim();
    let (scheme, authority) = configured.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || authority
            .strip_suffix('/')
            .unwrap_or(authority)
            .contains(['/', '@', '?', '#'])
    {
        return None;
    }
    let origin = parse(configured)?;
    if origin.path() != "/" || origin.query().is_some() || origin.fragment().is_some() {
        return None;
    }
    let mut target = parse(raw)?;
    target.set_fragment(None);
    (origin.origin() == target.origin()).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_uses_platform_verifier_without_disabling_tls() {
        let agent = agent(Duration::from_secs(1));
        let tls = agent.config().tls_config();

        assert!(matches!(tls.root_certs(), &RootCerts::PlatformVerifier));
        assert!(!tls.disable_verification());
        assert!(agent.config().proxy().is_none());
        assert_eq!(agent.config().max_redirects(), 0);
    }
}

#[cfg(test)]
mod offline;
