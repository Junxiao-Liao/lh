use std::borrow::Cow;

use crate::composer::MenuItem;

const ARGUMENTS: &str = "\n\nUser instructions:\n";
const HEADER_PREFIX: &str = "# Skill: ";
const MARKER_PREFIX: &str = "<!-- lh-skill:v1 body-bytes=";
const MARKER_SUFFIX: &str = " -->\n";

pub fn slash_available(name: &str) -> bool {
    valid_slash_name(name) && crate::commands::find(name).is_none()
}

fn valid_slash_name(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn expand_skill(skill: &lh_core::api::skills::SkillDocument, args: &str) -> String {
    let mut text = format!(
        "{HEADER_PREFIX}{} ({})\n\n{MARKER_PREFIX}{}{MARKER_SUFFIX}{}",
        skill.summary.name,
        skill.summary.source.as_str(),
        skill.body.len(),
        skill.body
    );
    if !args.is_empty() {
        text.push_str(ARGUMENTS);
        text.push_str(args);
    }
    text
}

pub fn compact_invocation(text: &str) -> Option<(String, &str)> {
    let without_prefix = text.strip_prefix(HEADER_PREFIX)?;
    let (header, rest) = without_prefix.split_once('\n')?;
    let (name, source) = header.rsplit_once(" (")?;
    let source = source.strip_suffix(')')?;
    if !valid_slash_name(name) || !matches!(source, "project" | "user" | "builtin") {
        return None;
    }

    let marker = rest.strip_prefix('\n')?.strip_prefix(MARKER_PREFIX)?;
    let (digits, content) = marker.split_once(MARKER_SUFFIX)?;
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let body_len = digits.parse::<usize>().ok()?;
    if body_len == 0 {
        return None;
    }
    let tail = content.get(body_len..)?;
    let args = if tail.is_empty() {
        ""
    } else {
        tail.strip_prefix(ARGUMENTS)?
    };
    let compact = if args.is_empty() {
        format!("/{name}")
    } else {
        format!("/{name} {args}")
    };
    Some((compact, name))
}

pub fn display_text(text: &str) -> Cow<'_, str> {
    match compact_invocation(text) {
        Some((compact, _)) => Cow::Owned(compact),
        None => Cow::Borrowed(text),
    }
}

pub fn completion_items(catalog: &lh_core::api::skills::SkillCatalog) -> Vec<MenuItem> {
    let commands = crate::commands::registry().into_iter().map(|command| {
        let name = command.display_label();
        MenuItem {
            search_text: name.clone(),
            name,
            description: rust_i18n::t!(command.description_key).to_string(),
        }
    });
    let skills = catalog
        .summaries
        .iter()
        .filter(|skill| slash_available(&skill.name))
        .map(|skill| {
            let name = format!("/{}", skill.name);
            let description = short_description(&skill.description).to_owned();
            MenuItem {
                search_text: format!("{name} {description}"),
                name,
                description,
            }
        });
    commands.chain(skills).collect()
}

fn short_description(description: &str) -> &str {
    description.lines().next().unwrap_or("").trim()
}
