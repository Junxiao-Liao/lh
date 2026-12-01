use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::{Map, Value as Json, json};

use crate::{
    extensions::manifest::SecretDecl,
    provider::{Credential, CredentialStore},
    tools::{Action, Decision, EgressAction, ExecutionLocation, OutputFileId, OutputSpool},
};

use super::effect::EffectContext;

const DEFAULT_MAX_BYTES: usize = 512 * 1024;
const MAX_IN_MEMORY_BYTES: usize = 1024 * 1024;
const MAX_SPOOL_BYTES: u64 = 32 * 1024 * 1024;
const DEFAULT_TIMEOUT_SECONDS: u64 = 30;
const MAX_TIMEOUT_SECONDS: u64 = 120;
const DEFAULT_MAX_REDIRECTS: usize = 5;
const MAX_REDIRECTS_CAP: usize = 10;

static FETCH_SPOOL_SEQ: AtomicU64 = AtomicU64::new(1);

struct FetchOptions {
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    max_bytes: usize,
    timeout_seconds: u64,
    max_redirects: usize,
}

struct HeaderEntry {
    name: String,
    value: String,
    sensitive: bool,
}

pub async fn execute_fetch(
    extension_name: &str,
    secrets: &[SecretDecl],
    credentials: Option<&CredentialStore>,
    context: &EffectContext<'_>,
    items: &[Json],
) -> Result<Json, String> {
    let raw_url = items
        .first()
        .and_then(Json::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "fetch requires a non-empty URL string".to_owned())?;
    let options = parse_options(items.get(1))?;

    let mut current_url = raw_url.trim().to_owned();
    let initial_host = extract_host(&current_url)?;
    let mut secret_values: HashMap<String, String> = HashMap::new();
    let mut redacted_secrets: Vec<String> = Vec::new();

    current_url = substitute_secrets(
        extension_name,
        &initial_host,
        &current_url,
        secrets,
        credentials,
        &mut secret_values,
        &mut redacted_secrets,
    )
    .await?
    .0;

    let mut headers = Vec::with_capacity(options.headers.len());
    for (name, value) in options.headers {
        let (substituted, used_secret) = substitute_secrets(
            extension_name,
            &initial_host,
            &value,
            secrets,
            credentials,
            &mut secret_values,
            &mut redacted_secrets,
        )
        .await?;
        let sensitive = used_secret
            || name.eq_ignore_ascii_case("authorization")
            || name.eq_ignore_ascii_case("proxy-authorization")
            || name.eq_ignore_ascii_case("cookie");
        headers.push(HeaderEntry {
            name,
            value: substituted,
            sensitive,
        });
    }

    let mut method = options.method;
    let mut body = options.body;
    let mut redirects = 0usize;

    loop {
        if context.interrupt.load(Ordering::Relaxed) {
            return Err("fetch interrupted".to_owned());
        }
        let host = extract_host(&current_url)?;
        let action = Action::Egress(EgressAction {
            host: host.clone(),
            location: ExecutionLocation::Host,
        });
        match context
            .approver
            .authorize(&action, context.call_entry, context.now)
            .await
        {
            Decision::Allowed { .. } => {}
            Decision::Denied { reason } => {
                return Err(format!("fetch denied for {host}: {reason}"));
            }
        }

        let seq = FETCH_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let spool_file_name = format!("ext-fetch-{}-{seq}.out", context.call_entry.0);
        let spool_rel_path = format!(
            ".agents/sessions/{}/output/{spool_file_name}",
            context.session_id
        );
        let spool_abs_path = context.workspace_root.join(&spool_rel_path);

        let request_url = current_url.clone();
        let request_method = method.clone();
        let request_headers: Vec<(String, String)> = headers
            .iter()
            .map(|entry| (entry.name.clone(), entry.value.clone()))
            .collect();
        let request_body = body.clone();
        let timeout_seconds = options.timeout_seconds;
        let max_bytes = options.max_bytes;
        let interrupt = Arc::clone(&context.interrupt);
        let spool_path_clone = spool_abs_path.clone();

        let outcome = tokio::task::spawn_blocking(move || {
            perform_single_hop(
                &request_url,
                &request_method,
                &request_headers,
                request_body.as_deref(),
                timeout_seconds,
                max_bytes,
                &spool_path_clone,
                &interrupt,
            )
        })
        .await
        .map_err(|error| redact(&error.to_string(), &redacted_secrets))?
        .map_err(|error| redact(&error, &redacted_secrets))?;

        if let Some(location) = outcome.redirect_location {
            if redirects >= options.max_redirects {
                return Err(format!(
                    "fetch exceeded maximum redirects ({})",
                    options.max_redirects
                ));
            }
            let next_url = resolve_redirect(&current_url, &location)?;
            let next_host = extract_host(&next_url)?;
            if next_host != host {
                headers.retain(|entry| !entry.sensitive);
            }
            if matches!(outcome.status, 301..=303)
                && !matches!(method.as_str(), "GET" | "HEAD")
            {
                method = "GET".to_owned();
                body = None;
            }
            current_url = next_url;
            redirects += 1;
            continue;
        }

        let output_file = if let Some(spool) = outcome.spool {
            let output_file_id = OutputFileId::new(format!(
                "ext-fetch-{}-{seq}",
                context.call_entry.0
            ))
            .map_err(|error| error.to_string())?;
            let recorded = spool
                .finish(context.output, &output_file_id, &spool_rel_path, context.now)
                .await
                .map_err(|error| error.to_string())?;
            Some(recorded.path)
        } else {
            None
        };

        let mut response_obj = Map::new();
        response_obj.insert("status".to_owned(), json!(outcome.status));
        response_obj.insert(
            "final_url".to_owned(),
            json!(redact(&current_url, &redacted_secrets)),
        );
        response_obj.insert("content_type".to_owned(), json!(outcome.content_type));
        let mut header_map = Map::new();
        for (name, value) in outcome.headers {
            header_map.insert(name, json!(value));
        }
        response_obj.insert("headers".to_owned(), Json::Object(header_map));
        response_obj.insert("body".to_owned(), json!(outcome.body));
        response_obj.insert("truncated".to_owned(), json!(outcome.truncated));
        response_obj.insert("bytes_read".to_owned(), json!(outcome.bytes_read));
        if let Some(path) = output_file {
            response_obj.insert("output_file".to_owned(), json!(path));
        }
        return Ok(Json::Object(response_obj));
    }
}

struct HopOutcome {
    status: u16,
    content_type: String,
    headers: Vec<(String, String)>,
    body: String,
    truncated: bool,
    bytes_read: u64,
    redirect_location: Option<String>,
    spool: Option<OutputSpool>,
}

#[allow(clippy::too_many_arguments)]
fn perform_single_hop(
    url: &str,
    method: &str,
    headers: &[(String, String)],
    body: Option<&str>,
    timeout_seconds: u64,
    max_bytes: usize,
    spool_path: &Path,
    interrupt: &AtomicBool,
) -> Result<HopOutcome, String> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(timeout_seconds)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let response = match method {
        "GET" => {
            let mut req = agent.get(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            req.call()
        }
        "HEAD" => {
            let mut req = agent.head(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            req.call()
        }
        "DELETE" => {
            let mut req = agent.delete(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            req.call()
        }
        "POST" => {
            let mut req = agent.post(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            match body {
                Some(payload) => req.send(payload),
                None => req.send_empty(),
            }
        }
        "PUT" => {
            let mut req = agent.put(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            match body {
                Some(payload) => req.send(payload),
                None => req.send_empty(),
            }
        }
        "PATCH" => {
            let mut req = agent.patch(url);
            for (name, value) in headers {
                req = req.header(name.as_str(), value.as_str());
            }
            match body {
                Some(payload) => req.send(payload),
                None => req.send_empty(),
            }
        }
        other => return Err(format!("unsupported HTTP method {other}")),
    }
    .map_err(|error| format!("fetch transport error: {error}"))?;

    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let mut resp_headers = Vec::new();
    for (name, value) in response.headers().iter() {
        if let Ok(text) = value.to_str() {
            resp_headers.push((name.as_str().to_ascii_lowercase(), text.to_owned()));
        }
    }
    if matches!(status, 301 | 302 | 303 | 307 | 308)
        && let Some(location) = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
    {
        return Ok(HopOutcome {
            status,
            content_type,
            headers: resp_headers,
            body: String::new(),
            truncated: false,
            bytes_read: 0,
            redirect_location: Some(location.to_owned()),
            spool: None,
        });
    }

    let mut reader = response.into_body().into_reader();
    let mut preview = Vec::new();
    let mut spool: Option<OutputSpool> = None;
    let mut total_bytes: u64 = 0;
    let mut truncated = false;
    let mut buffer = [0u8; 8192];

    loop {
        if interrupt.load(Ordering::Relaxed) {
            return Err("fetch interrupted".to_owned());
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("fetch read error: {error}"))?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        total_bytes = total_bytes.saturating_add(read as u64);

        if let Some(active_spool) = spool.as_mut() {
            let remaining_disk = MAX_SPOOL_BYTES.saturating_sub(active_spool.byte_count());
            if remaining_disk > 0 {
                let to_write = (read as u64).min(remaining_disk) as usize;
                active_spool
                    .write(&chunk[..to_write])
                    .map_err(|error| format!("fetch spool write error: {error}"))?;
            }
            continue;
        }

        if preview.len() + read <= max_bytes {
            preview.extend_from_slice(chunk);
        } else {
            truncated = true;
            let room = max_bytes.saturating_sub(preview.len());
            if room > 0 {
                preview.extend_from_slice(&chunk[..room]);
            }
            let mut created = OutputSpool::create(spool_path)
                .map_err(|error| format!("fetch spool create error: {error}"))?;
            created
                .write(&preview)
                .map_err(|error| format!("fetch spool write error: {error}"))?;
            if room < read {
                let remaining = &chunk[room..];
                let remaining_disk = MAX_SPOOL_BYTES.saturating_sub(created.byte_count());
                let to_write = (remaining.len() as u64).min(remaining_disk) as usize;
                created
                    .write(&remaining[..to_write])
                    .map_err(|error| format!("fetch spool write error: {error}"))?;
            }
            spool = Some(created);
        }
    }

    let body = String::from_utf8_lossy(&preview).into_owned();
    Ok(HopOutcome {
        status,
        content_type,
        headers: resp_headers,
        body,
        truncated,
        bytes_read: total_bytes,
        redirect_location: None,
        spool,
    })
}

fn parse_options(value: Option<&Json>) -> Result<FetchOptions, String> {
    let mut method = "GET".to_owned();
    let mut headers = Vec::new();
    let mut body = None;
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut timeout_seconds = DEFAULT_TIMEOUT_SECONDS;
    let mut max_redirects = DEFAULT_MAX_REDIRECTS;

    if let Some(Json::Object(map)) = value {
        if let Some(m) = map.get("method").and_then(Json::as_str) {
            method = m.trim().to_ascii_uppercase();
        }
        if let Some(Json::Object(hdrs)) = map.get("headers") {
            for (k, v) in hdrs {
                let text = v
                    .as_str()
                    .ok_or_else(|| format!("fetch header {k} must be a string"))?;
                headers.push((k.clone(), text.to_owned()));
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
        body,
        max_bytes,
        timeout_seconds,
        max_redirects,
    })
}

pub(crate) fn extract_host(raw_url: &str) -> Result<String, String> {
    let (scheme, rest) = raw_url
        .split_once("://")
        .ok_or_else(|| format!("fetch URL must include http:// or https:// scheme: {raw_url}"))?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(format!("fetch supports only http and https schemes, got {scheme}"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, hp)| hp)
        .unwrap_or(authority);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed
            .split_once(']')
            .map(|(h, _)| h)
            .ok_or_else(|| format!("invalid IPv6 host in URL {raw_url}"))?
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() {
        return Err(format!("fetch URL has no host: {raw_url}"));
    }
    Ok(host)
}

fn resolve_redirect(base_url: &str, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_owned());
    }
    let (scheme, rest) = base_url
        .split_once("://")
        .ok_or_else(|| "invalid base URL".to_owned())?;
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

async fn substitute_secrets(
    extension_name: &str,
    target_host: &str,
    input: &str,
    secrets: &[SecretDecl],
    credentials: Option<&CredentialStore>,
    cache: &mut HashMap<String, String>,
    redacted: &mut Vec<String>,
) -> Result<(String, bool), String> {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;
    let mut substituted = false;

    while let Some(start) = rest.find("{{secret:") {
        result.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{{secret:".len()..];
        let Some(end) = after_prefix.find("}}") else {
            return Err("unclosed {{secret:...}} placeholder".to_owned());
        };
        let secret_name = after_prefix[..end].trim();
        let decl = secrets
            .iter()
            .find(|decl| decl.name == secret_name)
            .ok_or_else(|| {
                format!(
                    "extension {extension_name} referenced undeclared secret {secret_name}"
                )
            })?;
        if !host_matches_allowlist(target_host, &decl.hosts) {
            return Err(format!(
                "secret {secret_name} is not allowed for host {target_host}"
            ));
        }
        let secret_value = if let Some(cached) = cache.get(secret_name) {
            cached.clone()
        } else {
            let resolved = resolve_extension_secret(extension_name, decl, credentials).await?;
            if !resolved.is_empty() && !redacted.iter().any(|existing| existing == &resolved) {
                redacted.push(resolved.clone());
            }
            cache.insert(secret_name.to_owned(), resolved.clone());
            resolved
        };
        result.push_str(&secret_value);
        substituted = true;
        rest = &after_prefix[end + 2..];
    }
    result.push_str(rest);
    Ok((result, substituted))
}

async fn resolve_extension_secret(
    extension_name: &str,
    decl: &SecretDecl,
    credentials: Option<&CredentialStore>,
) -> Result<String, String> {
    let store_provider = extension_secret_provider_id(extension_name);
    if let Some(store) = credentials
        && let Ok(Some(Credential::ApiKey { api_key })) =
            store.get(&store_provider, &decl.name).await
    {
        return Ok(api_key.expose().to_owned());
    }
    let env_name = decl
        .env_var
        .clone()
        .unwrap_or_else(|| default_secret_env_var(extension_name, &decl.name));
    if let Ok(value) = std::env::var(&env_name)
        && !value.is_empty()
    {
        return Ok(value);
    }
    Err(format!(
        "secret {} for extension {extension_name} is not configured (set in auth store or {env_name})",
        decl.name
    ))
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

fn host_matches_allowlist(target_host: &str, allowed: &[String]) -> bool {
    let target = target_host.to_ascii_lowercase();
    allowed.iter().any(|pattern| {
        let pattern = pattern.to_ascii_lowercase();
        if let Some(suffix) = pattern.strip_prefix("*.") {
            target == suffix || target.ends_with(&format!(".{suffix}"))
        } else {
            target == pattern
        }
    })
}

fn redact(text: &str, secrets: &[String]) -> String {
    let mut output = text.to_owned();
    for secret in secrets {
        if !secret.is_empty() {
            output = output.replace(secret, "<redacted>");
        }
    }
    output
}
