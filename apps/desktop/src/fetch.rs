//! Flux's own HTTPS requests (extension packages, filter lists). They take the same global proxy as the
//! pages and fail when it cannot be used: never a direct connection the user did not ask for.
use std::{sync::OnceLock, time::Duration};

static PROXY: OnceLock<Option<String>> = OnceLock::new();

/// Set once at startup, like the browser's own proxy (a change applies after a restart).
pub fn set_proxy(p: Option<String>) {
    let _ = PROXY.set(p);
}

pub fn agent(total: Duration) -> Result<ureq::Agent, String> {
    let proxy = proxy_for(PROXY.get().cloned().flatten().as_deref())?;
    Ok(ureq::Agent::config_builder()
        // Only a debug build that a test points at its own server may do without (update.rs).
        .https_only(!cfg!(debug_assertions) || std::env::var_os("FLUX_UPDATE_TEST").is_none())
        .proxy(proxy) // None also ignores the proxy environment variables, which pages do not follow
        // A dead connection fails quickly; a slow one may take its time.
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_global(Some(total))
        .build()
        .into())
}

/// For requests the user sends to an API (api.rs): plain http too, every answer as it is, and no redirect without us.
/// `proxy`: the one of a session, before the global one.
pub fn api_agent(
    total: Duration,
    proxy: Option<&str>,
    any_cert: bool,
    family: ureq::config::IpFamily,
) -> Result<ureq::Agent, String> {
    let proxy = proxy_for(proxy.or(PROXY.get().cloned().flatten().as_deref()))?;
    // A proxy may be reached over either.
    let family = match proxy {
        Some(_) => ureq::config::IpFamily::Any,
        None => family,
    };
    let tls = ureq::tls::TlsConfig::builder()
        .disable_verification(any_cert)
        .build();
    Ok(ureq::Agent::config_builder()
        .proxy(proxy)
        .tls_config(tls)
        .ip_family(family)
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .allow_non_standard_methods(true)
        .timeout_global(Some(total))
        .build()
        .into())
}

fn proxy_for(p: Option<&str>) -> Result<Option<ureq::Proxy>, String> {
    let Some(p) = p else { return Ok(None) };
    let p = crate::model::valid_proxy(p).map_err(|_| "The global proxy address is not valid")?;
    if p.starts_with("socks") {
        return Err("Not available through a SOCKS proxy; use an http:// proxy".into());
    }
    ureq::Proxy::new(&p)
        .map(Some)
        .map_err(|_| "The global proxy cannot be used".into())
}

#[cfg(test)]
mod tests {
    use super::proxy_for;

    #[test]
    fn a_proxy_is_used_or_refused_but_never_skipped() {
        assert!(proxy_for(None).unwrap().is_none());
        assert!(proxy_for(Some("http://127.0.0.1:3128")).unwrap().is_some());
        for bad in ["", "8080", "http://h", "socks5://127.0.0.1:1080"] {
            assert!(proxy_for(Some(bad)).is_err(), "{bad}");
        }
    }
}
