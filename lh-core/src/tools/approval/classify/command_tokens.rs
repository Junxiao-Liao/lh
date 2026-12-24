use crate::tools::approval::shell_kind::ShellKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommandTokens {
    pub program: String,
    pub arguments: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TokenError {
    Empty,
    UnsupportedSyntax,
    UnterminatedQuote,
    EmptyToken,
    SeparatorInToken,
}

pub(crate) fn parse_for(shell: ShellKind, command: &str) -> Result<CommandTokens, TokenError> {
    match shell {
        ShellKind::Bash => parse_bash(command),
        ShellKind::PowerShell => crate::tools::approval::pwsh_tokens::parse(command),
    }
}

fn parse_bash(command: &str) -> Result<CommandTokens, TokenError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut token_started = false;
    let mut in_single = false;
    let mut in_double = false;
    for character in command.chars() {
        if in_single {
            if character == '\'' {
                in_single = false;
            } else {
                current.push(character);
            }
            token_started = true;
            continue;
        }
        if in_double {
            match character {
                '"' => in_double = false,
                '$' | '`' | '\\' | '\n' | '\r' | '\0' => {
                    return Err(TokenError::UnsupportedSyntax);
                }
                _ => current.push(character),
            }
            token_started = true;
            continue;
        }
        match character {
            '\'' => {
                in_single = true;
                token_started = true;
            }
            '"' => {
                in_double = true;
                token_started = true;
            }
            ' ' | '\t' => {
                if token_started {
                    tokens.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            '\n' | '\r' | '\0' | '|' | '&' | ';' | '<' | '>' | '(' | ')' | '$' | '`' | '*'
            | '?' | '[' | ']' | '{' | '}' | '~' | '\\' | '#' => {
                return Err(TokenError::UnsupportedSyntax);
            }
            _ => {
                current.push(character);
                token_started = true;
            }
        }
    }
    if in_single || in_double {
        return Err(TokenError::UnterminatedQuote);
    }
    if token_started {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return Err(TokenError::Empty);
    }
    if tokens.iter().any(String::is_empty) {
        return Err(TokenError::EmptyToken);
    }
    if tokens.iter().any(|token| token.contains('\u{1f}')) {
        return Err(TokenError::SeparatorInToken);
    }
    if tokens.first().is_some_and(|program| program.contains('=')) {
        return Err(TokenError::UnsupportedSyntax);
    }
    let program = tokens.remove(0);
    Ok(CommandTokens {
        program,
        arguments: tokens,
    })
}
