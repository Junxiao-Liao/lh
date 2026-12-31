use crate::prompts::on_one_line;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicWorkflowOrigin {
    User,
    Project,
    Model,
}

impl DynamicWorkflowOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
            Self::Model => "model",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "model" => Some(Self::Model),
            _ => None,
        }
    }
}

const LONGEST_DESCRIPTION: usize = 200;

pub fn script_description(script: &str) -> Option<String> {
    let comment: Vec<&str> = script
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty())
        .map_while(|line| line.strip_prefix("--"))
        .take_while(|comment| !comment.starts_with("[[") && !comment.starts_with("[="))
        .map(|comment| comment.trim_start_matches('-').trim())
        .skip_while(|comment| comment.is_empty())
        .take_while(|comment| !comment.is_empty())
        .collect();
    let description = plain_line(&comment.join(" "));
    (!description.is_empty()).then(|| shortened(&description))
}

pub fn with_description(script: &str, description: &str) -> String {
    let description = shortened(&plain_line(description));
    if description.is_empty() || script_description(script).is_some() {
        return script.to_owned();
    }
    format!("-- {description}\n{script}")
}

fn shortened(line: &str) -> String {
    if line.chars().count() <= LONGEST_DESCRIPTION {
        return line.to_owned();
    }
    let kept: String = line.chars().take(LONGEST_DESCRIPTION - 1).collect();
    format!("{}…", kept.trim_end())
}

fn plain_line(text: &str) -> String {
    let visible: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .filter(|character| !is_invisible(*character))
        .collect();
    on_one_line(&visible)
}

fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}
