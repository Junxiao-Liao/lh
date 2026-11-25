use super::command_tokens::{CommandTokens, TokenError};

pub fn parse(command: &str) -> Result<CommandTokens, TokenError> {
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
        while index < chars.len() && matches!(chars[index], ' ' | '\t') {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }
        let (token, next) = match chars[index] {
            '\'' => parse_single_quoted(&chars, index)?,
            '"' => parse_double_quoted(&chars, index)?,
            _ => parse_bare(&chars, index)?,
        };
        index = next;
        if index < chars.len() && !matches!(chars[index], ' ' | '\t') {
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
    if tokens.is_empty() {
        return Err(TokenError::Empty);
    }
    let head = &tokens[0];
    if head == "."
        || head == "&"
        || head.eq_ignore_ascii_case("using")
        || head.contains('=')
    {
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
    while index < chars.len() {
        if chars[index] == '\'' {
            if chars.get(index + 1) == Some(&'\'') {
                value.push('\'');
                index += 2;
                continue;
            }
            return Ok((value, index + 1));
        }
        value.push(chars[index]);
        index += 1;
    }
    Err(TokenError::UnterminatedQuote)
}

fn parse_double_quoted(chars: &[char], start: usize) -> Result<(String, usize), TokenError> {
    let mut value = String::new();
    let mut index = start + 1;
    while index < chars.len() {
        match chars[index] {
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
    while index < chars.len() && !matches!(chars[index], ' ' | '\t') {
        let character = chars[index];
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn windows_backslashes_and_single_quotes_parse_as_literals() {
        let tokens = parse(r"Get-Content src\main.rs").unwrap();
        assert_eq!(tokens.program, "Get-Content");
        assert_eq!(tokens.arguments, [r"src\main.rs"]);

        let quoted = parse(r#"Get-Content "C:\My Files\note.txt""#).unwrap();
        assert_eq!(quoted.arguments, [r"C:\My Files\note.txt"]);

        let escaped_single = parse("Write-Output 'it''s $HOME'").unwrap();
        assert_eq!(escaped_single.arguments, ["it's $HOME"]);
    }

    #[test]
    fn powershell_metacharacters_and_expansions_are_refused() {
        for command in [
            "Get-Content a.txt | Measure-Object",
            "Get-Content a.txt; Remove-Item b.txt",
            "Get-Content a.txt > b.txt",
            "Write-Output $(Get-Location)",
            "Write-Output `n",
            "Get-Content \"`n\"",
            "Get-Content \"$env:USERNAME\"",
            "Get-ChildItem *.rs",
            "Get-ChildItem ~",
            "Get-Content a.txt # comment",
            "Get-Content a.txt,b.txt",
            "& notepad.exe",
            ". ./script.ps1",
            "using namespace System",
            "Get-Content -Path:secret.txt",
            "Write-Output “smart”",
            "Get-Content 'a'b",
        ] {
            assert!(
                matches!(parse(command), Err(TokenError::UnsupportedSyntax)),
                "{command} must be refused"
            );
        }
    }
}
