use std::collections::{BTreeSet, VecDeque};

pub(super) fn normalize_host(raw: &str) -> Option<String> {
    let host = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = host.rsplit_once(':').map_or(host.as_str(), |(name, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) && !port.is_empty() {
            name
        } else {
            host.as_str()
        }
    });
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return Some(host.to_owned());
    }
    let valid = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    });
    valid.then(|| host.to_owned())
}

pub(super) fn extract_hosts(command: &str) -> Vec<String> {
    let stripped = strip_heredocs(command);
    let mut hosts = BTreeSet::new();
    for token in stripped.split(|c: char| c.is_whitespace() || "\"'`<>|;(){}[]".contains(c)) {
        if let Some(host) = url_host(token) {
            hosts.insert(host);
        } else if let Some(host) = git_scp_host(token) {
            hosts.insert(host);
        }
    }
    hosts.into_iter().collect()
}

fn normalize_remote_host(raw: &str) -> Option<String> {
    let host = normalize_host(raw)?;
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return None;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        if ip.is_loopback() || ip.is_unspecified() {
            return None;
        }
        return Some(host);
    }
    let (_, tld) = host.rsplit_once('.')?;
    if tld.len() < 2 || !tld.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(host)
}

fn is_network_scheme(scheme: &str) -> bool {
    matches!(
        scheme,
        "http"
            | "https"
            | "git"
            | "ssh"
            | "ftp"
            | "ftps"
            | "sftp"
            | "rsync"
            | "ws"
            | "wss"
            | "svn"
            | "postgres"
            | "postgresql"
            | "mysql"
            | "redis"
            | "rediss"
            | "mongodb"
            | "mongodb+srv"
            | "amqp"
            | "amqps"
            | "grpc"
            | "grpcs"
            | "smtp"
            | "smtps"
            | "ldap"
            | "ldaps"
            | "s3"
            | "gs"
            | "oci"
            | "docker"
            | "tcp"
            | "tls"
    )
}

fn strip_heredocs(command: &str) -> String {
    let mut output = String::with_capacity(command.len());
    let mut pending: VecDeque<(String, bool)> = VecDeque::new();
    for raw_line in command.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some((delimiter, strip_tabs)) = pending.front() {
            let candidate = if *strip_tabs {
                line.trim_start_matches('\t')
            } else {
                line
            };
            if candidate == delimiter {
                pending.pop_front();
            }
            continue;
        }
        collect_heredoc_delimiters(line, &mut pending);
        output.push_str(line);
        output.push('\n');
    }
    output
}

fn collect_heredoc_delimiters(line: &str, pending: &mut VecDeque<(String, bool)>) {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    while let Some(&byte) = bytes.get(index) {
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        if in_single {
            if byte == b'\'' {
                in_single = false;
            }
            index += 1;
            continue;
        }
        if in_double {
            if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_double = false;
            }
            index += 1;
            continue;
        }
        match byte {
            b'\\' => {
                escaped = true;
                index += 1;
            }
            b'\'' => {
                in_single = true;
                index += 1;
            }
            b'"' => {
                in_double = true;
                index += 1;
            }
            b'#' if index
                .checked_sub(1)
                .and_then(|prev| bytes.get(prev))
                .is_none_or(|prev| matches!(prev, b' ' | b'\t' | b';' | b'&' | b'|' | b'(')) =>
            {
                break;
            }
            b'<' if bytes.get(index + 1) == Some(&b'<') => {
                if bytes.get(index + 2) == Some(&b'<') {
                    index += 3;
                    continue;
                }
                index += 2;
                let strip_tabs = if bytes.get(index) == Some(&b'-') {
                    index += 1;
                    true
                } else {
                    false
                };
                while bytes
                    .get(index)
                    .is_some_and(|candidate| matches!(candidate, b' ' | b'\t'))
                {
                    index += 1;
                }
                let (delimiter, next_index) = parse_heredoc_delimiter(line, index);
                if !delimiter.is_empty() {
                    pending.push_back((delimiter, strip_tabs));
                }
                index = next_index;
            }
            _ => {
                index += 1;
            }
        }
    }
}

fn parse_heredoc_delimiter(line: &str, start: usize) -> (String, usize) {
    let mut delimiter = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut consumed = 0usize;
    for (offset, ch) in line.get(start..).unwrap_or("").char_indices() {
        let next_consumed = offset + ch.len_utf8();
        if escaped {
            delimiter.push(ch);
            escaped = false;
            consumed = next_consumed;
            continue;
        }
        if in_single {
            consumed = next_consumed;
            if ch == '\'' {
                in_single = false;
            } else {
                delimiter.push(ch);
            }
            continue;
        }
        if in_double {
            consumed = next_consumed;
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            } else {
                delimiter.push(ch);
            }
            continue;
        }
        if matches!(ch, ' ' | '\t' | ';' | '&' | '|' | '(' | ')' | '<' | '>') {
            break;
        }
        consumed = next_consumed;
        match ch {
            '\\' => escaped = true,
            '\'' => in_single = true,
            '"' => in_double = true,
            _ => delimiter.push(ch),
        }
    }
    (delimiter, start + consumed)
}

fn url_host(token: &str) -> Option<String> {
    let raw_scheme_end = token.find("://")?;
    let candidate = match token
        .get(..raw_scheme_end)
        .and_then(|prefix| prefix.rfind('='))
    {
        Some(eq) => token.get(eq + 1..)?,
        None => token,
    };
    let scheme_end = candidate.find("://")?;
    let scheme = candidate.get(..scheme_end)?.to_ascii_lowercase();
    if !is_network_scheme(&scheme) {
        return None;
    }
    let parsed = url::Url::parse(candidate).ok()?;
    normalize_remote_host(parsed.host_str()?)
}

fn git_scp_host(token: &str) -> Option<String> {
    if token.contains("://") {
        return None;
    }
    let raw_colon = token.find(':')?;
    let candidate = match token.get(..raw_colon).and_then(|prefix| prefix.rfind('=')) {
        Some(eq) => token.get(eq + 1..)?,
        None => token,
    };
    let (before_colon, after_colon) = candidate.split_once(':')?;
    if after_colon.is_empty()
        || after_colon.starts_with(':')
        || after_colon.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    if before_colon.contains('/') {
        return None;
    }
    let (user, raw_host) = before_colon.split_once('@')?;
    if user.is_empty()
        || raw_host.contains('@')
        || !user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return None;
    }
    normalize_remote_host(raw_host)
}
