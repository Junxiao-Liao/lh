#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    Provider = 0,
    Model = 1,
    Permissions = 2,
    Editing = 3,
    Subagents = 4,
    Extensions = 5,
}

impl OnboardingStep {
    pub const ALL: &'static [OnboardingStep] = &[
        Self::Provider,
        Self::Model,
        Self::Permissions,
        Self::Editing,
        Self::Subagents,
        Self::Extensions,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn number(self) -> usize {
        self.index() + 1
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Provider => "Provider",
            Self::Model => "Model",
            Self::Permissions => "Permissions",
            Self::Editing => "Editing",
            Self::Subagents => "Subagents",
            Self::Extensions => "Extensions",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Provider => "Connect a provider",
            Self::Model => "Choose your default model",
            Self::Permissions => "Review permission mode",
            Self::Editing => "Choose file editing mode",
            Self::Subagents => "Configure subagents",
            Self::Extensions => "Browse installed extensions",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Provider => {
                "Sign in to an installed provider, enter an API key, or add a custom provider."
            }
            Self::Model => {
                "Pick the default session model and set its reasoning effort level."
            }
            Self::Permissions => {
                "Choose when lh asks for confirmation, auto-reviews risky commands, or runs unchecked."
            }
            Self::Editing => {
                "Pick how file edits are applied (exact, hashline, search_replace, patch, or lazy)."
            }
            Self::Subagents => {
                "Choose the default delegation runner, subagent models, or external ACP harnesses."
            }
            Self::Extensions => {
                "Inspect installed extensions, registered tools, and extension-specific settings."
            }
        }
    }

    pub fn is_required(self) -> bool {
        matches!(self, Self::Provider | Self::Model)
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub fn prev(self) -> Option<Self> {
        self.index()
            .checked_sub(1)
            .and_then(|idx| Self::ALL.get(idx).copied())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Done,
    Current,
    Upcoming,
    Skipped,
}

#[derive(Clone, Debug)]
pub struct OnboardingFlow {
    pub current: OnboardingStep,
    pub statuses: [StepStatus; 6],
    pub finished_last_step: bool,
}

impl OnboardingFlow {
    pub fn new(has_connected_provider: bool, has_model: bool) -> Self {
        let mut statuses = [StepStatus::Upcoming; 6];
        let current = if !has_connected_provider {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Current;
            OnboardingStep::Provider
        } else if !has_model {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Done;
            statuses[OnboardingStep::Model.index()] = StepStatus::Current;
            OnboardingStep::Model
        } else {
            statuses[OnboardingStep::Provider.index()] = StepStatus::Done;
            statuses[OnboardingStep::Model.index()] = StepStatus::Done;
            statuses[OnboardingStep::Permissions.index()] = StepStatus::Current;
            OnboardingStep::Permissions
        };
        Self {
            current,
            statuses,
            finished_last_step: false,
        }
    }

    pub fn status_of(&self, step: OnboardingStep) -> StepStatus {
        self.statuses[step.index()]
    }

    pub fn complete_current_and_advance(&mut self) {
        self.statuses[self.current.index()] = StepStatus::Done;
        if let Some(next) = self.current.next() {
            self.current = next;
            self.statuses[next.index()] = StepStatus::Current;
            self.finished_last_step = false;
        } else {
            self.finished_last_step = true;
        }
    }

    pub fn return_without_advancing(&mut self) {
        self.statuses[self.current.index()] = StepStatus::Current;
    }

    pub fn skip_or_next(&mut self) -> bool {
        let idx = self.current.index();
        if self.statuses[idx] != StepStatus::Done {
            self.statuses[idx] = StepStatus::Skipped;
        }
        if let Some(next) = self.current.next() {
            self.current = next;
            self.statuses[next.index()] = StepStatus::Current;
            self.finished_last_step = false;
            false
        } else {
            true
        }
    }

    pub fn back(&mut self) {
        let Some(prev) = self.current.prev() else {
            return;
        };
        let curr_idx = self.current.index();
        if self.statuses[curr_idx] == StepStatus::Current {
            self.statuses[curr_idx] = StepStatus::Upcoming;
        }
        self.current = prev;
        self.statuses[prev.index()] = StepStatus::Current;
        self.finished_last_step = false;
    }
}

pub fn needs_initial_setup(has_connected_provider: bool, has_model: bool) -> bool {
    !has_connected_provider || !has_model
}
