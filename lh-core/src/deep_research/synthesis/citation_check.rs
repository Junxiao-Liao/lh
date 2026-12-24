use std::collections::HashMap;

use crate::deep_research::{
    citation_types::{CitationVerdictKind, CitedClaim, ClaimVerification, StructuredReport},
    passage_plan::normalize_for_match,
    types::{PassageRecord, SourceRecord, SourceStatus},
};

pub(crate) const ATTRIBUTION_NOTE: &str = "Citation verification checks that each claim resolves to a stored retained passage and is entailed by that passage; attribution validity does not establish independent factual truth.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingAttributionCheck {
    pub claim_index: usize,
    pub section_heading: String,
    pub claim_text: String,
    pub passages: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StructuralCheckOutcome {
    pub claims: Vec<ClaimVerification>,
    pub pending_judge: Vec<PendingAttributionCheck>,
}

pub(crate) fn check_structure(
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
            let (verification, maybe_pending) = verify_claim_structure(
                &section.heading,
                claim,
                claim_index,
                passages,
                passage_texts,
                sources,
            );
            claims.push(verification);
            if let Some(pending) = maybe_pending {
                pending_judge.push(pending);
            }
        }
    }
    StructuralCheckOutcome {
        claims,
        pending_judge,
    }
}

fn verify_claim_structure(
    section_heading: &str,
    claim: &CitedClaim,
    claim_index: usize,
    passages: &HashMap<String, PassageRecord>,
    passage_texts: &HashMap<String, String>,
    sources: &HashMap<String, SourceRecord>,
) -> (ClaimVerification, Option<PendingAttributionCheck>) {
    let cited_ids: Vec<String> = claim
        .citations
        .iter()
        .map(|citation| citation.passage_id.clone())
        .collect();
    if claim.citations.is_empty() {
        return (
            ClaimVerification {
                section_heading: section_heading.to_owned(),
                claim_text: claim.text.clone(),
                cited_passages: Vec::new(),
                verdict: CitationVerdictKind::UncitedClaim,
                rationale: "claim carries no passage citation".to_owned(),
            },
            None,
        );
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
    let rejected = if !missing.is_empty() {
        Some((
            CitationVerdictKind::MissingPassage,
            format!(
                "cited passage(s) not found in retained evidence: {}",
                missing.join(", ")
            ),
        ))
    } else if !failed_sources.is_empty() {
        Some((
            CitationVerdictKind::FailedSource,
            format!(
                "cited source(s) failed or stored passage unavailable: {}",
                failed_sources.join(", ")
            ),
        ))
    } else if !bad_quotes.is_empty() {
        Some((
            CitationVerdictKind::UnsupportedAttribution,
            format!(
                "passage is stored, but supplied quote does not appear in: {}",
                bad_quotes.join(", ")
            ),
        ))
    } else {
        None
    };
    if let Some((verdict, rationale)) = rejected {
        return (
            ClaimVerification {
                section_heading: section_heading.to_owned(),
                claim_text: claim.text.clone(),
                cited_passages: cited_ids,
                verdict,
                rationale,
            },
            None,
        );
    }
    (
        ClaimVerification {
            section_heading: section_heading.to_owned(),
            claim_text: claim.text.clone(),
            cited_passages: cited_ids,
            verdict: CitationVerdictKind::Supported,
            rationale: "pending attribution judge".to_owned(),
        },
        Some(PendingAttributionCheck {
            claim_index,
            section_heading: section_heading.to_owned(),
            claim_text: claim.text.clone(),
            passages: resolved_texts,
        }),
    )
}
