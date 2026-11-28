use crate::composer::Editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalAgentStep {
    Name,
    Command,
    Args,
    Env,
    Description,
}

#[derive(Clone, Debug)]
pub struct ExternalAgentSpec {
    pub name: String,
    pub command: String,
    pub args: Option<String>,
    pub env: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExternalAgentForm {
    pub step: ExternalAgentStep,
    pub name: Editor,
    pub command: Editor,
    pub args: Editor,
    pub env: Editor,
    pub description: Editor,
    pub error: Option<String>,
}

impl Default for ExternalAgentForm {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalAgentForm {
    pub fn new() -> Self {
        Self {
            step: ExternalAgentStep::Name,
            name: Editor::new(),
            command: Editor::new(),
            args: Editor::new(),
            env: Editor::new(),
            description: Editor::new(),
            error: None,
        }
    }

    pub fn active_editor(&self) -> &Editor {
        match self.step {
            ExternalAgentStep::Name => &self.name,
            ExternalAgentStep::Command => &self.command,
            ExternalAgentStep::Args => &self.args,
            ExternalAgentStep::Env => &self.env,
            ExternalAgentStep::Description => &self.description,
        }
    }

    pub fn active_editor_mut(&mut self) -> &mut Editor {
        match self.step {
            ExternalAgentStep::Name => &mut self.name,
            ExternalAgentStep::Command => &mut self.command,
            ExternalAgentStep::Args => &mut self.args,
            ExternalAgentStep::Env => &mut self.env,
            ExternalAgentStep::Description => &mut self.description,
        }
    }

    pub fn input(&mut self, text: &str) {
        self.active_editor_mut().insert(&text.replace(['\r', '\n'], ""));
    }

    pub fn backspace(&mut self) {
        self.active_editor_mut().backspace();
    }

    pub fn step_back(&mut self) -> bool {
        self.error = None;
        match self.step {
            ExternalAgentStep::Name => true,
            ExternalAgentStep::Command => {
                self.step = ExternalAgentStep::Name;
                false
            }
            ExternalAgentStep::Args => {
                self.step = ExternalAgentStep::Command;
                false
            }
            ExternalAgentStep::Env => {
                self.step = ExternalAgentStep::Args;
                false
            }
            ExternalAgentStep::Description => {
                self.step = ExternalAgentStep::Env;
                false
            }
        }
    }

    pub fn advance(&mut self) -> Option<ExternalAgentSpec> {
        self.error = None;
        match self.step {
            ExternalAgentStep::Name => {
                let name = self.name.text().trim().to_owned();
                if name.is_empty()
                    || name == "lh"
                    || name.contains('.')
                    || name.chars().any(char::is_whitespace)
                {
                    self.error = Some(
                        "Name must be non-empty, not 'lh', and contain no spaces or dots"
                            .to_owned(),
                    );
                    return None;
                }
                self.name.set_text(&name);
                self.step = ExternalAgentStep::Command;
                None
            }
            ExternalAgentStep::Command => {
                let cmd = self.command.text().trim().to_owned();
                if cmd.is_empty() {
                    self.error =
                        Some("Command cannot be empty (example: claude-agent-acp or codex-acp)".to_owned());
                    return None;
                }
                self.command.set_text(&cmd);
                self.step = ExternalAgentStep::Args;
                None
            }
            ExternalAgentStep::Args => {
                let raw = self.args.text().trim().to_owned();
                if !raw.is_empty()
                    && serde_json::from_str::<Vec<String>>(&raw).is_err()
                {
                    let split: Vec<String> = raw.split_whitespace().map(str::to_owned).collect();
                    if let Ok(json) = serde_json::to_string(&split) {
                        self.args.set_text(&json);
                    }
                }
                self.step = ExternalAgentStep::Env;
                None
            }
            ExternalAgentStep::Env => {
                let raw = self.env.text().trim().to_owned();
                if !raw.is_empty()
                    && serde_json::from_str::<std::collections::HashMap<String, String>>(&raw)
                        .is_err()
                {
                    let mut map = std::collections::HashMap::new();
                    for pair in raw.split(',') {
                        let Some((k, v)) = pair.split_once('=') else {
                            self.error = Some(
                                "Enter JSON object {\"K\":\"V\"} or KEY=VAL pairs separated by commas, or leave blank"
                                    .to_owned(),
                            );
                            return None;
                        };
                        map.insert(k.trim().to_owned(), v.trim().to_owned());
                    }
                    if let Ok(json) = serde_json::to_string(&map) {
                        self.env.set_text(&json);
                    }
                }
                self.step = ExternalAgentStep::Description;
                None
            }
            ExternalAgentStep::Description => {
                let args_text = self.args.text().trim().to_owned();
                let env_text = self.env.text().trim().to_owned();
                let desc_text = self.description.text().trim().to_owned();
                Some(ExternalAgentSpec {
                    name: self.name.text().trim().to_owned(),
                    command: self.command.text().trim().to_owned(),
                    args: (!args_text.is_empty()).then_some(args_text),
                    env: (!env_text.is_empty()).then_some(env_text),
                    description: (!desc_text.is_empty()).then_some(desc_text),
                })
            }
        }
    }
}
