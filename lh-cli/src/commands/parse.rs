//! Slash-command parsing: a prompt beginning with `/` names a command and its
//! free-form argument text. Parsing is atomic — an unknown command is reported
//! by the surface and applies no partial operation.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub name: String,
    pub args: String,
}

/// Parses a slash invocation, or `None` when the input is ordinary prompt text.
pub fn parse(input: &str) -> Option<Invocation> {
    let trimmed = input.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or("").to_owned();
    let args = parts.next().unwrap_or("").trim().to_owned();
    Some(Invocation { name, args })
}