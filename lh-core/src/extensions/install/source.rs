use std::path::PathBuf;

use url::Url;

use super::types::{GitSource, InstallError, InstallSource};

const MAX_NAME_LEN: usize = 128;

pub fn validate_extension_name(name: &str) -> Result<String, InstallError> {
    if name.is_empty()
        || name.len() > MAX_NAME_LEN
        || name.starts_with('.')
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(InstallError::InvalidName(name.to_owned()));
    }
    Ok(name.to_owned())
}

pub fn parse_install_source(raw: &str) -> Result<InstallSource, InstallError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(InstallError::InvalidSource(raw.to_owned()));
    }
    if let Some(rest) = trimmed.strip_prefix("git:") {
        let rest = rest.trim();
        let git = parse_git_spec(rest).ok_or_else(|| InstallError::InvalidSource(raw.to_owned()))?;
        return Ok(InstallSource::Git(git));
    }
    if is_explicit_git_url(trimmed) || is_scp_git_spec(trimmed) {
        let git =
            parse_git_spec(trimmed).ok_or_else(|| InstallError::InvalidSource(raw.to_owned()))?;
        return Ok(InstallSource::Git(git));
    }
    Ok(InstallSource::Local(PathBuf::from(trimmed)))
}

fn is_explicit_git_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("ssh://")
        || lower.starts_with("git://")
        || lower.starts_with("file://")
}

fn is_scp_git_spec(text: &str) -> bool {
    text.starts_with("git@") && text.contains(':')
}

fn parse_git_spec(spec: &str) -> Option<GitSource> {
    if spec.is_empty() || spec.starts_with('-') || spec.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(after_at) = spec.strip_prefix("git@") {
        let (host, path_and_ref) = after_at.split_once(':')?;
        let (raw_path, git_ref) = split_ref(path_and_ref)?;
        let normalized = normalize_git_path(raw_path)?;
        if !valid_host(host) || !valid_repo_path(&normalized, true) {
            return None;
        }
        return Some(GitSource {
            repo: format!("git@{host}:{raw_path}"),
            host: host.to_owned(),
            path: normalized,
            git_ref,
        });
    }
    if spec.contains("://") {
        return parse_url_git_spec(spec);
    }
    let (host, path_and_ref) = spec.split_once('/')?;
    if !valid_shorthand_host(host) {
        return None;
    }
    let (raw_path, git_ref) = split_ref(path_and_ref)?;
    let normalized = normalize_git_path(raw_path)?;
    if !valid_repo_path(&normalized, true) {
        return None;
    }
    Some(GitSource {
        repo: format!("https://{host}/{raw_path}"),
        host: host.to_owned(),
        path: normalized,
        git_ref,
    })
}

fn parse_url_git_spec(spec: &str) -> Option<GitSource> {
    let mut parsed = Url::parse(spec).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http" | "ssh" | "git" | "file") {
        return None;
    }
    let raw_pathname = parsed.path().trim_start_matches('/').to_owned();
    let (raw_path, git_ref) = split_ref(&raw_pathname)?;
    if raw_path.is_empty() {
        return None;
    }
    parsed.set_path(&format!("/{raw_path}"));
    let repo = parsed.as_str().trim_end_matches('/').to_owned();
    if scheme == "file" {
        if has_unsafe_path_component(raw_path) {
            return None;
        }
        let normalized = raw_path.strip_suffix(".git").unwrap_or(raw_path).to_owned();
        return Some(GitSource {
            repo,
            host: "localhost".to_owned(),
            path: normalized,
            git_ref,
        });
    }
    let host = parsed.host_str()?.to_owned();
    if !valid_host(&host) {
        return None;
    }
    let normalized = normalize_git_path(raw_path)?;
    if !valid_repo_path(&normalized, true) {
        return None;
    }
    Some(GitSource {
        repo,
        host,
        path: normalized,
        git_ref,
    })
}

fn split_ref(path_and_ref: &str) -> Option<(&str, Option<String>)> {
    if let Some((path, git_ref)) = path_and_ref.split_once('@') {
        if path.is_empty() || git_ref.is_empty() || git_ref.starts_with('-') {
            return None;
        }
        if git_ref.contains("..") || git_ref.contains('\0') || git_ref.contains('\\') {
            return None;
        }
        Some((path, Some(git_ref.to_owned())))
    } else if path_and_ref.is_empty() {
        None
    } else {
        Some((path_and_ref, None))
    }
}

fn normalize_git_path(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim_start_matches('/').trim_end_matches('/');
    let stripped = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    if stripped.is_empty() {
        None
    } else {
        Some(stripped.to_owned())
    }
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && !host.contains('/')
        && !host.contains('\\')
        && !host.contains("..")
        && !host.contains('\0')
}

fn valid_shorthand_host(host: &str) -> bool {
    valid_host(host) && (host.contains('.') || host == "localhost")
}

fn valid_repo_path(path: &str, require_owner_and_repo: bool) -> bool {
    if has_unsafe_path_component(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if require_owner_and_repo && segments.len() < 2 {
        return false;
    }
    segments.iter().all(|segment| !segment.is_empty())
}

fn has_unsafe_path_component(path: &str) -> bool {
    path.contains('\0')
        || path.contains('\\')
        || path.split('/').any(|segment| segment == "..")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn parses_pi_style_git_shorthand_and_pinned_ref() {
        let parsed = parse_install_source("git:github.com/user/repo@v1").unwrap();
        assert_eq!(
            parsed,
            InstallSource::Git(GitSource {
                repo: "https://github.com/user/repo".to_owned(),
                host: "github.com".to_owned(),
                path: "user/repo".to_owned(),
                git_ref: Some("v1".to_owned()),
            })
        );
    }

    #[test]
    fn parses_explicit_https_ssh_scp_and_file_git_urls() {
        let https = parse_install_source("https://github.com/user/repo.git@main").unwrap();
        assert!(matches!(
            https,
            InstallSource::Git(GitSource { ref repo, ref git_ref, .. })
                if repo == "https://github.com/user/repo.git" && git_ref.as_deref() == Some("main")
        ));

        let scp = parse_install_source("git:git@github.com:user/repo@v2.0").unwrap();
        assert!(matches!(
            scp,
            InstallSource::Git(GitSource { ref repo, ref host, ref path, ref git_ref })
                if repo == "git@github.com:user/repo"
                    && host == "github.com"
                    && path == "user/repo"
                    && git_ref.as_deref() == Some("v2.0")
        ));

        let file = parse_install_source("git:file:///tmp/my-ext@v1").unwrap();
        assert!(matches!(
            file,
            InstallSource::Git(GitSource { ref repo, ref git_ref, .. })
                if repo == "file:///tmp/my-ext" && git_ref.as_deref() == Some("v1")
        ));
    }

    #[test]
    fn parses_local_paths() {
        assert_eq!(
            parse_install_source("./my-local-package").unwrap(),
            InstallSource::Local(PathBuf::from("./my-local-package"))
        );
        assert_eq!(
            parse_install_source("/abs/path/ext").unwrap(),
            InstallSource::Local(PathBuf::from("/abs/path/ext"))
        );
    }

    #[test]
    fn rejects_unsafe_git_sources_and_extension_names() {
        assert!(parse_install_source("git:github.com/user/../escape").is_err());
        assert!(parse_install_source("git:github.com/user/repo@-evil").is_err());
        assert!(parse_install_source("git:-evil/repo").is_err());
        assert!(parse_install_source("   ").is_err());

        assert!(validate_extension_name("good-ext_1").is_ok());
        assert!(validate_extension_name("../bad").is_err());
        assert!(validate_extension_name(".hidden").is_err());
        assert!(validate_extension_name("-flag").is_err());
        assert!(validate_extension_name("").is_err());
    }
}
