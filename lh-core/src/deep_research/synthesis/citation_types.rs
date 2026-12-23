use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitationRef {
    pub passage_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedClaim {
    pub text: String,
    #[serde(default)]
    pub citations: Vec<CitationRef>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSection {
    pub heading: String,
    #[serde(default)]
    pub claims: Vec<CitedClaim>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredReport {
    pub summary: String,
    #[serde(default)]
    pub sections: Vec<ReportSection>,
    #[serde(default)]
    pub limitations: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitationVerdictKind {
    Supported,
    MissingPassage,
    UnsupportedAttribution,
    FailedSource,
    UncitedClaim,
}

impl CitationVerdictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::MissingPassage => "missing_passage",
            Self::UnsupportedAttribution => "unsupported_attribution",
            Self::FailedSource => "failed_source",
            Self::UncitedClaim => "uncited_claim",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "supported" => Some(Self::Supported),
            "missing_passage" => Some(Self::MissingPassage),
            "unsupported_attribution" => Some(Self::UnsupportedAttribution),
            "failed_source" => Some(Self::FailedSource),
            "uncited_claim" => Some(Self::UncitedClaim),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimVerification {
    pub section_heading: String,
    pub claim_text: String,
    pub cited_passages: Vec<String>,
    pub verdict: CitationVerdictKind,
    pub rationale: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VerificationReport {
    pub pass_number: u32,
    pub claims: Vec<ClaimVerification>,
    pub attribution_note: String,
}

impl VerificationReport {
    pub fn all_supported(&self) -> bool {
        self.claims
            .iter()
            .all(|claim| claim.verdict == CitationVerdictKind::Supported)
    }

    pub fn rejected_claims(&self) -> Vec<&ClaimVerification> {
        self.claims
            .iter()
            .filter(|claim| claim.verdict != CitationVerdictKind::Supported)
            .collect()
    }

    pub fn count(&self, kind: CitationVerdictKind) -> usize {
        self.claims
            .iter()
            .filter(|claim| claim.verdict == kind)
            .count()
    }
}
