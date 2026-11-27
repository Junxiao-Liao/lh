use std::collections::BTreeSet;

pub fn normalize_host(raw: &str) -> Option<String> {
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

pub fn extract_hosts(command: &str) -> Vec<String> {
    let mut hosts = BTreeSet::new();
    for token in command.split(|c: char| c.is_whitespace() || "\"'`<>|;(){}".contains(c)) {
        if let Some(host) = url_host(token) {
            hosts.insert(host);
        } else if let Some(host) = git_scp_host(token) {
            hosts.insert(host);
        }
    }
    hosts.into_iter().collect()
}

fn url_host(token: &str) -> Option<String> {
    let scheme_end = token.find("://")?;
    let scheme = &token[..scheme_end];
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        return None;
    }
    let parsed = url::Url::parse(token).ok()?;
    normalize_host(parsed.host_str()?)
}

fn git_scp_host(token: &str) -> Option<String> {
    if token.contains("://") {
        return None;
    }
    let (before_colon, _) = token.split_once(':')?;
    if before_colon.contains('/') {
        return None;
    }
    let host = before_colon.rsplit_once('@').map_or(before_colon, |(_, h)| h);
    normalize_host(host)
}
