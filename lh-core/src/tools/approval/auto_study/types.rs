use crate::store::DatabaseError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoStudy {
    #[default]
    Ask,
    Never,
}

impl AutoStudy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Never => "never",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ask" => Some(Self::Ask),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum AutoStudyError {
    Database(DatabaseError),
}

impl From<DatabaseError> for AutoStudyError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for AutoStudyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
        }
    }
}

impl std::error::Error for AutoStudyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
        }
    }
}
