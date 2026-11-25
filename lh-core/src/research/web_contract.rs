use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::tools::{ExecutionOutcome, ToolResult};

use super::error::ResearchError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub url: String,
    pub title: String,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResponse {
    pub scope: String,
    pub exhaustive: bool,
    pub results: Vec<SearchHit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchResponse {
    pub final_url: String,
    pub status: u16,
    pub content_type: String,
    pub complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadExtraction {
    pub path: String,
    pub revision: Option<String>,
    pub first_line: Option<u64>,
    pub text: String,
}

pub fn build_search_arguments(query: &str, limit: usize, scope: Option<&str>) -> Json {
    match scope {
        Some(scope) => json!({ "query": query, "limit": limit, "scope": scope }),
        None => json!({ "query": query, "limit": limit }),
    }
}

pub fn build_fetch_arguments(url: &str, max_bytes: Option<usize>) -> Json {
    match max_bytes {
        Some(max_bytes) => json!({ "url": url, "max_bytes": max_bytes }),
        None => json!({ "url": url }),
    }
}

pub fn build_read_arguments(path: &str, offset: Option<u64>, limit: Option<u64>) -> Json {
    let mut object = serde_json::Map::new();
    object.insert("path".to_owned(), Json::String(path.to_owned()));
    if let Some(offset) = offset {
        object.insert("offset".to_owned(), Json::Number(offset.into()));
    }
    if let Some(limit) = limit {
        object.insert("limit".to_owned(), Json::Number(limit.into()));
    }
    Json::Object(object)
}

pub fn parse_search_response(
    tool_name: &str,
    body: &str,
) -> Result<SearchResponse, ResearchError> {
    let response: SearchResponse =
        serde_json::from_str(body.trim()).map_err(|error| ResearchError::ContractMismatch {
            tool_name: tool_name.to_owned(),
            detail: error.to_string(),
        })?;
    if response.scope.trim().is_empty() {
        return Err(ResearchError::ContractMismatch {
            tool_name: tool_name.to_owned(),
            detail: "search response scope must not be empty".to_owned(),
        });
    }
    for hit in &response.results {
        if hit.url.trim().is_empty() {
            return Err(ResearchError::ContractMismatch {
                tool_name: tool_name.to_owned(),
                detail: "search hit url must not be empty".to_owned(),
            });
        }
    }
    Ok(response)
}

pub fn parse_fetch_response(tool_name: &str, body: &str) -> Result<FetchResponse, ResearchError> {
    let response: FetchResponse =
        serde_json::from_str(body.trim()).map_err(|error| ResearchError::ContractMismatch {
            tool_name: tool_name.to_owned(),
            detail: error.to_string(),
        })?;
    if response.final_url.trim().is_empty() {
        return Err(ResearchError::ContractMismatch {
            tool_name: tool_name.to_owned(),
            detail: "fetch response final_url must not be empty".to_owned(),
        });
    }
    if response.content_type.trim().is_empty() {
        return Err(ResearchError::ContractMismatch {
            tool_name: tool_name.to_owned(),
            detail: "fetch response content_type must not be empty".to_owned(),
        });
    }
    Ok(response)
}

pub fn extract_read_result(
    requested_path: &str,
    result: &ToolResult,
    body: String,
) -> Result<ReadExtraction, String> {
    if result.execution_outcome != ExecutionOutcome::Completed {
        return Err(result
            .bounded_output
            .clone()
            .unwrap_or_else(|| format!("read failed for {requested_path}")));
    }
    let (path, revision, first_line) = match &result.served {
        Some(served) => (
            served.path.clone(),
            Some(served.revision.clone()),
            Some(served.first_line),
        ),
        None => (requested_path.to_owned(), None, Some(1)),
    };
    Ok(ReadExtraction {
        path,
        revision,
        first_line,
        text: body,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn search_and_fetch_contracts_parse_valid_with_extra_metadata_and_reject_malformed() {
        let search = parse_search_response(
            "web_search",
            r#"{"scope":"web","exhaustive":false,"provider":"tavily","query_time_ms":42,"results":[{"url":"https://a.test","title":"A","snippet":"S","content":"Full body"}]}"#,
        )
        .unwrap();
        assert_eq!(search.results.len(), 1);
        assert_eq!(search.results[0].content.as_deref(), Some("Full body"));
        assert!(parse_search_response("web_search", r#"{"bad":true}"#).is_err());

        let fetch = parse_fetch_response(
            "web_fetch",
            r#"{"final_url":"https://a.test","status":200,"content_type":"text/plain","complete":true,"text":"body","usage":{"credits":1}}"#,
        )
        .unwrap();
        assert_eq!(fetch.status, 200);
        assert!(parse_fetch_response("web_fetch", r#"{"final_url":"","status":200,"content_type":"text/plain","complete":true,"text":"x"}"#).is_err());
    }
}
