use std::path::Path;

pub fn find_in_path(command: &str) -> Option<String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    which::which(trimmed)
        .ok()
        .map(|found| format_display_path(&found))
}

fn format_display_path(path: &Path) -> String {
    let home = crate::paths::home();
    if home != Path::new(".")
        && let Ok(rel) = path.strip_prefix(&home)
    {
        if rel.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rel.display());
    }
    path.display().to_string()
}
