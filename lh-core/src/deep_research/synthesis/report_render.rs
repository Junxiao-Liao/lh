use std::collections::{BTreeMap, HashMap};

use crate::project_state::ProjectStatePaths;

use crate::deep_research::{
    citation_types::{CitationVerdictKind, StructuredReport, VerificationReport},
    types::{DeepResearchDepth, DeepResearchRunId, PassageRecord, StopReason},
};

pub(crate) struct ReportRenderContext<'a> {
    pub run_id: &'a DeepResearchRunId,
    pub question: &'a str,
    pub depth: DeepResearchDepth,
    pub stop_reason: StopReason,
    pub tokens_spent: u64,
    pub token_budget: u64,
    pub report: &'a StructuredReport,
    pub verification: &'a VerificationReport,
    pub passages: &'a HashMap<String, PassageRecord>,
    pub project: &'a ProjectStatePaths,
}

pub(crate) fn render_markdown(context: &ReportRenderContext<'_>) -> String {
    let ReportRenderContext {
        run_id,
        question,
        depth,
        stop_reason,
        tokens_spent,
        token_budget,
        report,
        verification,
        passages,
        project,
    } = context;
    let mut out = String::new();
    out.push_str(&format!("# Deep Research Report ({})\n\n", run_id.as_str()));
    out.push_str(&format!("- Question: {question}\n"));
    out.push_str(&format!("- Depth: {}\n", depth.as_str()));
    out.push_str(&format!("- Stop reason: {}\n", stop_reason.as_str()));
    out.push_str(&format!("- Budget: {tokens_spent}/{token_budget} tokens\n"));
    out.push_str(&format!(
        "- Verification: {} supported, {} missing_passage, {} unsupported_attribution, {} failed_source, {} uncited_claim\n\n",
        verification.count(CitationVerdictKind::Supported),
        verification.count(CitationVerdictKind::MissingPassage),
        verification.count(CitationVerdictKind::UnsupportedAttribution),
        verification.count(CitationVerdictKind::FailedSource),
        verification.count(CitationVerdictKind::UncitedClaim),
    ));

    if !report.summary.trim().is_empty() {
        out.push_str("## Summary\n\n");
        out.push_str(report.summary.trim());
        out.push_str("\n\n");
    }

    let mut cited_order: BTreeMap<String, &PassageRecord> = BTreeMap::new();
    render_sections(&mut out, report, verification, passages, &mut cited_order);
    render_trailing_blocks(&mut out, report, verification, cited_order, project);
    out.push_str(&format!("_{}_\n", verification.attribution_note));
    out
}

fn render_sections<'a>(
    out: &mut String,
    report: &StructuredReport,
    verification: &VerificationReport,
    passages: &'a HashMap<String, PassageRecord>,
    cited_order: &mut BTreeMap<String, &'a PassageRecord>,
) {
    let mut flat_index = 0usize;
    for section in &report.sections {
        out.push_str(&format!("## {}\n\n", section.heading));
        for claim in &section.claims {
            let verdict = verification
                .claims
                .get(flat_index)
                .map_or(CitationVerdictKind::UncitedClaim, |entry| entry.verdict);
            flat_index += 1;
            let markers: Vec<String> = claim
                .citations
                .iter()
                .map(|citation| {
                    if let Some(record) = passages.get(&citation.passage_id) {
                        cited_order.insert(citation.passage_id.clone(), record);
                    }
                    format!("[{}]", citation.passage_id)
                })
                .collect();
            let marker_suffix = if markers.is_empty() {
                String::new()
            } else {
                format!(" {}", markers.join(" "))
            };
            if verdict == CitationVerdictKind::Supported {
                out.push_str(&format!("- {}{}\n", claim.text.trim(), marker_suffix));
            } else {
                out.push_str(&format!(
                    "- [UNVERIFIED: {}] {}{}\n",
                    verdict.as_str(),
                    claim.text.trim(),
                    marker_suffix
                ));
            }
        }
        out.push('\n');
    }
}

fn render_trailing_blocks(
    out: &mut String,
    report: &StructuredReport,
    verification: &VerificationReport,
    cited_order: BTreeMap<String, &PassageRecord>,
    project: &ProjectStatePaths,
) {
    let rejected = verification.rejected_claims();
    if !rejected.is_empty() {
        out.push_str("## Rejected or Unverified Claims\n\n");
        for claim in rejected {
            out.push_str(&format!(
                "- ({}) [{}] {}: {}\n",
                claim.verdict.as_str(),
                claim.section_heading,
                claim.claim_text.trim(),
                claim.rationale
            ));
        }
        out.push('\n');
    }

    if !report.limitations.is_empty() {
        out.push_str("## Limitations\n\n");
        for limitation in &report.limitations {
            out.push_str(&format!("- {}\n", limitation.trim()));
        }
        out.push('\n');
    }

    if !cited_order.is_empty() {
        out.push_str("## Retained Evidence\n\n");
        for (passage_id, record) in cited_order {
            let title = record.title.as_deref().unwrap_or("Untitled");
            let passage_file = project.resolve_recorded_path(&record.file_rel_path);
            out.push_str(&format!(
                "- [{passage_id}] {title} — {} ({}, passage: `{}`)\n",
                record.canonical_locator,
                record.excerpt_span,
                passage_file.display()
            ));
        }
        out.push('\n');
    }
}
