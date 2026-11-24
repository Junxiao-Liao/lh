use std::collections::HashMap;

use super::{
    citation_types::{CitationVerdictKind, ClaimVerification, StructuredReport},
    passage_plan::normalize_for_match,
    types::{PassageRecord, SourceRecord, SourceStatus},
};

pub const ATTRIBUTION_NOTE: &str = "Citation verification checks that each claim resolves to an offline retained passage and is entailed by that passage; attribution validity does not establish independent factual truth.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAttributionCheck {
    pub claim_index: usize,
    pub section_heading: String,
    pub claim_text: String,
    pub passages: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuralCheckOutcome {
    pub claims: Vec<ClaimVerification>,
    pub pending_judge: Vec<PendingAttributionCheck>,
}

pub fn check_structure(
    report: &StructuredReport,
    passages: &HashMap<String, PassageRecord>,
    passage_texts: &HashMap<String, String>,
    sources: &HashMap<String, SourceRecord>,
) -> StructuralCheckOutcome {
    let mut claims = Vec::new();
    let mut pending_judge = Vec::new();
    for section in &report.sections {
        for claim in &section.claims {
            let claim_index = claims.len();
            let cited_ids: Vec<String> = claim
                .citations
                .iter()
                .map(|citation| citation.passage_id.clone())
                .collect();
            if claim.citations.is_empty() {
                claims.push(ClaimVerification {
                    section_heading: section.heading.clone(),
                    claim_text: claim.text.clone(),
                    cited_passages: Vec::new(),
                    verdict: CitationVerdictKind::UncitedClaim,
                    rationale: "claim carries no passage citation".to_owned(),
                });
                continue;
            }
            let mut missing = Vec::new();
            let mut failed_sources = Vec::new();
            let mut bad_quotes = Vec::new();
            let mut resolved_texts = Vec::new();
            for citation in &claim.citations {
                let Some(record) = passages.get(&citation.passage_id) else {
                    missing.push(citation.passage_id.clone());
                    continue;
                };
                if let Some(source) = sources.get(&record.canonical_locator)
                    && source.status == SourceStatus::Failed
                {
                    failed_sources.push(citation.passage_id.clone());
                    continue;
                }
                let Some(text) = passage_texts.get(&citation.passage_id) else {
                    failed_sources.push(citation.passage_id.clone());
                    continue;
                };
                if let Some(quote) = citation.quote.as_deref() {
                    let norm_quote = normalize_for_match(quote);
                    let norm_passage = normalize_for_match(text);
                    if !norm_quote.is_empty() && !norm_passage.contains(&norm_quote) {
                        bad_quotes.push(citation.passage_id.clone());
                    }
                }
                resolved_texts.push((citation.passage_id.clone(), text.clone()));
            }
            if !missing.is_empty() {
                claims.push(ClaimVerification {
                    section_heading: section.heading.clone(),
                    claim_text: claim.text.clone(),
                    cited_passages: cited_ids,
                    verdict: CitationVerdictKind::MissingPassage,
                    rationale: format!(
                        "cited passage(s) not found in retained evidence: {}",
                        missing.join(", ")
                    ),
                });
                continue;
            }
            if !failed_sources.is_empty() {
                claims.push(ClaimVerification {
                    section_heading: section.heading.clone(),
                    claim_text: claim.text.clone(),
                    cited_passages: cited_ids,
                    verdict: CitationVerdictKind::FailedSource,
                    rationale: format!(
                        "cited source(s) failed or offline passage unavailable: {}",
                        failed_sources.join(", ")
                    ),
                });
                continue;
            }
            if !bad_quotes.is_empty() {
                claims.push(ClaimVerification {
                    section_heading: section.heading.clone(),
                    claim_text: claim.text.clone(),
                    cited_passages: cited_ids,
                    verdict: CitationVerdictKind::UnsupportedAttribution,
                    rationale: format!(
                        "passage exists offline, but supplied quote does not appear in: {}",
                        bad_quotes.join(", ")
                    ),
                });
                continue;
            }
            claims.push(ClaimVerification {
                section_heading: section.heading.clone(),
                claim_text: claim.text.clone(),
                cited_passages: cited_ids,
                verdict: CitationVerdictKind::Supported,
                rationale: "pending attribution judge".to_owned(),
            });
            pending_judge.push(PendingAttributionCheck {
                claim_index,
                section_heading: section.heading.clone(),
                claim_text: claim.text.clone(),
                passages: resolved_texts,
            });
        }
    }
    StructuralCheckOutcome {
        claims,
        pending_judge,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use crate::research::{
        citation_types::{CitationRef, CitedClaim, ReportSection},
        types::{PassageId, SourceKind},
    };
    use crate::store::TimestampMs;

    use super::*;

    #[test]
    fn structural_check_separates_missing_uncited_and_quote_mismatch() {
        let passage_id = PassageId::new("p-11223344").unwrap();
        let mut passages = HashMap::new();
        passages.insert(
            passage_id.as_str().to_owned(),
            PassageRecord {
                passage_id: passage_id.clone(),
                canonical_locator: "https://example.com/a".to_owned(),
                source_kind: SourceKind::WebFetch,
                title: Some("Example".to_owned()),
                excerpt_span: "bytes:0..30".to_owned(),
                byte_len: 30,
                file_rel_path: ".agents/research/r1/passages/p-11223344.txt".to_owned(),
                created_at: TimestampMs(1),
            },
        );
        let mut texts = HashMap::new();
        texts.insert(
            passage_id.as_str().to_owned(),
            "Rust 1.80 stabilized LazyLock.".to_owned(),
        );
        let sources = HashMap::new();
        let report = StructuredReport {
            summary: "Summary".to_owned(),
            sections: vec![ReportSection {
                heading: "Findings".to_owned(),
                claims: vec![
                    CitedClaim {
                        text: "No citation".to_owned(),
                        citations: Vec::new(),
                    },
                    CitedClaim {
                        text: "Absent ID".to_owned(),
                        citations: vec![CitationRef {
                            passage_id: "p-deadbeef".to_owned(),
                            quote: None,
                        }],
                    },
                    CitedClaim {
                        text: "Bad quote".to_owned(),
                        citations: vec![CitationRef {
                            passage_id: "p-11223344".to_owned(),
                            quote: Some("stabilized AsyncDrop".to_owned()),
                        }],
                    },
                    CitedClaim {
                        text: "Good quote".to_owned(),
                        citations: vec![CitationRef {
                            passage_id: "p-11223344".to_owned(),
                            quote: Some("stabilized LazyLock".to_owned()),
                        }],
                    },
                ],
            }],
            limitations: Vec::new(),
        };
        let outcome = check_structure(&report, &passages, &texts, &sources);
        assert_eq!(outcome.claims[0].verdict, CitationVerdictKind::UncitedClaim);
        assert_eq!(
            outcome.claims[1].verdict,
            CitationVerdictKind::MissingPassage
        );
        assert_eq!(
            outcome.claims[2].verdict,
            CitationVerdictKind::UnsupportedAttribution
        );
        assert_eq!(outcome.pending_judge.len(), 1);
        assert_eq!(outcome.pending_judge[0].claim_index, 3);
    }
}
