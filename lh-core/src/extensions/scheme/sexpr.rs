//! The S-expression value the host and the extension VM exchange: parsing,
//! rendering and JSON conversion. Payload alists are lists of two-element
//! lists, so no dotted-pair syntax is needed.

use serde_json::Value as Json;

#[derive(Clone, Debug, PartialEq)]
pub enum Sexpr {
    Symbol(String),
    String(String),
    Integer(i64),
    Float(f64),
    Bool(bool),
    Null,
    List(Vec<Sexpr>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SexprError {
    UnexpectedEnd,
    UnexpectedCharacter(char),
    UnterminatedString,
    InvalidNumber(String),
    TrailingInput,
}

impl std::fmt::Display for SexprError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnexpectedEnd => write!(formatter, "unexpected end of S-expression"),
            Self::UnexpectedCharacter(character) => {
                write!(
                    formatter,
                    "unexpected character {character:?} in S-expression"
                )
            }
            Self::UnterminatedString => write!(formatter, "unterminated string in S-expression"),
            Self::InvalidNumber(text) => {
                write!(formatter, "invalid number {text:?} in S-expression")
            }
            Self::TrailingInput => write!(formatter, "trailing input after S-expression"),
        }
    }
}

impl std::error::Error for SexprError {}

impl Sexpr {
    pub fn symbol(name: &str) -> Self {
        Self::Symbol(name.to_owned())
    }

    pub fn string(text: &str) -> Self {
        Self::String(text.to_owned())
    }

    pub fn as_symbol(&self) -> Option<&str> {
        match self {
            Self::Symbol(name) => Some(name),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Sexpr]> {
        match self {
            Self::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(number) => Some(*number),
            _ => None,
        }
    }

    /// Looks up a key in an alist of two-element lists.
    pub fn alist_get(&self, key: &str) -> Option<&Sexpr> {
        self.as_list()?.iter().find_map(|entry| {
            let pair = entry.as_list()?;
            let matches = pair.len() == 2
                && (pair[0].as_symbol() == Some(key) || pair[0].as_str() == Some(key));
            matches.then(|| &pair[1])
        })
    }

    pub fn render(&self) -> String {
        let mut output = String::new();
        self.write(&mut output);
        output
    }

    fn write(&self, output: &mut String) {
        match self {
            Self::Symbol(name) => output.push_str(name),
            Self::String(text) => write_string(text, output),
            Self::Integer(number) => output.push_str(&number.to_string()),
            Self::Float(number) => output.push_str(&number.to_string()),
            Self::Bool(true) => output.push_str("#t"),
            Self::Bool(false) => output.push_str("#f"),
            Self::Null => output.push_str("#null"),
            Self::List(items) => {
                output.push('(');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        output.push(' ');
                    }
                    item.write(output);
                }
                output.push(')');
            }
        }
    }
}

fn write_string(text: &str, output: &mut String) {
    output.push('"');
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other => output.push(other),
        }
    }
    output.push('"');
}

pub fn parse(text: &str) -> Result<Sexpr, SexprError> {
    let (value, consumed) = parse_prefix(text)?;
    if text[consumed..]
        .chars()
        .any(|character| !character.is_whitespace())
    {
        return Err(SexprError::TrailingInput);
    }
    Ok(value)
}

/// Parses one value from the front of the text, returning the byte offset just
/// past it. `UnexpectedEnd` means more input may complete the value.
pub fn parse_prefix(text: &str) -> Result<(Sexpr, usize), SexprError> {
    let mut parser = Parser {
        characters: text.chars().peekable(),
        byte_offset: 0,
    };
    parser.skip_whitespace();
    let value = parser.value()?;
    Ok((value, parser.byte_offset))
}

struct Parser<I: Iterator<Item = char>> {
    characters: std::iter::Peekable<I>,
    byte_offset: usize,
}

impl<I: Iterator<Item = char>> Parser<I> {
    fn advance(&mut self) -> Option<char> {
        let character = self.characters.next()?;
        self.byte_offset += character.len_utf8();
        Some(character)
    }

    fn skip_whitespace(&mut self) {
        while self
            .characters
            .peek()
            .is_some_and(|character| character.is_whitespace())
        {
            self.advance();
        }
    }

    fn value(&mut self) -> Result<Sexpr, SexprError> {
        match self.characters.peek() {
            None => Err(SexprError::UnexpectedEnd),
            Some('(') => {
                self.advance();
                self.list()
            }
            Some('"') => {
                self.advance();
                self.string()
            }
            Some('#') => self.boolean_or_null(),
            Some(&character) if character == ')' => Err(SexprError::UnexpectedCharacter(character)),
            Some(_) => self.atom(),
        }
    }

    fn list(&mut self) -> Result<Sexpr, SexprError> {
        let mut items = Vec::new();
        loop {
            self.skip_whitespace();
            match self.characters.peek() {
                None => return Err(SexprError::UnexpectedEnd),
                Some(')') => {
                    self.advance();
                    return Ok(Sexpr::List(items));
                }
                _ => items.push(self.value()?),
            }
        }
    }

    fn string(&mut self) -> Result<Sexpr, SexprError> {
        let mut text = String::new();
        loop {
            match self.advance() {
                None => return Err(SexprError::UnterminatedString),
                Some('"') => return Ok(Sexpr::String(text)),
                Some('\\') => match self.advance() {
                    Some('"') => text.push('"'),
                    Some('\\') => text.push('\\'),
                    Some('n') => text.push('\n'),
                    Some('r') => text.push('\r'),
                    Some('t') => text.push('\t'),
                    Some(other) => text.push(other),
                    None => return Err(SexprError::UnterminatedString),
                },
                Some(other) => text.push(other),
            }
        }
    }

    fn boolean_or_null(&mut self) -> Result<Sexpr, SexprError> {
        self.advance();
        let token = self.take_atom();
        match token.as_str() {
            "t" => Ok(Sexpr::Bool(true)),
            "f" => Ok(Sexpr::Bool(false)),
            "null" => Ok(Sexpr::Null),
            _ => Err(SexprError::UnexpectedCharacter('#')),
        }
    }

    fn atom(&mut self) -> Result<Sexpr, SexprError> {
        let token = self.take_atom();
        if token.is_empty() {
            return Err(SexprError::UnexpectedEnd);
        }
        if let Ok(number) = token.parse::<i64>() {
            return Ok(Sexpr::Integer(number));
        }
        if (token.contains('.') || token.contains('e') || token.contains('E'))
            && let Ok(number) = token.parse::<f64>()
        {
            return Ok(Sexpr::Float(number));
        }
        Ok(Sexpr::Symbol(token))
    }

    fn take_atom(&mut self) -> String {
        let mut token = String::new();
        while let Some(&character) = self.characters.peek() {
            if character.is_whitespace() || character == '(' || character == ')' || character == '"'
            {
                break;
            }
            token.push(character);
            self.advance();
        }
        token
    }
}

pub fn from_json(value: &Json) -> Sexpr {
    match value {
        Json::Null => Sexpr::Null,
        Json::Bool(boolean) => Sexpr::Bool(*boolean),
        Json::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Sexpr::Integer(integer)
            } else {
                Sexpr::Float(number.as_f64().unwrap_or_default())
            }
        }
        Json::String(text) => Sexpr::string(text),
        Json::Array(items) => Sexpr::List(items.iter().map(from_json).collect()),
        Json::Object(fields) => Sexpr::List(
            fields
                .iter()
                .map(|(key, value)| Sexpr::List(vec![Sexpr::symbol(key), from_json(value)]))
                .collect(),
        ),
    }
}

pub fn to_json(value: &Sexpr) -> Json {
    match value {
        Sexpr::Null => Json::Null,
        Sexpr::Bool(boolean) => Json::Bool(*boolean),
        Sexpr::Integer(number) => Json::from(*number),
        Sexpr::Float(number) => Json::from(*number),
        Sexpr::String(text) => Json::String(text.clone()),
        Sexpr::Symbol(name) => Json::String(name.clone()),
        Sexpr::List(items) => {
            let key_of = |item: &Sexpr| -> Option<String> {
                let pair = item.as_list()?;
                if pair.len() != 2 {
                    return None;
                }
                pair[0]
                    .as_symbol()
                    .or_else(|| pair[0].as_str())
                    .map(str::to_owned)
            };
            if !items.is_empty() && items.iter().all(|item| key_of(item).is_some()) {
                let fields = items
                    .iter()
                    .filter_map(|item| {
                        let pair = item.as_list()?;
                        Some((key_of(item)?, to_json(&pair[1])))
                    })
                    .collect();
                Json::Object(fields)
            } else {
                Json::Array(items.iter().map(to_json).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_value_round_trips_through_render_and_parse() {
        let value = Sexpr::List(vec![
            Sexpr::symbol("event"),
            Sexpr::symbol("turn_start"),
            Sexpr::List(vec![
                Sexpr::List(vec![Sexpr::symbol("session-id"), Sexpr::string("a\"b\nc")]),
                Sexpr::List(vec![Sexpr::symbol("turn-index"), Sexpr::Integer(3)]),
                Sexpr::List(vec![Sexpr::symbol("ok"), Sexpr::Bool(true)]),
            ]),
        ]);
        assert_eq!(parse(&value.render()).unwrap(), value);
    }

    #[test]
    fn an_alist_lookup_finds_a_key() {
        let alist = parse("((session-id \"abc\") (turn-index 2))").unwrap();
        assert_eq!(alist.alist_get("session-id").unwrap().as_str(), Some("abc"));
        assert_eq!(alist.alist_get("turn-index").unwrap().as_integer(), Some(2));
        assert!(alist.alist_get("missing").is_none());
    }

    #[test]
    fn json_objects_become_alists_and_back() {
        let json: Json = serde_json::from_str(r#"{"command":"ls","timeout":5}"#).unwrap();
        let value = from_json(&json);
        assert_eq!(value.alist_get("command").unwrap().as_str(), Some("ls"));
        assert_eq!(to_json(&value), json);
    }

    #[test]
    fn malformed_input_fails() {
        assert!(parse("(a b").is_err());
        assert!(parse("\"unterminated").is_err());
        assert!(parse("a b").is_err());
        assert!(parse(")").is_err());
        assert!(parse("").is_err());
    }
}
