use rust_i18n::t;
use serde_json::Value as Json;

pub(super) const DEFAULT_MAX_BYTES: usize = 512 * 1024;
pub(super) const MAX_IN_MEMORY_BYTES: usize = 1024 * 1024;
pub(super) const DEFAULT_MAX_SPOOL_BYTES: u64 = crate::store::DEFAULT_EXTERNAL_SPOOL_BYTES;
pub(super) const MAX_SPOOL_BYTES_CAP: u64 = crate::store::MAX_EXTERNAL_SPOOL_BYTES;
pub(super) const DEFAULT_TIMEOUT_SECONDS: u64 = 30;
pub(super) const MAX_TIMEOUT_SECONDS: u64 = 120;
pub(super) const DEFAULT_MAX_REDIRECTS: usize = 5;
pub(super) const MAX_REDIRECTS_CAP: usize = 10;

pub(super) struct FetchOptions {
    pub(super) method: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) optional_headers: Vec<(String, String)>,
    pub(super) body: Option<String>,
    pub(super) max_bytes: usize,
    pub(super) max_spool_bytes: u64,
    pub(super) timeout_seconds: u64,
    pub(super) max_redirects: usize,
}

pub(super) fn parse_options(value: Option<&Json>) -> Result<FetchOptions, String> {
    let mut method = "GET".to_owned();
    let mut headers = Vec::new();
    let mut optional_headers = Vec::new();
    let mut body = None;
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut max_spool_bytes = DEFAULT_MAX_SPOOL_BYTES;
    let mut timeout_seconds = DEFAULT_TIMEOUT_SECONDS;
    let mut max_redirects = DEFAULT_MAX_REDIRECTS;

    if let Some(Json::Object(map)) = value {
        if let Some(m) = map.get("method").and_then(Json::as_str) {
            method = m.trim().to_ascii_uppercase();
        }
        if let Some(Json::Object(hdrs)) = map.get("headers") {
            for (k, v) in hdrs {
                let text = v.as_str().ok_or_else(|| {
                    t!(
                        crate::extensions::strings::FETCH_HEADER_TYPE,
                        name = k.as_str()
                    )
                    .to_string()
                })?;
                headers.push((k.clone(), text.to_owned()));
            }
        }
        if let Some(Json::Object(hdrs)) = map.get("optional_headers") {
            for (k, v) in hdrs {
                let text = v.as_str().ok_or_else(|| {
                    t!(
                        crate::extensions::strings::FETCH_HEADER_TYPE,
                        name = k.as_str()
                    )
                    .to_string()
                })?;
                optional_headers.push((k.clone(), text.to_owned()));
            }
        }
        if let Some(raw_body) = map.get("body").filter(|v| !v.is_null()) {
            body = Some(match raw_body {
                Json::String(text) => text.clone(),
                other => other.to_string(),
            });
        }
        if let Some(limit) = map.get("max_bytes").and_then(Json::as_u64) {
            max_bytes = (limit as usize).clamp(1, MAX_IN_MEMORY_BYTES);
        }
        if let Some(limit) = map.get("max_spool_bytes").and_then(Json::as_u64) {
            max_spool_bytes = limit.clamp(1, MAX_SPOOL_BYTES_CAP);
        }
        if let Some(timeout) = map.get("timeout_seconds").and_then(Json::as_u64) {
            timeout_seconds = timeout.clamp(1, MAX_TIMEOUT_SECONDS);
        }
        if let Some(limit) = map.get("max_redirects").and_then(Json::as_u64) {
            max_redirects = (limit as usize).min(MAX_REDIRECTS_CAP);
        }
    }

    Ok(FetchOptions {
        method,
        headers,
        optional_headers,
        body,
        max_bytes,
        max_spool_bytes,
        timeout_seconds,
        max_redirects,
    })
}

pub(crate) fn extract_host(raw_url: &str) -> Result<String, String> {
    let (scheme, rest) = raw_url.split_once("://").ok_or_else(|| {
        t!(
            crate::extensions::strings::FETCH_SCHEME_MISSING,
            url = raw_url
        )
        .to_string()
    })?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(t!(
            crate::extensions::strings::FETCH_SCHEME_UNSUPPORTED,
            scheme = scheme
        )
        .to_string());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split_once(']').map(|(h, _)| h).ok_or_else(|| {
            t!(
                crate::extensions::strings::FETCH_INVALID_IPV6,
                url = raw_url
            )
            .to_string()
        })?
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err(t!(
            crate::extensions::strings::FETCH_HOST_MISSING,
            url = raw_url
        )
        .to_string());
    }
    Ok(host)
}

pub(super) fn resolve_redirect(base_url: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_owned());
    }
    let (scheme, rest) = base_url
        .split_once("://")
        .ok_or_else(|| t!(crate::extensions::strings::FETCH_INVALID_BASE_URL).to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if location.starts_with("//") {
        return Ok(format!("{scheme}:{location}"));
    }
    if location.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{location}"));
    }
    let base_without_query = base_url.split(['?', '#']).next().unwrap_or(base_url);
    let prefix = match base_without_query.rfind('/') {
        Some(idx) if idx >= scheme.len() + 3 => &base_without_query[..=idx],
        _ => return Ok(format!("{scheme}://{authority}/{location}")),
    };
    Ok(format!("{prefix}{location}"))
}

pub fn extension_secret_provider_id(extension_name: &str) -> String {
    format!("ext:{extension_name}")
}

pub fn default_secret_env_var(extension_name: &str, secret_name: &str) -> String {
    format!(
        "LH_SECRET_{}_{}",
        extension_name.to_ascii_uppercase().replace('-', "_"),
        secret_name.to_ascii_uppercase().replace('-', "_")
    )
}

pub(super) fn host_matches_allowlist(
    target_host: &str,
    allowed: &[String],
    configured_base_host: Option<&str>,
) -> bool {
    let target = target_host.to_ascii_lowercase();
    allowed.iter().any(|pattern| {
        let pattern = pattern.to_ascii_lowercase();
        if pattern == "$base_url" {
            configured_base_host.is_some_and(|base| base.eq_ignore_ascii_case(&target))
        } else if let Some(suffix) = pattern.strip_prefix("*.") {
            target == suffix || target.ends_with(&format!(".{suffix}"))
        } else {
            target == pattern
        }
    })
}

pub(super) fn redact(text: &str, secrets: &[String]) -> String {
    let mut output = text.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            output = output.replace(secret, "<redacted>");
        }
    }
    output
}
