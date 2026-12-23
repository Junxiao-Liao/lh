use rust_i18n::t;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use serde_json::{Map, Value as Json, json};
use tokio_util::sync::CancellationToken;

use crate::{
    extensions::manifest::SecretDecl,
    provider::CredentialStore,
    tools::{Action, Decision, EgressAction, ExecutionLocation, OutputFileId, OutputSpool},
};

use super::{
    effect::EffectContext,
    fetch_policy::{MAX_SPOOL_BYTES, extract_host, parse_options, redact, resolve_redirect},
    fetch_secrets::{SecretSubstitutionContext, SecretSubstitutionError, substitute_secrets},
};

pub use super::fetch_policy::{default_secret_env_var, extension_secret_provider_id};

static FETCH_SPOOL_SEQ: AtomicU64 = AtomicU64::new(1);
static FETCH_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn shared_fetch_client() -> &'static reqwest::Client {
    FETCH_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Some(Duration::from_secs(30)))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

struct HeaderEntry {
    name: String,
    value: String,
    sensitive: bool,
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
        .ok_or_else(|| t!(crate::extensions::strings::FETCH_URL_REQUIRED).to_string())?;
    let options = parse_options(items.get(1))?;

    let mut current_url = raw_url.trim().to_owned();
    let initial_host = extract_host(&current_url)?;
    let configured_base_host = context.configuration.as_ref().and_then(|shared| {
        let key = crate::extensions::config_keys::extension_config_key_name(
            extension_name,
            "base_url",
        );
        shared
            .get()
            .resolved_text(&key)
            .and_then(|base_url| extract_host(base_url).ok())
    });
    let mut secret_values: HashMap<String, String> = HashMap::new();
    let mut redacted_secrets: Vec<String> = Vec::new();

    let secret_context = SecretSubstitutionContext {
        extension_name,
        target_host: &initial_host,
        configured_base_host: configured_base_host.as_deref(),
        secrets,
        credentials,
    };
    current_url = substitute_secrets(
        &secret_context,
        &current_url,
        &mut secret_values,
        &mut redacted_secrets,
    )
    .await
    .map_err(SecretSubstitutionError::into_message)?
    .0;

    let mut headers = Vec::with_capacity(options.headers.len() + options.optional_headers.len());
    for (name, value) in options.headers {
        let (substituted, used_secret) = substitute_secrets(
            &secret_context,
            &value,
            &mut secret_values,
            &mut redacted_secrets,
        )
        .await
        .map_err(SecretSubstitutionError::into_message)?;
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
    for (name, value) in options.optional_headers {
        match substitute_secrets(
            &secret_context,
            &value,
            &mut secret_values,
            &mut redacted_secrets,
        )
        .await
        {
            Ok((substituted, used_secret)) => {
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
            Err(SecretSubstitutionError::Missing(_)) => {}
            Err(SecretSubstitutionError::Fatal(message)) => return Err(message),
        }
    }

    let mut method = options.method;
    let mut body = options.body;
    let mut redirects = 0usize;

    loop {
        if context.interrupt.load(Ordering::Relaxed) {
            return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string());
        }
        let host = extract_host(&current_url)?;
        let redacted_url = redact(&current_url, &redacted_secrets);
        let action = Action::Egress(EgressAction {
            host: host.clone(),
            command: Some(format!("{method} {redacted_url}")),
            location: ExecutionLocation::Host,
        });
        let decision = tokio::select! {
            biased;
            _ = context.cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
            decision = context.approver.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
        };
        match decision {
            Decision::Allowed { .. } => {}
            Decision::Denied { reason } => {
                return Err(t!(
                    crate::extensions::strings::FETCH_DENIED,
                    host = host.as_str(),
                    reason = reason.as_str()
                )
                .to_string());
            }
        }

        let seq = FETCH_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let spool_file_name = format!("ext-fetch-{}-{seq}.out", context.call_entry.0);
        let spool_rel_path =
            crate::project_state::session_output_recorded_path(&context.session_id, &spool_file_name);
        let spool_abs_path = crate::project_state::session_output_file(
            &context.workspace_root,
            &context.session_id,
            &spool_file_name,
        );

        let request_headers: Vec<(String, String)> = headers
            .iter()
            .map(|entry| (entry.name.clone(), entry.value.clone()))
            .collect();

        let outcome = perform_single_hop(HopRequest {
            url: &current_url,
            method: &method,
            headers: &request_headers,
            body: body.as_deref(),
            timeout_seconds: options.timeout_seconds,
            max_bytes: options.max_bytes,
            spool_path: &spool_abs_path,
            interrupt: &context.interrupt,
            cancel: &context.cancel,
        })
        .await
        .map_err(|error| redact(&error, &redacted_secrets))?;

        if let Some(location) = outcome.redirect_location {
            if redirects >= options.max_redirects {
                return Err(t!(
                    crate::extensions::strings::FETCH_MAX_REDIRECTS,
                    count = options.max_redirects.to_string()
                )
                .to_string());
            }
            let next_url = resolve_redirect(&current_url, &location)?;
            let next_host = extract_host(&next_url)?;
            if next_host != host {
                headers.retain(|entry| !entry.sensitive);
            }
            if matches!(outcome.status, 301..=303) && !matches!(method.as_str(), "GET" | "HEAD") {
                method = "GET".to_owned();
                body = None;
            }
            current_url = next_url;
            redirects += 1;
            continue;
        }

        let output_file = if let Some(spool) = outcome.spool {
            let output_file_id =
                OutputFileId::new(format!("ext-fetch-{}-{seq}", context.call_entry.0))
                    .map_err(|error| error.to_string())?;
            let recorded = spool
                .finish(
                    context.output,
                    &output_file_id,
                    &spool_rel_path,
                    context.now,
                )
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

struct HopRequest<'a> {
    url: &'a str,
    method: &'a str,
    headers: &'a [(String, String)],
    body: Option<&'a str>,
    timeout_seconds: u64,
    max_bytes: usize,
    spool_path: &'a Path,
    interrupt: &'a AtomicBool,
    cancel: &'a CancellationToken,
}

async fn perform_single_hop(request: HopRequest<'_>) -> Result<HopOutcome, String> {
    let HopRequest {
        url,
        method,
        headers,
        body,
        timeout_seconds,
        max_bytes,
        spool_path,
        interrupt,
        cancel,
    } = request;
    let client = shared_fetch_client();
    let req_method = match method {
        "GET" => reqwest::Method::GET,
        "HEAD" => reqwest::Method::HEAD,
        "DELETE" => reqwest::Method::DELETE,
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        other => {
            return Err(t!(
                crate::extensions::strings::FETCH_UNSUPPORTED_METHOD,
                method = other
            )
            .to_string());
        }
    };
    let mut req = client
        .request(req_method, url)
        .timeout(Duration::from_secs(timeout_seconds));
    for (name, value) in headers {
        req = req.header(name.as_str(), value.as_str());
    }
    if let Some(payload) = body {
        req = req.body(payload.to_owned());
    }
    let mut response = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
        response = req.send() => response.map_err(|error| {
            t!(crate::extensions::strings::FETCH_TRANSPORT_ERROR, error = error.to_string()).to_string()
        })?,
    };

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

    let mut preview = Vec::new();
    let mut spool: Option<OutputSpool> = None;
    let mut total_bytes: u64 = 0;
    let mut truncated = false;

    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
            chunk = response.chunk() => chunk.map_err(|error| {
                t!(crate::extensions::strings::FETCH_READ_ERROR, error = error.to_string()).to_string()
            })?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        if interrupt.load(Ordering::Relaxed) {
            return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string());
        }
        let read = chunk.len();
        if read == 0 {
            continue;
        }
        total_bytes = total_bytes.saturating_add(read as u64);

        if let Some(active_spool) = spool.as_mut() {
            let remaining_disk = MAX_SPOOL_BYTES.saturating_sub(active_spool.byte_count());
            if remaining_disk > 0 {
                let to_write = (read as u64).min(remaining_disk) as usize;
                active_spool.write(&chunk[..to_write]).map_err(|error| {
                    t!(
                        crate::extensions::strings::FETCH_SPOOL_WRITE_ERROR,
                        error = error.to_string()
                    )
                    .to_string()
                })?;
            }
            continue;
        }

        if preview.len() + read <= max_bytes {
            preview.extend_from_slice(&chunk);
        } else {
            truncated = true;
            let room = max_bytes.saturating_sub(preview.len());
            if room > 0 {
                preview.extend_from_slice(&chunk[..room]);
            }
            let mut created = OutputSpool::create(spool_path).map_err(|error| {
                t!(
                    crate::extensions::strings::FETCH_SPOOL_CREATE_ERROR,
                    error = error.to_string()
                )
                .to_string()
            })?;
            created.write(&preview).map_err(|error| {
                t!(
                    crate::extensions::strings::FETCH_SPOOL_WRITE_ERROR,
                    error = error.to_string()
                )
                .to_string()
            })?;
            if room < read {
                let remaining = &chunk[room..];
                let remaining_disk = MAX_SPOOL_BYTES.saturating_sub(created.byte_count());
                let to_write = (remaining.len() as u64).min(remaining_disk) as usize;
                created.write(&remaining[..to_write]).map_err(|error| {
                    t!(
                        crate::extensions::strings::FETCH_SPOOL_WRITE_ERROR,
                        error = error.to_string()
                    )
                    .to_string()
                })?;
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
