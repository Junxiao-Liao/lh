use lh_core::api::models::WireProtocol;

use crate::config::{
    key_catalog::wire_protocol_options,
    model::{ConfigItemAction, ConfigOutcome, InlineChoice, InlineChoiceTarget},
    surface::ConfigSurface,
};

impl ConfigSurface {
    pub fn open_inline_choice(&mut self, key: String, options: Vec<String>) {
        let current = self.key_value(&key);
        let position = options
            .iter()
            .position(|option| option == &current)
            .unwrap_or(0);
        self.inline_choice = Some(InlineChoice {
            target: InlineChoiceTarget::Key(key),
            options,
            position,
            current,
        });
    }

    pub fn open_inline_model_protocol_choice(&mut self, model_ref: String, current: WireProtocol) {
        let options = wire_protocol_options();
        let position = options
            .iter()
            .position(|option| option == current.as_str())
            .unwrap_or(0);
        self.inline_choice = Some(InlineChoice {
            target: InlineChoiceTarget::ModelProtocol(model_ref),
            options,
            position,
            current: current.as_str().to_owned(),
        });
    }

    pub fn close_inline_choice(&mut self) {
        self.inline_choice = None;
    }

    pub fn move_inline_choice(&mut self, forward: bool) {
        if let Some(choice) = &mut self.inline_choice {
            let last = choice.options.len().saturating_sub(1);
            choice.position = if forward {
                (choice.position + 1).min(last)
            } else {
                choice.position.saturating_sub(1)
            };
        }
    }

    pub fn confirm_inline_choice(&mut self) -> ConfigOutcome {
        let Some(choice) = self.inline_choice.take() else {
            return ConfigOutcome::None;
        };
        let Some(value) = choice.selected_value().map(str::to_owned) else {
            return ConfigOutcome::None;
        };
        match choice.target {
            InlineChoiceTarget::Key(key) => ConfigOutcome::Write {
                key,
                value,
                scope: self.target_scope,
            },
            InlineChoiceTarget::ModelProtocol(model_ref) => {
                if value == WireProtocol::Auto.as_str() {
                    ConfigOutcome::ClearModelProtocol {
                        model_ref,
                        scope: self.target_scope,
                    }
                } else {
                    let Some(protocol) = WireProtocol::parse(&value) else {
                        return ConfigOutcome::None;
                    };
                    ConfigOutcome::SetModelProtocol {
                        model_ref,
                        protocol,
                        scope: self.target_scope,
                    }
                }
            }
        }
    }

    pub fn step_choice_value(&mut self, forward: bool) -> Option<ConfigOutcome> {
        let item = self.selected_item()?.clone();
        match item.action {
            ConfigItemAction::PickChoice { key, options } => {
                if options.is_empty() {
                    return None;
                }
                let current = self.key_value(&key);
                let position = options.iter().position(|option| option == &current);
                let next = match (position, forward) {
                    (Some(pos), true) => (pos + 1).min(options.len() - 1),
                    (Some(pos), false) => pos.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => return None,
                };
                if position == Some(next) {
                    return None;
                }
                Some(ConfigOutcome::Write {
                    key,
                    value: options.get(next)?.clone(),
                    scope: self.target_scope,
                })
            }
            ConfigItemAction::PickModelProtocol { model_ref, current } => {
                let options = wire_protocol_options();
                let position = options.iter().position(|option| option == current.as_str());
                let next = match (position, forward) {
                    (Some(pos), true) => (pos + 1).min(options.len() - 1),
                    (Some(pos), false) => pos.saturating_sub(1),
                    (None, true) => 0,
                    (None, false) => return None,
                };
                if position == Some(next) {
                    return None;
                }
                let value = options.get(next)?.clone();
                if value == WireProtocol::Auto.as_str() {
                    Some(ConfigOutcome::ClearModelProtocol {
                        model_ref,
                        scope: self.target_scope,
                    })
                } else {
                    Some(ConfigOutcome::SetModelProtocol {
                        model_ref,
                        protocol: WireProtocol::parse(&value)?,
                        scope: self.target_scope,
                    })
                }
            }
            _ => None,
        }
    }
}
