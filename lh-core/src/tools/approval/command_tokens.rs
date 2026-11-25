use super::shell_kind::ShellKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandTokens {
    pub program: String,
    pub arguments: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Empty,
    UnsupportedSyntax,
    UnterminatedQuote,
    EmptyToken,
    SeparatorInToken,
}

pub fn parse_for(shell: ShellKind, command: &str) -> Result<CommandTokens, TokenError> {
    match shell {
        ShellKind::Bash => parse_bash(command),
        ShellKind::PowerShell => super::pwsh_tokens::parse(command),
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
    if tokens[0].contains('=') {
        return Err(TokenError::UnsupportedSyntax);
    }
    let program = tokens.remove(0);
    Ok(CommandTokens {
        program,
        arguments: tokens,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn parse_unix(command: &str) -> Result<CommandTokens, TokenError> {
        parse_for(ShellKind::Bash, command)
    }

    #[test]
    fn a_simple_command_splits_into_a_program_and_arguments() {
        let tokens = parse_unix("cat -n file.txt").unwrap();
        assert_eq!(tokens.program, "cat");
        assert_eq!(tokens.arguments, ["-n", "file.txt"]);
    }

    #[test]
    fn quotes_group_a_path_with_spaces() {
        let tokens = parse_unix("cat \"a file.txt\"").unwrap();
        assert_eq!(tokens.arguments, ["a file.txt"]);
    }

    #[test]
    fn single_quotes_keep_dollar_text_literal() {
        let tokens = parse_unix("grep '$HOME' file.txt").unwrap();
        assert_eq!(tokens.arguments, ["$HOME", "file.txt"]);
    }

    #[test]
    fn shell_syntax_is_refused() {
        for command in [
            "cat a | wc -l",
            "cat a; rm b",
            "cat a > b",
            "cat $(pwd)",
            "cat `pwd`",
            "cat *.txt",
            "cat ~/secret",
            "cat a\nrm b",
            "cat a # comment",
            "cat a\\ b",
            "VALUE=1 cat a",
        ] {
            assert!(
                matches!(parse_unix(command), Err(TokenError::UnsupportedSyntax)),
                "{command} must be refused"
            );
        }
    }

    #[test]
    fn double_quotes_refuse_expansion() {
        assert!(matches!(
            parse_unix("cat \"$HOME\""),
            Err(TokenError::UnsupportedSyntax)
        ));
        assert!(matches!(
            parse_unix("cat \"`pwd`\""),
            Err(TokenError::UnsupportedSyntax)
        ));
    }

    #[test]
    fn empty_or_unterminated_input_is_refused() {
        assert!(matches!(parse_unix(""), Err(TokenError::Empty)));
        assert!(matches!(parse_unix("   "), Err(TokenError::Empty)));
        assert!(matches!(
            parse_unix("cat 'unterminated"),
            Err(TokenError::UnterminatedQuote)
        ));
        assert!(matches!(parse_unix("cat \"\""), Err(TokenError::EmptyToken)));
    }

    #[test]
    fn the_grant_separator_cannot_enter_a_token() {
        assert!(matches!(
            parse_unix("cat a\u{1f}b"),
            Err(TokenError::SeparatorInToken)
        ));
    }
}
