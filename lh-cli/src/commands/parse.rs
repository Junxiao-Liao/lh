#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub name: String,
    pub args: String,
}

pub fn parse(input: &str) -> Option<Invocation> {
    let trimmed = input.trim_start();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or("").to_owned();
    if name.contains('/') {
        return None;
    }
    let args = parts.next().unwrap_or("").trim().to_owned();
    Some(Invocation { name, args })
}
