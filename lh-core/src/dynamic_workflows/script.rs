#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicWorkflowOrigin {
    User,
    Project,
    Model,
}

impl DynamicWorkflowOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Model => "model",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "model" => Some(Self::Model),
            _ => None,
        }
    }
}
