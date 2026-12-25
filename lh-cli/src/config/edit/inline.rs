use lh_core::api::models::WireProtocol;

use crate::{
    config::{
        key_catalog::wire_protocol_options,
        model::{ConfigItemAction, ConfigOutcome, InlineChoice, InlineChoiceTarget},
        surface::ConfigSurface,
    },
    ui::RowMove,
};

impl ConfigSurface {
    pub fn open_inline_choice(&mut self, key: String, options: Vec<String>) {
        let current = self.key_value(&key);
        self.show_choice(InlineChoiceTarget::Key(key), options, current);
    }

    pub fn open_inline_model_protocol_choice(&mut self, model_ref: String, current: WireProtocol) {
        self.show_choice(
            InlineChoiceTarget::ModelProtocol(model_ref),
            wire_protocol_options(),
            current.as_str().to_owned(),
        );
    }

    fn show_choice(&mut self, target: InlineChoiceTarget, options: Vec<String>, current: String) {
        let position = options
            .iter()
            .position(|option| option == &current)
            .unwrap_or(0);
        self.inline_choice = Some(InlineChoice {
            target,
            options,
            position,
            current,
        });
    }

    pub fn close_inline_choice(&mut self) {
        self.inline_choice = None;
    }

    pub fn move_inline_choice(&mut self, movement: RowMove) {
        if let Some(choice) = &mut self.inline_choice {
            choice.position = movement.applied(choice.position, choice.options.len());
        }
    }

    pub fn confirm_inline_choice(&mut self) -> ConfigOutcome {
        self.inline_choice
            .take()
            .and_then(|choice| {
                let value = choice.selected_value()?.to_owned();
                self.save_choice(choice.target, value)
            })
            .unwrap_or(ConfigOutcome::None)
    }

    pub fn step_choice_value(&mut self, forward: bool) -> Option<ConfigOutcome> {
        let (target, options, current) = match self.selected_item()?.action.clone() {
            ConfigItemAction::PickChoice { key, options } => {
                let current = self.key_value(&key);
                (InlineChoiceTarget::Key(key), options, current)
            }
            ConfigItemAction::PickModelProtocol { model_ref, current } => (
                InlineChoiceTarget::ModelProtocol(model_ref),
                wire_protocol_options(),
                current.as_str().to_owned(),
            ),
            _ => return None,
        };
        let position = options.iter().position(|option| option == &current);
        let next = match position {
            Some(position) => neighbour(position, options.len(), forward),
            None if forward => 0,
            None => return None,
        };
        if position == Some(next) {
            return None;
        }
        let value = options.get(next)?.clone();
        self.save_choice(target, value)
    }

    fn save_choice(&self, target: InlineChoiceTarget, value: String) -> Option<ConfigOutcome> {
        let scope = self.target_scope;
        Some(match target {
            InlineChoiceTarget::Key(key) => ConfigOutcome::Write { key, value, scope },
            InlineChoiceTarget::ModelProtocol(model_ref) => match WireProtocol::parse(&value)? {
                WireProtocol::Auto => ConfigOutcome::ClearModelProtocol { model_ref, scope },
                protocol => ConfigOutcome::SetModelProtocol {
                    model_ref,
                    protocol,
                    scope,
                },
            },
        })
    }
}

fn neighbour(position: usize, count: usize, forward: bool) -> usize {
    if forward {
        (position + 1).min(count.saturating_sub(1))
    } else {
        position.saturating_sub(1)
    }
}
