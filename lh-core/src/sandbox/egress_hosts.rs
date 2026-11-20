//! Destination-host extraction from a command's text. The bundled sandbox
//! reviews egress before dispatch: every host a command names is authorized
//! through the gate and added to the guest's allowlist. Extraction is a pure
//! scan for URL and git-remote forms; it is deliberately conservative, and a
//! host it cannot see fails closed in the guest rather than being guessed.

use std::collections::BTreeSet;

/// Normalize a host for the allowlist and for egress grants: lowercase, no
/// port, no trailing dot. Returns `None` for anything that is not a bare
/// hostname or IPv4 literal.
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

/// The distinct destination hosts a command names, in stable order.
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

/// The scp-style git remote `git@host:path` (no scheme).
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn hosts_are_lowercased_and_stripped_of_port_and_trailing_dot() {
        assert_eq!(normalize_host("API.GitHub.com:443").unwrap(), "api.github.com");
        assert_eq!(normalize_host("example.com.").unwrap(), "example.com");
        assert_eq!(normalize_host("192.168.0.1:8080").unwrap(), "192.168.0.1");
    }

    #[test]
    fn malformed_hosts_are_refused() {
        assert!(normalize_host("").is_none());
        assert!(normalize_host("not a host").is_none());
        assert!(normalize_host("-bad.com").is_none());
        assert!(normalize_host("bad-.com").is_none());
        assert!(normalize_host("http://x.com").is_none());
    }

    #[test]
    fn urls_in_a_command_yield_their_hosts() {
        let hosts = extract_hosts("curl -fsSL https://api.github.com/repos/x/y && wget http://example.com:8080/f");
        assert_eq!(hosts, ["api.github.com", "example.com"]);
    }

    #[test]
    fn git_remotes_in_both_forms_are_extracted() {
        let hosts = extract_hosts("git clone git@github.com:org/repo.git; git fetch https://gitlab.com/org/repo");
        assert_eq!(hosts, ["github.com", "gitlab.com"]);
    }

    #[test]
    fn duplicates_collapse_and_order_is_stable() {
        let hosts = extract_hosts("curl https://b.com; curl https://a.com; curl https://b.com");
        assert_eq!(hosts, ["a.com", "b.com"]);
    }

    #[test]
    fn a_command_without_destinations_yields_nothing() {
        assert!(extract_hosts("cargo test --workspace").is_empty());
        assert!(extract_hosts("echo hello > out.txt").is_empty());
    }
}