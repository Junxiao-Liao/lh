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
    project_state::project_state_paths,
    provider::{CredentialStore, network_failure_reason},
    store::SpoolCap,
    tools::{
        Action, Decision, EgressAction, ExecutionLocation, OutputFileId, OutputSpool, WebRequest,
    },
};

use super::{
    effect::EffectContext,
    fetch_policy::{extract_host, parse_options, redact, resolve_redirect},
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

pub(crate) async fn execute_fetch(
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
    let (mut current_url, mut headers, redacted_secrets) = prepare_fetch_secrets(
        extension_name,
        secrets,
        credentials,
        context,
        raw_url.trim(),
        RawFetchHeaders {
            required: options.headers,
            optional: options.optional_headers,
        },
    )
    .await?;

    let mut method = options.method;
    let mut body = options.body;
    let mut redirects = 0usize;

    loop {
        if context.interrupt.load(Ordering::Relaxed) {
            return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string());
        }
        let host = extract_host(&current_url)?;
        let redacted_url = redact(&current_url, &redacted_secrets);
        let request = match &body {
            Some(body) => format!(
                "{method} {redacted_url}\n\n{}",
                redact(body, &redacted_secrets)
            ),
            None => format!("{method} {redacted_url}"),
        };
        let web_request = context.web_request(&method, redacted_url);
        authorize_egress(context, &host, request, web_request).await?;

        let seq = FETCH_SPOOL_SEQ.fetch_add(1, Ordering::Relaxed);
        let spool_file_name = format!("ext-fetch-{}-{seq}.out", context.call_entry.0);
        let spool_rel_path = crate::project_state::session_output_recorded_path(
            &context.session_id,
            &spool_file_name,
        );
        let spool_abs_path = crate::project_state::session_output_file(
            &context.workspace_root,
            &context.session_id,
            &spool_file_name,
        );
        let request_headers: Vec<(String, String)> = headers
            .iter()
            .map(|entry| (entry.name.clone(), entry.value.clone()))
            .collect();

        let mut outcome = perform_single_hop(HopRequest {
            url: &current_url,
            method: &method,
            headers: &request_headers,
            body: body.as_deref(),
            timeout_seconds: options.timeout_seconds,
            max_bytes: options.max_bytes,
            max_spool_bytes: options.max_spool_bytes,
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
            if extract_host(&next_url)? != host {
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

        let spool = outcome.spool.take();
        let output_file = finish_fetch_spool(context, seq, &spool_rel_path, spool).await?;
        let final_url = redact(&current_url, &redacted_secrets);
        return Ok(build_fetch_response(outcome, &final_url, output_file));
    }
}

struct RawFetchHeaders {
    required: Vec<(String, String)>,
    optional: Vec<(String, String)>,
}

async fn prepare_fetch_secrets(
    extension_name: &str,
    secrets: &[SecretDecl],
    credentials: Option<&CredentialStore>,
    context: &EffectContext<'_>,
    initial_url: &str,
    raw_headers: RawFetchHeaders,
) -> Result<(String, Vec<HeaderEntry>, Vec<String>), String> {
    let initial_host = extract_host(initial_url)?;
    let configured_base_host = context.configuration.as_ref().and_then(|shared| {
        let key =
            crate::extensions::config_keys::extension_config_key_name(extension_name, "base_url");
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
    let current_url = substitute_secrets(
        &secret_context,
        initial_url,
        &mut secret_values,
        &mut redacted_secrets,
    )
    .await
    .map_err(SecretSubstitutionError::into_message)?
    .0;
    let headers = resolve_fetch_headers(
        &secret_context,
        raw_headers.required,
        raw_headers.optional,
        &mut secret_values,
        &mut redacted_secrets,
    )
    .await?;
    Ok((current_url, headers, redacted_secrets))
}

fn is_sensitive_header(name: &str, used_secret: bool) -> bool {
    used_secret
        || name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("proxy-authorization")
        || name.eq_ignore_ascii_case("cookie")
}

async fn resolve_fetch_headers(
    secret_context: &SecretSubstitutionContext<'_>,
    required: Vec<(String, String)>,
    optional: Vec<(String, String)>,
    secret_values: &mut HashMap<String, String>,
    redacted_secrets: &mut Vec<String>,
) -> Result<Vec<HeaderEntry>, String> {
    let mut headers = Vec::with_capacity(required.len() + optional.len());
    for (name, value) in required {
        let (substituted, used_secret) =
            substitute_secrets(secret_context, &value, secret_values, redacted_secrets)
                .await
                .map_err(SecretSubstitutionError::into_message)?;
        headers.push(HeaderEntry {
            sensitive: is_sensitive_header(&name, used_secret),
            name,
            value: substituted,
        });
    }
    for (name, value) in optional {
        match substitute_secrets(secret_context, &value, secret_values, redacted_secrets).await {
            Ok((substituted, used_secret)) => headers.push(HeaderEntry {
                sensitive: is_sensitive_header(&name, used_secret),
                name,
                value: substituted,
            }),
            Err(SecretSubstitutionError::Missing(_)) => {}
            Err(SecretSubstitutionError::Fatal(message)) => return Err(message),
        }
    }
    Ok(headers)
}

async fn authorize_egress(
    context: &EffectContext<'_>,
    host: &str,
    request: String,
    web_request: Option<WebRequest>,
) -> Result<(), String> {
    let action = Action::Egress(EgressAction {
        host: host.to_owned(),
        command: Some(request),
        web_request,
        location: ExecutionLocation::Host,
    });
    let decision = tokio::select! {
        biased;
        _ = context.cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
        decision = context.approver.authorize(&action, context.call_entry, context.now, &context.cancel) => decision,
    };
    match decision {
        Decision::Allowed { .. } => Ok(()),
        Decision::Denied { reason } => Err(t!(
            crate::extensions::strings::FETCH_DENIED,
            host = host,
            reason = reason.as_str()
        )
        .to_string()),
    }
}

async fn finish_fetch_spool(
    context: &EffectContext<'_>,
    seq: u64,
    spool_rel_path: &str,
    spool: Option<OutputSpool>,
) -> Result<Option<String>, String> {
    let Some(spool) = spool else {
        return Ok(None);
    };
    let output_file_id = OutputFileId::new(format!("ext-fetch-{}-{seq}", context.call_entry.0))
        .map_err(|error| error.to_string())?;
    let recorded = spool
        .finish(context.output, &output_file_id, spool_rel_path, context.now)
        .await
        .map_err(|error| error.to_string())?;
    let readable = recorded.resolved_in(&project_state_paths(&context.workspace_root));
    Ok(Some(readable.path))
}

fn build_fetch_response(outcome: HopOutcome, final_url: &str, output_file: Option<String>) -> Json {
    let mut response_obj = Map::new();
    response_obj.insert("status".to_owned(), json!(outcome.status));
    response_obj.insert("final_url".to_owned(), json!(final_url));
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
    Json::Object(response_obj)
}

struct HopRequest<'a> {
    url: &'a str,
    method: &'a str,
    headers: &'a [(String, String)],
    body: Option<&'a str>,
    timeout_seconds: u64,
    max_bytes: usize,
    max_spool_bytes: u64,
    spool_path: &'a Path,
    interrupt: &'a AtomicBool,
    cancel: &'a CancellationToken,
}

fn parse_http_method(method: &str) -> Result<reqwest::Method, String> {
    match method {
        "GET" => Ok(reqwest::Method::GET),
        "HEAD" => Ok(reqwest::Method::HEAD),
        "DELETE" => Ok(reqwest::Method::DELETE),
        "POST" => Ok(reqwest::Method::POST),
        "PUT" => Ok(reqwest::Method::PUT),
        "PATCH" => Ok(reqwest::Method::PATCH),
        other => Err(t!(
            crate::extensions::strings::FETCH_UNSUPPORTED_METHOD,
            method = other
        )
        .to_string()),
    }
}

fn spool_write_error(error: impl std::fmt::Display) -> String {
    t!(
        crate::extensions::strings::FETCH_SPOOL_WRITE_ERROR,
        error = error.to_string()
    )
    .to_string()
}

async fn perform_single_hop(request: HopRequest<'_>) -> Result<HopOutcome, String> {
    let client = shared_fetch_client();
    let req_method = parse_http_method(request.method)?;
    let mut req = client
        .request(req_method, request.url)
        .timeout(Duration::from_secs(request.timeout_seconds));
    for (name, value) in request.headers {
        req = req.header(name.as_str(), value.as_str());
    }
    if let Some(payload) = request.body {
        req = req.body(payload.to_owned());
    }
    let mut response = tokio::select! {
        biased;
        _ = request.cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
        response = req.send() => response.map_err(|error| {
            t!(crate::extensions::strings::FETCH_TRANSPORT_ERROR, error = network_failure_reason(error)).to_string()
        })?,
    };

    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let resp_headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|text| (name.as_str().to_ascii_lowercase(), text.to_owned()))
        })
        .collect();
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

    let (body, truncated, bytes_read, spool) = read_hop_body(&mut response, &request).await?;
    Ok(HopOutcome {
        status,
        content_type,
        headers: resp_headers,
        body,
        truncated,
        bytes_read,
        redirect_location: None,
        spool,
    })
}

async fn read_hop_body(
    response: &mut reqwest::Response,
    request: &HopRequest<'_>,
) -> Result<(String, bool, u64, Option<OutputSpool>), String> {
    let mut preview = Vec::new();
    let mut spool: Option<OutputSpool> = None;
    let mut total_bytes: u64 = 0;
    let mut truncated = false;

    loop {
        let chunk = tokio::select! {
            biased;
            _ = request.cancel.cancelled() => return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string()),
            chunk = response.chunk() => chunk.map_err(|error| {
                t!(crate::extensions::strings::FETCH_READ_ERROR, error = network_failure_reason(error)).to_string()
            })?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        if request.interrupt.load(Ordering::Relaxed) {
            return Err(t!(crate::extensions::strings::FETCH_INTERRUPTED).to_string());
        }
        let read = chunk.len();
        if read == 0 {
            continue;
        }
        total_bytes = total_bytes.saturating_add(read as u64);

        if let Some(active_spool) = spool.as_mut() {
            active_spool.write(&chunk).map_err(spool_write_error)?;
            continue;
        }
        if preview.len() + read <= request.max_bytes {
            preview.extend_from_slice(&chunk);
            continue;
        }
        truncated = true;
        let room = request.max_bytes.saturating_sub(preview.len());
        if let Some(head) = chunk.get(..room)
            && !head.is_empty()
        {
            preview.extend_from_slice(head);
        }
        let mut created = OutputSpool::create_with_cap(
            request.spool_path,
            SpoolCap::external(request.max_spool_bytes),
        )
        .map_err(|error| {
            t!(
                crate::extensions::strings::FETCH_SPOOL_CREATE_ERROR,
                error = error.to_string()
            )
            .to_string()
        })?;
        created.write(&preview).map_err(spool_write_error)?;
        if let Some(tail) = chunk.get(room..)
            && !tail.is_empty()
        {
            created.write(tail).map_err(spool_write_error)?;
        }
        spool = Some(created);
    }

    let body = String::from_utf8_lossy(&preview).into_owned();
    Ok((body, truncated, total_bytes, spool))
}
