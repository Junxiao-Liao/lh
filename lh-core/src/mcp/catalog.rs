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

use super::types::McpToolDescriptor;

pub(super) const CATALOG_TTL_MS: i64 = 60 * 60 * 1000;
const MAX_CACHE_FILES: usize = 64;
const MAX_CACHE_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const DEFAULT_SEARCH_LIMIT: usize = 5;
pub const MAX_SEARCH_LIMIT: usize = 15;
pub(crate) const COMPACT_TOOL_THRESHOLD: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedServerCatalog {
    pub server: String,
    pub fetched_at_ms: i64,
    pub config_hash: String,
    pub tools: Vec<McpToolDescriptor>,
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

    pub fn load(
        &self,
        server: &str,
        config_hash: &str,
        now: TimestampMs,
    ) -> Option<CachedServerCatalog> {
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
        let age = now.0.saturating_sub(cached.fetched_at_ms);
        if age > CATALOG_TTL_MS {
            return None;
        }
        Some(cached)
    }

    pub fn load_any(&self, server: &str, config_hash: &str) -> Option<CachedServerCatalog> {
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

pub fn search_catalog(
    tools: &[McpToolDescriptor],
    query: &str,
    server_filter: Option<&str>,
    exact_tool: Option<&str>,
    exact_names: &[String],
    limit: usize,
) -> Vec<McpToolDescriptor> {
    let effective_limit = limit.clamp(1, MAX_SEARCH_LIMIT);
    let filtered: Vec<&McpToolDescriptor> = tools
        .iter()
        .filter(|entry| {
            server_filter.map_or(true, |server| entry.server.eq_ignore_ascii_case(server))
        })
        .collect();

    if let Some(exact) = exact_tool.filter(|name| !name.trim().is_empty()) {
        let needle = exact.trim().to_ascii_lowercase();
        let mut hits: Vec<McpToolDescriptor> = filtered
            .into_iter()
            .filter(|entry| {
                entry.tool.to_ascii_lowercase() == needle
                    || format!("{}.{}", entry.server, entry.tool).to_ascii_lowercase() == needle
            })
            .cloned()
            .collect();
        hits.sort_by(|left, right| {
            left.server
                .cmp(&right.server)
                .then(left.tool.cmp(&right.tool))
        });
        hits.truncate(effective_limit);
        return hits;
    }

    if !exact_names.is_empty() {
        let needles: Vec<String> = exact_names
            .iter()
            .map(|name| name.trim().to_ascii_lowercase())
            .filter(|name| !name.is_empty())
            .collect();
        let mut hits: Vec<McpToolDescriptor> = filtered
            .into_iter()
            .filter(|entry| {
                let qualified = format!("{}.{}", entry.server, entry.tool).to_ascii_lowercase();
                let bare = entry.tool.to_ascii_lowercase();
                needles
                    .iter()
                    .any(|needle| needle == &qualified || needle == &bare)
            })
            .cloned()
            .collect();
        hits.sort_by(|left, right| {
            left.server
                .cmp(&right.server)
                .then(left.tool.cmp(&right.tool))
        });
        hits.truncate(effective_limit);
        return hits;
    }

    let trimmed = query.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        let mut all: Vec<McpToolDescriptor> = filtered.into_iter().cloned().collect();
        all.sort_by(|left, right| {
            left.server
                .cmp(&right.server)
                .then(left.tool.cmp(&right.tool))
        });
        all.truncate(effective_limit);
        return all;
    }

    let tokens: Vec<&str> = trimmed
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '.' | ':' | '/' | ',' | ';'))
        .filter(|token| !token.is_empty())
        .collect();
    let mut scored: Vec<(i64, &McpToolDescriptor)> = filtered
        .into_iter()
        .filter_map(|entry| {
            let score = score_entry(entry, &trimmed, &tokens);
            (score > 0).then_some((score, entry))
        })
        .collect();
    scored.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.server.cmp(&right.1.server))
            .then_with(|| left.1.tool.cmp(&right.1.tool))
    });
    scored
        .into_iter()
        .take(effective_limit)
        .map(|(_, entry)| entry.clone())
        .collect()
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
