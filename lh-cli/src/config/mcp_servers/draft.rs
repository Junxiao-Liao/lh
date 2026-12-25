use std::collections::BTreeMap;

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{ConfigKeyDecl, validate_config_field_value};
use lh_core::api::mcp::{
    INHERITED_IDLE_TIMEOUT_SECS, McpServerConfig, McpTransportKind, validate_server_name,
};

use crate::{config::strings, engine::now_ms, ui::tr};

const LITERAL_BACKSLASH: &str = "\u{fdd0}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpServerField {
    Name,
    Transport,
    CommandLine,
    Environment,
    WorkingDirectory,
    Url,
    Headers,
    Description,
}

impl McpServerField {
    fn connection_fields(transport: McpTransportKind) -> &'static [Self] {
        match transport {
            McpTransportKind::Stdio => {
                &[Self::CommandLine, Self::Environment, Self::WorkingDirectory]
            }
            McpTransportKind::Http => &[Self::Url, Self::Headers],
        }
    }

    pub fn holds_private_values(self) -> bool {
        matches!(self, Self::Environment | Self::Headers)
    }

    pub fn declaration(self) -> ConfigKeyDecl {
        let (name, value_type, label, description, placeholder) = match self {
            Self::Name => (
                "name",
                "string",
                strings::MCP_LABEL_NAME,
                strings::MCP_DESC_NAME,
                None,
            ),
            Self::Transport => (
                "transport",
                "enum",
                strings::MCP_LABEL_TRANSPORT,
                strings::MCP_DESC_TRANSPORT,
                None,
            ),
            Self::CommandLine => (
                "command",
                "command",
                strings::MCP_LABEL_COMMAND,
                strings::MCP_DESC_COMMAND,
                None,
            ),
            Self::Environment => (
                "env",
                "string",
                strings::MCP_LABEL_ENVIRONMENT,
                strings::MCP_DESC_ENVIRONMENT,
                None,
            ),
            Self::WorkingDirectory => (
                "cwd",
                "string",
                strings::MCP_LABEL_WORKING_DIRECTORY,
                strings::MCP_DESC_WORKING_DIRECTORY,
                Some(strings::MCP_PLACEHOLDER_WORKING_DIRECTORY),
            ),
            Self::Url => (
                "url",
                "url",
                strings::MCP_LABEL_URL,
                strings::MCP_DESC_URL,
                None,
            ),
            Self::Headers => (
                "headers",
                "string",
                strings::MCP_LABEL_HEADERS,
                strings::MCP_DESC_HEADERS,
                None,
            ),
            Self::Description => (
                "description",
                "string",
                strings::MCP_LABEL_DESCRIPTION,
                strings::MCP_DESC_DESCRIPTION,
                None,
            ),
        };
        ConfigKeyDecl {
            name: name.to_owned(),
            label: Some(tr(label)),
            value_type: value_type.to_owned(),
            required: matches!(self, Self::Name | Self::CommandLine | Self::Url),
            default: None,
            options: if self == Self::Transport {
                [McpTransportKind::Stdio, McpTransportKind::Http]
                    .map(|kind| kind.as_str().to_owned())
                    .to_vec()
            } else {
                Vec::new()
            },
            min: None,
            max: None,
            placeholder: placeholder.map(tr),
            description: Some(tr(description)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServerDraft {
    pub name: String,
    pub transport: McpTransportKind,
    pub enabled: bool,
    command_line: String,
    environment: String,
    working_directory: String,
    url: String,
    headers: String,
    description: String,
    idle_timeout_secs: u64,
}

impl McpServerDraft {
    pub fn blank() -> Self {
        Self {
            name: String::new(),
            transport: McpTransportKind::Stdio,
            enabled: true,
            command_line: String::new(),
            environment: String::new(),
            working_directory: String::new(),
            url: String::new(),
            headers: String::new(),
            description: String::new(),
            idle_timeout_secs: INHERITED_IDLE_TIMEOUT_SECS,
        }
    }

    pub fn from_config(config: &McpServerConfig) -> Self {
        let program_and_arguments = config
            .command
            .iter()
            .chain(&config.args)
            .map(String::as_str);
        Self {
            name: config.name.clone(),
            transport: config.transport,
            enabled: config.enabled,
            command_line: quoted_words(program_and_arguments),
            environment: assignments_text(&config.env),
            working_directory: config.cwd.clone().unwrap_or_default(),
            url: config.url.clone().unwrap_or_default(),
            headers: assignments_text(&config.headers),
            description: config.description.clone().unwrap_or_default(),
            idle_timeout_secs: config.idle_timeout_secs,
        }
    }

    pub fn fields(&self, with_name: bool) -> Vec<McpServerField> {
        with_name
            .then_some(McpServerField::Name)
            .into_iter()
            .chain([McpServerField::Transport])
            .chain(
                McpServerField::connection_fields(self.transport)
                    .iter()
                    .copied(),
            )
            .chain([McpServerField::Description])
            .collect()
    }

    pub fn text(&self, field: McpServerField) -> &str {
        match field {
            McpServerField::Name => &self.name,
            McpServerField::Transport => self.transport.as_str(),
            McpServerField::CommandLine => &self.command_line,
            McpServerField::Environment => &self.environment,
            McpServerField::WorkingDirectory => &self.working_directory,
            McpServerField::Url => &self.url,
            McpServerField::Headers => &self.headers,
            McpServerField::Description => &self.description,
        }
    }

    pub fn shown_text(&self, field: McpServerField) -> String {
        let text = self.text(field);
        if !field.holds_private_values() {
            return text.to_owned();
        }
        parse_assignments(text).map_or_else(
            |_| tr(strings::MCP_HIDDEN_VALUE),
            |assignments| assignments.into_keys().collect::<Vec<_>>().join(", "),
        )
    }

    pub fn set_text(&mut self, field: McpServerField, text: &str) {
        let text = text.trim().to_owned();
        match field {
            McpServerField::Name => self.name = text,
            McpServerField::Transport => {
                self.transport = McpTransportKind::parse(&text).unwrap_or(self.transport);
            }
            McpServerField::CommandLine => self.command_line = text,
            McpServerField::Environment => self.environment = text,
            McpServerField::WorkingDirectory => self.working_directory = text,
            McpServerField::Url => self.url = text,
            McpServerField::Headers => self.headers = text,
            McpServerField::Description => self.description = text,
        }
    }

    pub fn switch_transport(&mut self) {
        self.transport = match self.transport {
            McpTransportKind::Stdio => McpTransportKind::Http,
            McpTransportKind::Http => McpTransportKind::Stdio,
        };
    }

    pub fn target(&self) -> &str {
        match self.transport {
            McpTransportKind::Stdio => &self.command_line,
            McpTransportKind::Http => &self.url,
        }
    }

    pub fn field_error(&self, field: McpServerField) -> Option<String> {
        let text = self.text(field);
        if text.is_empty() {
            return None;
        }
        match field {
            McpServerField::Name => validate_server_name(text)
                .err()
                .map(|error| error.to_string()),
            McpServerField::CommandLine => split_words(text).err(),
            McpServerField::Environment | McpServerField::Headers => parse_assignments(text).err(),
            McpServerField::Url => validate_config_field_value(&field.declaration(), text).err(),
            McpServerField::Transport
            | McpServerField::WorkingDirectory
            | McpServerField::Description => None,
        }
    }

    pub fn is_complete(&self) -> bool {
        self.fields(true).into_iter().all(|field| {
            self.field_error(field).is_none()
                && !(field.declaration().required && self.text(field).is_empty())
        })
    }

    pub fn to_config(&self, scope: WriteScope) -> Option<McpServerConfig> {
        if !self.is_complete() {
            return None;
        }
        let is_stdio = self.transport == McpTransportKind::Stdio;
        let mut words = if is_stdio {
            split_words(&self.command_line).ok()?.into_iter()
        } else {
            Vec::new().into_iter()
        };
        let (environment, headers) = if is_stdio {
            (parse_assignments(&self.environment).ok()?, BTreeMap::new())
        } else {
            (BTreeMap::new(), parse_assignments(&self.headers).ok()?)
        };
        Some(McpServerConfig {
            name: self.name.clone(),
            transport: self.transport,
            command: words.next(),
            args: words.collect(),
            env: environment,
            cwd: non_empty(&self.working_directory).filter(|_| is_stdio),
            url: non_empty(&self.url).filter(|_| !is_stdio),
            headers,
            enabled: self.enabled,
            idle_timeout_secs: self.idle_timeout_secs,
            description: non_empty(&self.description),
            scope,
            updated_at_ms: now_ms(),
        })
    }
}

fn non_empty(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn quoted_words<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.map(quoted).collect::<Vec<_>>().join(" ")
}

fn quoted(word: &str) -> String {
    let needs_quotes = word.is_empty()
        || word.contains(|character: char| {
            character.is_whitespace() || matches!(character, '\'' | '"' | '#')
        });
    if !needs_quotes {
        word.to_owned()
    } else if word.contains('\'') && !word.contains('"') && !word.ends_with('\\') {
        format!("\"{word}\"")
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}

fn split_words(text: &str) -> Result<Vec<String>, String> {
    let with_literal_backslashes = text
        .replace('\\', LITERAL_BACKSLASH)
        .replace(&format!("{LITERAL_BACKSLASH}\""), "\\\"");
    let words = shlex::split(&with_literal_backslashes)
        .ok_or_else(|| tr(strings::MCP_ERROR_UNCLOSED_QUOTE))?;
    Ok(words
        .iter()
        .map(|word| word.replace(LITERAL_BACKSLASH, "\\"))
        .collect())
}

fn assignments_text(assignments: &BTreeMap<String, String>) -> String {
    assignments
        .iter()
        .map(|(name, value)| format!("{name}={}", quoted(value)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_assignments(text: &str) -> Result<BTreeMap<String, String>, String> {
    split_words(text)?
        .into_iter()
        .map(|word| {
            word.split_once('=')
                .filter(|(name, _)| !name.is_empty())
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .ok_or_else(|| tr(strings::MCP_ERROR_EXPECTED_ASSIGNMENT))
        })
        .collect()
}
