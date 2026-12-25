use crate::ui::{
    i18n::{tr, tr_replace},
    strings::{self, FORM_REQUIRED_ERROR},
};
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
                FormControl::Choice { options, .. } => FormFieldState::Choice {
                    selected: options
                        .iter()
                        .position(|option| Some(&option.value) == field.default.as_ref())
                        .unwrap_or(0),
                },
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
            && let Some(slot) = enabled.get_mut(option)
        {
            *slot = !*slot;
            *cursor = option;
        }
    }

    pub fn key_hints(&self) -> Vec<(&'static str, String)> {
        let own_keys: &[(&'static str, &str)] = match self.focus {
            FormFocus::Field(index) => match self.states.get(index) {
                Some(FormFieldState::Choice { .. }) => &[
                    ("←→", strings::FORM_HINT_CHOOSE),
                    ("enter", strings::FORM_HINT_NEXT),
                ],
                Some(FormFieldState::MultiToggle { .. }) => &[
                    ("←→", strings::FORM_HINT_CHOOSE),
                    ("space", strings::FORM_HINT_TOGGLE),
                    ("enter", strings::FORM_HINT_NEXT),
                ],
                _ => &[("enter", strings::FORM_HINT_NEXT)],
            },
            FormFocus::Submit | FormFocus::Cancel => &[
                ("←→", strings::FORM_HINT_CHOOSE),
                ("enter", strings::FORM_HINT_SELECT),
            ],
        };
        std::iter::once(&("↑↓", strings::FORM_HINT_FIELDS))
            .chain(own_keys)
            .chain(std::iter::once(&("esc", strings::FORM_HINT_BACK)))
            .map(|(key, label)| (*key, tr(label)))
            .collect()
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
        if let Some(field) = self.spec.fields.get(index) {
            self.errors.retain(|error| error.field_id != field.id);
        }
        FormOutcome::Consumed
    }

    pub fn handle_key(&mut self, key: Key) -> FormOutcome {
        match key {
            Key::Esc => return FormOutcome::Cancelled,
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
            Some(FormFieldState::Text { editor }) => {
                let outcome = apply_text_editor_key(editor, key);
                if outcome.edited {
                    self.clear_error(index);
                }
                if outcome.consumed {
                    FormOutcome::Consumed
                } else {
                    FormOutcome::Ignored
                }
            }
            Some(FormFieldState::Choice { selected }) => {
                let option_count = match self.spec.fields.get(index).map(|field| &field.control) {
                    Some(FormControl::Choice { options }) => options.len(),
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
                Key::Char(' ') => {
                    if let Some(slot) = enabled.get_mut(*cursor) {
                        *slot = !*slot;
                        FormOutcome::Consumed
                    } else {
                        FormOutcome::Ignored
                    }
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
                    message: tr_replace(FORM_REQUIRED_ERROR, &[("%{label}", &field.label)]),
                });
            }
        }
        let values = self.values();
        self.errors.extend((self.spec.validator)(&values));
        if self.errors.is_empty() {
            return Some(values);
        }
        let first_wrong_field = self
            .spec
            .fields
            .iter()
            .position(|field| self.errors.iter().any(|error| error.field_id == field.id));
        if let Some(index) = first_wrong_field {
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

struct TextKeyOutcome {
    consumed: bool,
    edited: bool,
}

fn apply_text_editor_key(editor: &mut Editor, key: Key) -> TextKeyOutcome {
    let mut edited = false;
    let consumed = match key {
        Key::Char(character) => {
            editor.insert_char(character);
            edited = true;
            true
        }
        Key::Backspace => {
            editor.backspace();
            edited = true;
            true
        }
        Key::CtrlBackspace | Key::AltBackspace | Key::Ctrl('w') | Key::Ctrl('h') => {
            editor.delete_word_backward();
            edited = true;
            true
        }
        Key::Delete => {
            editor.delete_forward();
            edited = true;
            true
        }
        Key::CtrlDelete | Key::AltDelete | Key::Alt('d') | Key::Alt('D') => {
            editor.delete_word_forward();
            edited = true;
            true
        }
        Key::Left => {
            editor.move_left();
            true
        }
        Key::Right => {
            editor.move_right();
            true
        }
        Key::CtrlLeft | Key::AltLeft => {
            editor.move_word_left();
            true
        }
        Key::CtrlRight | Key::AltRight => {
            editor.move_word_right();
            true
        }
        Key::Home => {
            editor.move_home();
            true
        }
        Key::End => {
            editor.move_end();
            true
        }
        Key::CtrlHome => {
            editor.move_buffer_start();
            true
        }
        Key::CtrlEnd => {
            editor.move_buffer_end();
            true
        }
        Key::Ctrl('z') => {
            editor.undo();
            true
        }
        Key::Ctrl('y') | Key::CtrlShift('z') => {
            editor.redo();
            true
        }
        _ => false,
    };
    TextKeyOutcome { consumed, edited }
}
