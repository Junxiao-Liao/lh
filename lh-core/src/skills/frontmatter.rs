use rust_i18n::t;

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
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    let description = fields
        .description
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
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
    let lines: Vec<&str> = raw.lines().collect();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || indentation(line) > 0 {
            index += 1;
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(t!(
                super::strings::INVALID_FRONTMATTER,
                line = (index + 1).to_string()
            )
            .to_string());
        };
        let key = key.trim();
        let value = value.trim();
        let parsed = if is_block_scalar_indicator(value) {
            let (parsed, next) = parse_block_scalar(&lines, index + 1, value);
            index = next;
            parsed
        } else {
            let mut parsed = unquote(value);
            let continuation_is_scalar = !parsed.is_empty()
                || lines
                    .get(index + 1)
                    .is_some_and(|line| !is_nested_block_line(line));
            let mut next = index + 1;
            while next < lines.len() {
                let continuation = lines[next];
                let continuation_trimmed = continuation.trim();
                if continuation_trimmed.is_empty()
                    || continuation_trimmed.starts_with('#')
                    || indentation(continuation) == 0
                {
                    break;
                }
                if continuation_is_scalar && matches!(key, "name" | "description") {
                    if !parsed.is_empty() {
                        parsed.push(' ');
                    }
                    parsed.push_str(continuation_trimmed);
                }
                next += 1;
            }
            index = next;
            parsed
        };
        match key {
            "name" => fields.name = Some(parsed),
            "description" => fields.description = Some(parsed),
            _ => {}
        }
    }
    Ok(fields)
}

fn indentation(line: &str) -> usize {
    line.bytes()
        .take_while(|byte| matches!(*byte, b' ' | b'\t'))
        .count()
}

fn is_block_scalar_indicator(value: &str) -> bool {
    matches!(value, ">" | ">-" | ">+" | "|" | "|-" | "|+")
}

fn is_nested_block_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed == "-" || trimmed.starts_with("- ") || trimmed.contains(':')
}

fn parse_block_scalar(lines: &[&str], start: usize, indicator: &str) -> (String, usize) {
    let mut end = start;
    let mut content = Vec::new();
    while end < lines.len() {
        let line = lines[end];
        if line.trim().is_empty() {
            content.push("");
            end += 1;
            continue;
        }
        if indentation(line) == 0 {
            break;
        }
        content.push(line);
        end += 1;
    }
    let content_indent = content
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| indentation(line))
        .min()
        .unwrap_or(1);
    let stripped: Vec<&str> = content
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                ""
            } else {
                line.get(content_indent..).unwrap_or("")
            }
        })
        .collect();
    let body = if indicator.starts_with('|') {
        literal_scalar(&stripped)
    } else {
        folded_scalar(&stripped)
    };
    (apply_chomping(body, indicator), end)
}

fn literal_scalar(lines: &[&str]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut output = String::new();
    for line in lines {
        output.push_str(line);
        output.push('\n');
    }
    output
}

fn folded_scalar(lines: &[&str]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut output = String::new();
    let mut blank_lines = 0usize;
    for line in lines {
        if line.is_empty() {
            blank_lines += 1;
            continue;
        }
        if !output.is_empty() {
            if blank_lines > 0 {
                output.push_str(&"\n".repeat(blank_lines));
            } else {
                output.push(' ');
            }
        } else if blank_lines > 0 {
            output.push_str(&"\n".repeat(blank_lines));
        }
        output.push_str(line);
        blank_lines = 0;
    }
    if !output.is_empty() {
        output.push('\n');
        output.push_str(&"\n".repeat(blank_lines));
    }
    output
}

fn apply_chomping(body: String, indicator: &str) -> String {
    if indicator.ends_with('+') {
        return body;
    }
    let stripped = body.trim_end_matches('\n').to_owned();
    if indicator.ends_with('-') || stripped.is_empty() {
        stripped
    } else {
        format!("{stripped}\n")
    }
}

fn unquote(text: &str) -> String {
    if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') {
        return text[1..text.len() - 1].replace("''", "'");
    }
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        return unescape_double_quoted(&text[1..text.len() - 1]);
    }
    text.to_owned()
}

fn unescape_double_quoted(text: &str) -> String {
    let mut output = String::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next() {
            Some('"') => output.push('"'),
            Some('\\') => output.push('\\'),
            Some('n') => output.push('\n'),
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
            None => output.push('\\'),
        }
    }
    output
}
