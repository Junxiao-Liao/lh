use crate::composer::Editor;
use crate::ui::{i18n::tr, strings::CANCEL};

pub(super) type FormValidator = fn(&FormValues) -> Vec<FormFieldError>;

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
            cancel_label: tr(CANCEL),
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
    pub(super) entries: Vec<(String, FormValue)>,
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
