use agent_client_protocol::Error;
use rust_i18n::t;

const SYSTEM_PROMPT_TEXT: &str = "cli.acp.system_prompt_text";
const SYSTEM_PROMPT_MODE: &str = "cli.acp.system_prompt_mode";

pub fn validate_sections<T>(
    content: Vec<T>,
    mut text: impl FnMut(T) -> Option<String>,
) -> Result<Vec<String>, Error> {
    let mut sections = Vec::new();
    for block in content {
        match text(block) {
            Some(value) => {
                if !value.trim().is_empty() {
                    sections.push(value);
                }
            }
            None => {
                return Err(Error::invalid_params().data(t!(SYSTEM_PROMPT_TEXT).to_string()));
            }
        }
    }
    Ok(sections)
}

pub fn unsupported_mode_error() -> Error {
    Error::invalid_params().data(t!(SYSTEM_PROMPT_MODE).to_string())
}
