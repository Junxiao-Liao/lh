use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    project_state::{user_state_roots, write_atomic},
    store::TimestampMs,
};

use super::{manager::McpToolSearch, types::McpToolDescriptor};

const CATALOG_TTL_MS: i64 = 60 * 60 * 1000;
const MAX_CACHE_FILES: usize = 64;
const MAX_CACHE_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub(super) const DEFAULT_SEARCH_LIMIT: usize = 5;
pub(crate) const COMPACT_TOOL_THRESHOLD: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedServerCatalog {
    pub server: String,
    pub fetched_at_ms: i64,
    pub config_hash: String,
    pub tools: Vec<McpToolDescriptor>,
}

impl CachedServerCatalog {
    pub(super) fn is_recent(&self, now: TimestampMs) -> bool {
        now.0.saturating_sub(self.fetched_at_ms) <= CATALOG_TTL_MS
    }
}

#[derive(Clone)]
pub struct McpCatalogCache {
    directory: PathBuf,
}

impl McpCatalogCache {
    pub fn for_home(home: &Path) -> Self {
        let roots = user_state_roots(home);
        Self {
            directory: roots.mcp_catalog_cache_dir(),
        }
    }

    pub fn load(&self, server: &str, config_hash: &str) -> Option<CachedServerCatalog> {
        let path = self.entry_path(server);
        let meta = fs::metadata(&path).ok()?;
        if meta.len() > MAX_CACHE_FILE_BYTES {
            return None;
        }
        let raw = fs::read_to_string(&path).ok()?;
        let cached: CachedServerCatalog = serde_json::from_str(&raw).ok()?;
        if cached.server != server || cached.config_hash != config_hash {
            return None;
        }
        Some(cached)
    }

    pub fn save(
        &self,
        server: &str,
        config_hash: &str,
        tools: &[McpToolDescriptor],
        now: TimestampMs,
    ) {
        let entry = CachedServerCatalog {
            server: server.to_owned(),
            fetched_at_ms: now.0,
            config_hash: config_hash.to_owned(),
            tools: tools.to_vec(),
        };
        let Ok(bytes) = serde_json::to_vec(&entry) else {
            return;
        };
        if bytes.len() as u64 > MAX_CACHE_FILE_BYTES {
            return;
        }
        let _ = write_atomic(&self.entry_path(server), &bytes);
        prune_cache_dir(&self.directory);
    }

    fn entry_path(&self, server: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(server.as_bytes());
        let hash: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.directory.join(format!("{hash}.json"))
    }
}

fn prune_cache_dir(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((path, modified))
        })
        .collect();
    if files.len() <= MAX_CACHE_FILES {
        return;
    }
    files.sort_by_key(|(_, modified)| *modified);
    let drop_count = files.len().saturating_sub(MAX_CACHE_FILES);
    for (path, _) in files.into_iter().take(drop_count) {
        let _ = fs::remove_file(path);
    }
}

pub(super) struct CatalogMatches {
    pub(super) tools: Vec<McpToolDescriptor>,
    pub(super) more: Vec<String>,
}

pub(super) fn search_catalog(
    tools: Vec<McpToolDescriptor>,
    search: &McpToolSearch<'_>,
) -> CatalogMatches {
    let mut candidates: Vec<McpToolDescriptor> = tools
        .into_iter()
        .filter(|entry| {
            search
                .server_filter
                .is_none_or(|server| entry.server.eq_ignore_ascii_case(server))
        })
        .collect();
    candidates.sort_by(|left, right| {
        left.server
            .cmp(&right.server)
            .then(left.tool.cmp(&right.tool))
    });
    let exact_names: Vec<String> = search
        .exact_tool
        .into_iter()
        .chain(search.exact_names.iter().map(String::as_str))
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    if !exact_names.is_empty() {
        candidates.retain(|entry| {
            exact_names.contains(&entry.tool.to_ascii_lowercase())
                || exact_names.contains(&qualified_name(entry).to_ascii_lowercase())
        });
        return CatalogMatches {
            tools: candidates,
            more: Vec::new(),
        };
    }
    let mut matches = best_matches_first(candidates, search.query);
    let others = matches.split_off(search.limit.max(1).min(matches.len()));
    CatalogMatches {
        tools: matches,
        more: others.iter().map(qualified_name).collect(),
    }
}

fn qualified_name(entry: &McpToolDescriptor) -> String {
    format!("{}.{}", entry.server, entry.tool)
}

fn best_matches_first(candidates: Vec<McpToolDescriptor>, query: &str) -> Vec<McpToolDescriptor> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return candidates;
    }
    let tokens: Vec<&str> = query
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '.' | ':' | '/' | ',' | ';'))
        .filter(|token| !token.is_empty())
        .collect();
    let mut scored: Vec<(i64, McpToolDescriptor)> = candidates
        .into_iter()
        .map(|entry| (score_entry(&entry, &query, &tokens), entry))
        .filter(|(score, _)| *score > 0)
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, entry)| entry).collect()
}

fn score_entry(entry: &McpToolDescriptor, full_query: &str, tokens: &[&str]) -> i64 {
    let server = entry.server.to_ascii_lowercase();
    let tool = entry.tool.to_ascii_lowercase();
    let qualified = format!("{server}.{tool}");
    let desc = entry.description.to_ascii_lowercase();
    let mut score = 0i64;
    if qualified == full_query {
        score += 1000;
    } else if tool == full_query {
        score += 800;
    } else if qualified.contains(full_query) {
        score += 300;
    } else if desc.contains(full_query) {
        score += 120;
    }
    for token in tokens {
        if tool == *token {
            score += 200;
        } else if tool.contains(token) {
            score += 100;
        }
        if server == *token {
            score += 90;
        } else if server.contains(token) {
            score += 40;
        }
        if desc.contains(token) {
            score += 30;
        }
    }
    score
}
