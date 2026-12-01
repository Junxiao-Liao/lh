use crate::{composer::Editor, terminal::Key};

pub type FormValidator = fn(&FormValues) -> Vec<FormFieldError>;

#[derive(Clone, Debug)]
pub enum FormControl {
    Text { masked: bool },
    Choice { options: Vec<FormChoiceOption> },
    MultiToggle { options: Vec<String> },
}

#[derive(Clone, Debug)]
pub struct FormChoiceOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct FormFieldSpec {
    pub id: String,
    pub label: String,
    pub required: bool,
    pub control: FormControl,
    pub default: Option<String>,
    pub placeholder: Option<String>,
    pub help: Option<String>,
}

impl FormFieldSpec {
    pub fn text(id: &str, label: &str, required: bool) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            required,
            control: FormControl::Text { masked: false },
            default: None,
            placeholder: None,
            help: None,
        }
    }

    pub fn masked_text(id: &str, label: &str, required: bool) -> Self {
        Self {
            control: FormControl::Text { masked: true },
            ..Self::text(id, label, required)
        }
    }

    pub fn choice(id: &str, label: &str, options: &[&str]) -> Self {
        let options = options
            .iter()
            .map(|option| ((*option).to_owned(), (*option).to_owned()))
            .collect::<Vec<_>>();
        Self::choice_with_labels(id, label, &options)
    }

    pub fn choice_with_labels(id: &str, label: &str, options: &[(String, String)]) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            required: true,
            control: FormControl::Choice {
                options: options
                    .iter()
                    .map(|(value, label)| FormChoiceOption {
                        value: value.clone(),
                        label: label.clone(),
                    })
                    .collect(),
            },
            default: None,
            placeholder: None,
            help: None,
        }
    }

    pub fn multi_toggle(id: &str, label: &str, options: &[&str]) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            required: false,
            control: FormControl::MultiToggle {
                options: options.iter().map(|option| (*option).to_owned()).collect(),
            },
            default: None,
            placeholder: None,
            help: None,
        }
    }

    pub fn with_default(mut self, default: &str) -> Self {
        self.default = Some(default.to_owned());
        self
    }

    pub fn with_placeholder(mut self, placeholder: &str) -> Self {
        self.placeholder = Some(placeholder.to_owned());
        self
    }

    pub fn with_help(mut self, help: &str) -> Self {
        self.help = Some(help.to_owned());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormFieldError {
    pub field_id: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct FormSpec {
    pub title: String,
    pub intro: Option<String>,
    pub submit_label: String,
    pub cancel_label: String,
    pub fields: Vec<FormFieldSpec>,
    pub validator: FormValidator,
}

fn no_extra_validation(_: &FormValues) -> Vec<FormFieldError> {
    Vec::new()
}

impl FormSpec {
    pub fn new(title: &str, submit_label: &str, fields: Vec<FormFieldSpec>) -> Self {
        Self {
            title: title.to_owned(),
            intro: None,
            submit_label: submit_label.to_owned(),
            cancel_label: "Cancel".to_owned(),
            fields,
            validator: no_extra_validation,
        }
    }

    pub fn with_intro(mut self, intro: &str) -> Self {
        self.intro = Some(intro.to_owned());
        self
    }

    pub fn with_cancel_label(mut self, label: &str) -> Self {
        self.cancel_label = label.to_owned();
        self
    }

    pub fn with_validator(mut self, validator: FormValidator) -> Self {
        self.validator = validator;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormValue {
    Text(String),
    Choice { selected: usize, value: String },
    MultiToggle(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormValues {
    entries: Vec<(String, FormValue)>,
}

impl FormValues {
    pub fn text(&self, id: &str) -> Option<&str> {
        self.entries.iter().find_map(|(entry_id, value)| {
            if entry_id != id {
                return None;
            }
            match value {
                FormValue::Text(text) => Some(text.as_str()),
                _ => None,
            }
        })
    }

    pub fn choice(&self, id: &str) -> Option<&str> {
        self.entries.iter().find_map(|(entry_id, value)| {
            if entry_id != id {
                return None;
            }
            match value {
                FormValue::Choice { value, .. } => Some(value.as_str()),
                _ => None,
            }
        })
    }

    pub fn choice_index(&self, id: &str) -> Option<usize> {
        self.entries.iter().find_map(|(entry_id, value)| {
            if entry_id != id {
                return None;
            }
            match value {
                FormValue::Choice { selected, .. } => Some(*selected),
                _ => None,
            }
        })
    }

    pub fn enabled_options(&self, id: &str) -> Vec<&str> {
        self.entries
            .iter()
            .find_map(|(entry_id, value)| {
                if entry_id != id {
                    return None;
                }
                match value {
                    FormValue::MultiToggle(options) => {
                        Some(options.iter().map(String::as_str).collect())
                    }
                    _ => None,
                }
            })
            .unwrap_or_default()
    }

    pub fn entries(&self) -> &[(String, FormValue)] {
        &self.entries
    }
}

#[derive(Clone, Debug)]
pub enum FormFieldState {
    Text { editor: Editor },
    Choice { selected: usize },
    MultiToggle { enabled: Vec<bool>, cursor: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFocus {
    Field(usize),
    Submit,
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormOutcome {
    Consumed,
    Ignored,
    Cancelled,
    Submitted(FormValues),
}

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
            Key::CtrlEnter => return self.submit_outcome(),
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
                Key::Left => {
                    editor.move_left();
                    FormOutcome::Consumed
                }
                Key::Right => {
                    editor.move_right();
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
                Key::Ctrl('u') => {
                    editor.clear_undoable();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::Ctrl('w') => {
                    editor.delete_word_backward();
                    self.clear_error(index);
                    FormOutcome::Consumed
                }
                Key::Ctrl('k') => {
                    editor.kill_to_end();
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
