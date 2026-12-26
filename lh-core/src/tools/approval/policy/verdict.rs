#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerdictKind {
    Allow,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    kind: VerdictKind,
    reason: String,
}

impl Verdict {
    pub fn allow(reason: impl Into<String>) -> Self {
        Self::new(VerdictKind::Allow, reason)
    }

    pub fn ask(reason: impl Into<String>) -> Self {
        Self::new(VerdictKind::Ask, reason)
    }

    pub fn kind(&self) -> VerdictKind {
        self.kind
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    fn new(kind: VerdictKind, reason: impl Into<String>) -> Self {
        let reason = reason.into();
        Self {
            kind,
            reason: one_line(&reason),
        }
    }
}

fn one_line(reason: &str) -> String {
    let mut normalized = String::with_capacity(reason.len());
    let mut last_was_space = false;
    let mut length = 0;
    for character in reason.chars() {
        if length >= 200 {
            break;
        }
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if character == ' ' {
            if last_was_space {
                continue;
            }
            last_was_space = true;
        } else {
            last_was_space = false;
        }
        normalized.push(character);
        length += 1;
    }
    normalized.trim().to_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantScope {
    Once,
    Session,
    Project,
}

impl GrantScope {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Session => "session",
            Self::Project => "project",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredGrantScope {
    Session,
    Project,
}

impl StoredGrantScope {
    pub(crate) fn grant_scope(self) -> GrantScope {
        match self {
            Self::Session => GrantScope::Session,
            Self::Project => GrantScope::Project,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllowBasis {
    StaticGate,
    StoredGrant(StoredGrantScope),
    ReviewerAllow,
    ModeAllow {
        mode: crate::tools::approval::mode::ApprovalMode,
    },
    UserGrant {
        scope: GrantScope,
        verdict: Option<VerdictKind>,
    },
}

impl AllowBasis {
    pub(crate) fn audit_verdict(self) -> AuditVerdict {
        match self {
            Self::StaticGate => AuditVerdict::StaticAllow,
            Self::StoredGrant(_) => AuditVerdict::StoredGrant,
            Self::ReviewerAllow => AuditVerdict::ReviewerAllow,
            Self::ModeAllow { .. } => AuditVerdict::ModeAllow,
            Self::UserGrant { verdict, .. } => AuditVerdict::of_reviewer(verdict),
        }
    }

    pub(crate) fn grant_scope(self) -> Option<GrantScope> {
        match self {
            Self::StoredGrant(scope) => Some(scope.grant_scope()),
            Self::UserGrant { scope, .. } => Some(scope),
            Self::StaticGate | Self::ReviewerAllow | Self::ModeAllow { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed { basis: AllowBasis },
    Denied { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuditVerdict {
    StaticAllow,
    StoredGrant,
    ReviewerAllow,
    ReviewerAsk,
    ModeAllow,
    PolicyDenied,
    Unavailable,
}

impl AuditVerdict {
    pub(crate) fn of_reviewer(verdict: Option<VerdictKind>) -> Self {
        match verdict {
            Some(VerdictKind::Allow) => Self::ReviewerAllow,
            Some(VerdictKind::Ask) => Self::ReviewerAsk,
            None => Self::Unavailable,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::StaticAllow => "static_allow",
            Self::StoredGrant => "stored_grant",
            Self::ReviewerAllow => "reviewer_allow",
            Self::ReviewerAsk => "reviewer_ask",
            Self::ModeAllow => "mode_allow",
            Self::PolicyDenied => "policy_denied",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuditOutcome {
    Allowed,
    Denied,
}

impl AuditOutcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
        }
    }
}
