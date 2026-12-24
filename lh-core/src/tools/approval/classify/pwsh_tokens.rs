use crate::tools::approval::command_tokens::{CommandTokens, TokenError};

pub(crate) fn parse(command: &str) -> Result<CommandTokens, TokenError> {
    if command
        .chars()
        .any(|character| matches!(character, '‘' | '’' | '“' | '”' | '–' | '—' | '―'))
    {
        return Err(TokenError::UnsupportedSyntax);
    }
    let chars: Vec<char> = command.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        while matches!(chars.get(index), Some(' ' | '\t')) {
            index += 1;
        }
        let Some(&ch) = chars.get(index) else {
            break;
        };
        let (token, next) = match ch {
            '\'' => parse_single_quoted(&chars, index)?,
            '"' => parse_double_quoted(&chars, index)?,
            _ => parse_bare(&chars, index)?,
        };
        index = next;
        if chars
            .get(index)
            .is_some_and(|character| !matches!(character, ' ' | '\t'))
        {
            return Err(TokenError::UnsupportedSyntax);
        }
        if token.is_empty() {
            return Err(TokenError::EmptyToken);
        }
        if token.contains('\u{1f}') {
            return Err(TokenError::SeparatorInToken);
        }
        tokens.push(token);
    }
    let Some(head) = tokens.first() else {
        return Err(TokenError::Empty);
    };
    if head == "." || head == "&" || head.eq_ignore_ascii_case("using") || head.contains('=') {
        return Err(TokenError::UnsupportedSyntax);
    }
    if tokens
        .iter()
        .skip(1)
        .any(|token| token.starts_with('-') && !token.starts_with("--") && token.contains(':'))
    {
        return Err(TokenError::UnsupportedSyntax);
    }
    let program = tokens.remove(0);
    Ok(CommandTokens {
        program,
        arguments: tokens,
    })
}

fn parse_single_quoted(chars: &[char], start: usize) -> Result<(String, usize), TokenError> {
    let mut value = String::new();
    let mut index = start + 1;
    while let Some(&character) = chars.get(index) {
        if character == '\'' {
            if chars.get(index + 1) == Some(&'\'') {
                value.push('\'');
                index += 2;
                continue;
            }
            return Ok((value, index + 1));
        }
        value.push(character);
        index += 1;
    }
    Err(TokenError::UnterminatedQuote)
}

fn parse_double_quoted(chars: &[char], start: usize) -> Result<(String, usize), TokenError> {
    let mut value = String::new();
    let mut index = start + 1;
    while let Some(&character) = chars.get(index) {
        match character {
            '"' => return Ok((value, index + 1)),
            '$' | '`' | '\n' | '\r' | '\0' => return Err(TokenError::UnsupportedSyntax),
            character => {
                value.push(character);
                index += 1;
            }
        }
    }
    Err(TokenError::UnterminatedQuote)
}

fn parse_bare(chars: &[char], start: usize) -> Result<(String, usize), TokenError> {
    let mut value = String::new();
    let mut index = start;
    while let Some(&character) = chars.get(index) {
        if matches!(character, ' ' | '\t') {
            break;
        }
        if is_unsupported_bare(character) {
            return Err(TokenError::UnsupportedSyntax);
        }
        value.push(character);
        index += 1;
    }
    Ok((value, index))
}

fn is_unsupported_bare(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r'
            | '\0'
            | '|'
            | '&'
            | ';'
            | '<'
            | '>'
            | '('
            | ')'
            | '$'
            | '`'
            | '*'
            | '?'
            | '['
            | ']'
            | '{'
            | '}'
            | '@'
            | '#'
            | ','
            | '~'
            | '\''
            | '"'
    )
}
