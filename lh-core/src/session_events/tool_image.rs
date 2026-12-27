use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolImage {
    pub mime: String,
    pub stored_path: Option<PathBuf>,
    pub source_path: Option<PathBuf>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ToolImage {
    pub fn source_uri(&self) -> Option<String> {
        self.source_path
            .as_ref()
            .filter(|path| path.is_file())
            .and_then(|path| url::Url::from_file_path(path).ok())
            .map(String::from)
    }
}
