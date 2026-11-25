pub(super) struct ParsedSkill {
    pub(super) name: String,
    pub(super) description: String,
    pub(super) body: String,
}

pub(super) fn parse_skill_markdown(
    fallback_name: &str,
    markdown: &str,
) -> Result<ParsedSkill, String> {
    let (frontmatter, body) = split_frontmatter(markdown);
    let fields = match frontmatter {
        Some(raw) => parse_frontmatter(raw)?,
        None => FrontmatterFields::default(),
    };
    let name = fields
        .name
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    let description = fields
        .description
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    Ok(ParsedSkill {
        name,
        description,
        body: body.trim().to_owned(),
    })
}

#[derive(Default)]
struct FrontmatterFields {
    name: Option<String>,
    description: Option<String>,
}

fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let trimmed = text.trim_start_matches('\u{feff}');
    let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    else {
        return (None, trimmed);
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(&['\r', '\n'][..]);
        if bare == "---" {
            let frontmatter = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return (Some(frontmatter), body);
        }
        offset += line.len();
    }
    (None, trimmed)
}

fn parse_frontmatter(raw: &str) -> Result<FrontmatterFields, String> {
    let mut fields = FrontmatterFields::default();
    for (index, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(format!(
                "invalid skill frontmatter at line {}: expected key: value",
                index + 1
            ));
        };
        let value = unquote(value.trim());
        match key.trim() {
            "name" => fields.name = Some(value),
            "description" => fields.description = Some(value),
            _ => {}
        }
    }
    Ok(fields)
}

fn unquote(text: &str) -> String {
    if text.len() >= 2
        && ((text.starts_with('"') && text.ends_with('"'))
            || (text.starts_with('\'') && text.ends_with('\'')))
    {
        text[1..text.len() - 1].to_owned()
    } else {
        text.to_owned()
    }
}
