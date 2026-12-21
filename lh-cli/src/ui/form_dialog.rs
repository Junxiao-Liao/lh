use crate::{composer::Editor, terminal::Key};

use super::form_spec::{
    FormControl, FormFieldError, FormFieldState, FormFocus, FormOutcome, FormSpec, FormValue,
    FormValues,
};

#[derive(Clone, Debug)]
pub struct FormDialog {
    spec: FormSpec,
    states: Vec<FormFieldState>,
    focus: FormFocus,
    errors: Vec<FormFieldError>,
}

impl FormDialog {
    pub fn new(spec: FormSpec) -> Self {
        let states = spec
            .fields
            .iter()
            .map(|field| match &field.control {
                FormControl::Text { .. } => FormFieldState::Text {
                    editor: Editor::new(),
                },
                FormControl::Choice { .. } => FormFieldState::Choice { selected: 0 },
                FormControl::MultiToggle { options } => FormFieldState::MultiToggle {
                    enabled: vec![false; options.len()],
                    cursor: 0,
                },
            })
            .collect();
        Self {
            spec,
            states,
            focus: FormFocus::Field(0),
            errors: Vec::new(),
        }
    }

    pub fn spec(&self) -> &FormSpec {
        &self.spec
    }

    pub fn states(&self) -> &[FormFieldState] {
        &self.states
    }

    pub fn focus(&self) -> FormFocus {
        self.focus
    }

    pub fn errors(&self) -> &[FormFieldError] {
        &self.errors
    }

    pub fn focus_field(&mut self, index: usize) {
        if index < self.states.len() {
            self.focus = FormFocus::Field(index);
        }
    }

    pub fn focus_submit(&mut self) {
        self.focus = FormFocus::Submit;
    }

    pub fn focus_cancel(&mut self) {
        self.focus = FormFocus::Cancel;
    }

    pub fn choose_option(&mut self, field: usize, option: usize) {
        self.focus_field(field);
        if let Some(FormFieldState::Choice { selected }) = self.states.get_mut(field) {
            *selected = option;
        }
    }

    pub fn toggle_option(&mut self, field: usize, option: usize) {
        self.focus_field(field);
        if let Some(FormFieldState::MultiToggle { enabled, cursor }) = self.states.get_mut(field)
            && option < enabled.len()
        {
            enabled[option] = !enabled[option];
            *cursor = option;
        }
    }

    pub fn handle_paste(&mut self, text: &str) -> FormOutcome {
        let FormFocus::Field(index) = self.focus else {
            return FormOutcome::Ignored;
        };
        let Some(FormFieldState::Text { editor }) = self.states.get_mut(index) else {
            return FormOutcome::Ignored;
        };
        let single_line = text.replace(['\r', '\n'], " ");
        editor.insert(&single_line);
        self.errors
            .retain(|error| error.field_id != self.spec.fields[index].id);
        FormOutcome::Consumed
    }

    pub fn handle_key(&mut self, key: Key) -> FormOutcome {
        match key {
            Key::Esc => return FormOutcome::Cancelled,
            Key::Tab => {
                self.move_focus_forward();
                return FormOutcome::Consumed;
            }
            Key::BackTab => {
                self.move_focus_backward();
                return FormOutcome::Consumed;
            }
            Key::Up => {
                self.move_focus_backward();
                return FormOutcome::Consumed;
            }
            Key::Down => {
                self.move_focus_forward();
                return FormOutcome::Consumed;
            }
            _ => {}
        }

        match self.focus {
            FormFocus::Submit => match key {
                Key::Enter | Key::Char(' ') => self.submit_outcome(),
                Key::Left | Key::Right => {
                    self.focus = FormFocus::Cancel;
                    FormOutcome::Consumed
                }
                _ => FormOutcome::Ignored,
            },
            FormFocus::Cancel => match key {
                Key::Enter | Key::Char(' ') => FormOutcome::Cancelled,
                Key::Left | Key::Right => {
                    self.focus = FormFocus::Submit;
                    FormOutcome::Consumed
                }
                _ => FormOutcome::Ignored,
            },
            FormFocus::Field(index) => self.handle_field_key(index, key),
        }
    }

    fn handle_field_key(&mut self, index: usize, key: Key) -> FormOutcome {
        if key == Key::Enter {
            self.move_focus_forward();
            return FormOutcome::Consumed;
        }
        match self.states.get_mut(index) {
            Some(FormFieldState::Text { editor }) => match key {
                Key::Char(character) => {
                    editor.insert_char(character);
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::Backspace => {
                    editor.backspace();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::CtrlBackspace | Key::AltBackspace => {
                    editor.delete_word_backward();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::Delete => {
                    editor.delete_forward();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::CtrlDelete | Key::AltDelete => {
                    editor.delete_word_forward();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::Left => {
                    editor.move_left();
                    FormOutcome::Consumed
                }
                Key::Right => {
                    editor.move_right();
                    FormOutcome::Consumed
                }
                Key::CtrlLeft | Key::AltLeft => {
                    editor.move_word_left();
                    FormOutcome::Consumed
                }
                Key::CtrlRight | Key::AltRight => {
                    editor.move_word_right();
                    FormOutcome::Consumed
                }
                Key::Home => {
                    editor.move_home();
                    FormOutcome::Consumed
                }
                Key::End => {
                    editor.move_end();
                    FormOutcome::Consumed
                }
                Key::CtrlHome => {
                    editor.move_buffer_start();
                    FormOutcome::Consumed
                }
                Key::CtrlEnd => {
                    editor.move_buffer_end();
                    FormOutcome::Consumed
                }
                Key::Ctrl('z') => {
                    editor.undo();
                    FormOutcome::Consumed
                }
                Key::Ctrl('y') | Key::CtrlShift('z') => {
                    editor.redo();
                    FormOutcome::Consumed
                }
                Key::Ctrl('u') => {
                    editor.clear_undoable();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                _ => FormOutcome::Ignored,
            },
            Some(FormFieldState::Choice { selected }) => {
                let option_count = match &self.spec.fields[index].control {
                    FormControl::Choice { options } => options.len(),
                    _ => 0,
                };
                match key {
                    Key::Left | Key::Right if option_count > 0 => {
                        if key == Key::Right {
                            *selected = (*selected + 1) % option_count;
                        } else {
                            *selected = (*selected + option_count - 1) % option_count;
                        }
                        FormOutcome::Consumed
                    }
                    Key::Char(' ') if option_count > 0 => {
                        *selected = (*selected + 1) % option_count;
                        FormOutcome::Consumed
                    }
                    _ => FormOutcome::Ignored,
                }
            }
            Some(FormFieldState::MultiToggle { enabled, cursor }) => match key {
                Key::Left | Key::Right if !enabled.is_empty() => {
                    if key == Key::Right {
                        *cursor = (*cursor + 1) % enabled.len();
                    } else {
                        *cursor = (*cursor + enabled.len() - 1) % enabled.len();
                    }
                    FormOutcome::Consumed
                }
                Key::Char(' ') if !enabled.is_empty() => {
                    enabled[*cursor] = !enabled[*cursor];
                    FormOutcome::Consumed
                }
                _ => FormOutcome::Ignored,
            },
            None => FormOutcome::Ignored,
        }
    }

    fn submit_outcome(&mut self) -> FormOutcome {
        match self.submit() {
            Some(values) => FormOutcome::Submitted(values),
            None => FormOutcome::Consumed,
        }
    }

    pub fn submit(&mut self) -> Option<FormValues> {
        self.errors.clear();
        for (field, state) in self.spec.fields.iter().zip(self.states.iter()) {
            if !field.required {
                continue;
            }
            let missing = match state {
                FormFieldState::Text { editor } => {
                    editor.text().trim().is_empty() && field.default.is_none()
                }
                FormFieldState::Choice { .. } | FormFieldState::MultiToggle { .. } => false,
            };
            if missing {
                self.errors.push(FormFieldError {
                    field_id: field.id.clone(),
                    message: format!("{} is required", field.label),
                });
            }
        }
        let values = self.values();
        self.errors.extend((self.spec.validator)(&values));
        if self.errors.is_empty() {
            return Some(values);
        }
        if let Some(first) = self.errors.first()
            && let Some(index) = self
                .spec
                .fields
                .iter()
                .position(|field| field.id == first.field_id)
        {
            self.focus = FormFocus::Field(index);
        }
        None
    }

    pub fn values(&self) -> FormValues {
        let entries = self
            .spec
            .fields
            .iter()
            .zip(self.states.iter())
            .map(|(field, state)| {
                let value = match state {
                    FormFieldState::Text { editor } => {
                        let text = editor.text();
                        let value = if text.trim().is_empty() {
                            field.default.clone().unwrap_or_default()
                        } else {
                            text
                        };
                        FormValue::Text(value)
                    }
                    FormFieldState::Choice { selected } => {
                        let options = match &field.control {
                            FormControl::Choice { options } => options,
                            _ => &Vec::new(),
                        };
                        let value = options
                            .get(*selected)
                            .map(|option| option.value.clone())
                            .or_else(|| field.default.clone())
                            .unwrap_or_default();
                        FormValue::Choice {
                            selected: *selected,
                            value,
                        }
                    }
                    FormFieldState::MultiToggle { enabled, .. } => {
                        let options = match &field.control {
                            FormControl::MultiToggle { options } => options,
                            _ => &Vec::new(),
                        };
                        FormValue::MultiToggle(
                            options
                                .iter()
                                .zip(enabled.iter())
                                .filter(|(_, enabled)| **enabled)
                                .map(|(option, _)| option.clone())
                                .collect(),
                        )
                    }
                };
                (field.id.clone(), value)
            })
            .collect();
        FormValues { entries }
    }

    fn move_focus_forward(&mut self) {
        self.focus = match self.focus {
            FormFocus::Field(index) if index + 1 < self.states.len() => FormFocus::Field(index + 1),
            FormFocus::Field(_) => FormFocus::Submit,
            FormFocus::Submit => FormFocus::Cancel,
            FormFocus::Cancel => FormFocus::Field(0),
        };
    }

    fn move_focus_backward(&mut self) {
        self.focus = match self.focus {
            FormFocus::Field(0) => FormFocus::Cancel,
            FormFocus::Field(index) => FormFocus::Field(index.saturating_sub(1)),
            FormFocus::Submit => FormFocus::Field(self.states.len().saturating_sub(1)),
            FormFocus::Cancel => FormFocus::Submit,
        };
    }

    fn clear_error(&mut self, index: usize) {
        if let Some(field) = self.spec.fields.get(index) {
            self.errors.retain(|error| error.field_id != field.id);
        }
    }
}
