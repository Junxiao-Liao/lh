use crate::tools::approval::{
    command_tokens::CommandTokens,
    shell_kind::ShellKind,
    static_gate_rules::{native_search_rule, rule_for},
};

pub(in crate::tools::approval) enum PathArgumentError<'a> {
    DisallowedArgument(&'a str),
    MissingArgument,
}

const BASH_ALLOWED_PROGRAMS: &str = "pwd, ls, cat, head, tail, wc, grep, rg, fd, fdfind";

pub(in crate::tools::approval) fn allowed_programs(shell: ShellKind) -> &'static str {
    match shell {
        ShellKind::Bash => BASH_ALLOWED_PROGRAMS,
        ShellKind::PowerShell => crate::tools::approval::pwsh_static_gate::ALLOWED_PROGRAMS,
    }
}

pub(crate) fn path_arguments_for(shell: ShellKind, tokens: &CommandTokens) -> Option<Vec<&str>> {
    check_path_arguments_for(shell, tokens).ok()
}

pub(in crate::tools::approval) fn check_path_arguments_for(
    shell: ShellKind,
    tokens: &CommandTokens,
) -> Result<Vec<&str>, PathArgumentError<'_>> {
    match shell {
        ShellKind::Bash => bash_path_arguments(tokens, false),
        ShellKind::PowerShell => {
            crate::tools::approval::pwsh_static_gate::check_path_arguments(tokens)
        }
    }
}

pub(in crate::tools::approval) fn check_native_search_path_arguments(
    tokens: &CommandTokens,
) -> Result<Vec<&str>, PathArgumentError<'_>> {
    bash_path_arguments(tokens, true)
}

pub(in crate::tools::approval) fn has_rule_for(shell: ShellKind, tokens: &CommandTokens) -> bool {
    match shell {
        ShellKind::Bash => rule_for(tokens).is_some(),
        ShellKind::PowerShell => crate::tools::approval::pwsh_static_gate::has_rule(tokens),
    }
}

fn bash_path_arguments(
    tokens: &CommandTokens,
    search_only: bool,
) -> Result<Vec<&str>, PathArgumentError<'_>> {
    let rule = if search_only {
        native_search_rule(tokens)
    } else {
        rule_for(tokens)
    }
    .ok_or(PathArgumentError::DisallowedArgument(
        tokens.program.as_str(),
    ))?;
    let arguments = &tokens.arguments;
    let mut paths = Vec::new();
    let mut index = 0;
    let mut pattern_supplied = false;
    while let Some(argument) = arguments.get(index).map(String::as_str) {
        if argument == "--" {
            return collect_after_separator(
                &rule,
                arguments.get(index + 1..).unwrap_or_default(),
                pattern_supplied,
                paths,
            );
        }
        if is_flag(argument) {
            index = consume_flag(&rule, arguments, index, &mut paths, &mut pattern_supplied)?;
            continue;
        }
        if !rule.paths_allowed {
            return Err(PathArgumentError::DisallowedArgument(argument));
        }
        if rule.pattern_first && !pattern_supplied {
            pattern_supplied = true;
            index += 1;
            continue;
        }
        paths.push(argument);
        index += 1;
    }
    Ok(paths)
}

fn collect_after_separator<'a>(
    rule: &crate::tools::approval::static_gate_rules::Rule,
    rest: &'a [String],
    pattern_supplied: bool,
    mut paths: Vec<&'a str>,
) -> Result<Vec<&'a str>, PathArgumentError<'a>> {
    if !rule.paths_allowed {
        return Err(PathArgumentError::DisallowedArgument(
            rest.first().map_or("--", String::as_str),
        ));
    }
    let rest = if rule.pattern_first && !pattern_supplied {
        let (_, tail) = rest
            .split_first()
            .ok_or(PathArgumentError::MissingArgument)?;
        tail
    } else {
        rest
    };
    paths.extend(rest.iter().map(String::as_str));
    Ok(paths)
}

fn consume_flag<'a>(
    rule: &crate::tools::approval::static_gate_rules::Rule,
    arguments: &'a [String],
    index: usize,
    paths: &mut Vec<&'a str>,
    pattern_supplied: &mut bool,
) -> Result<usize, PathArgumentError<'a>> {
    let argument = arguments
        .get(index)
        .map(String::as_str)
        .ok_or(PathArgumentError::MissingArgument)?;
    if rule.path_value.contains(&argument) {
        let value = arguments
            .get(index + 1)
            .ok_or(PathArgumentError::MissingArgument)?;
        paths.push(value.as_str());
        if rule.pattern_flags.contains(&argument) {
            *pattern_supplied = true;
        }
        return Ok(index + 2);
    }
    if rule.value.contains(&argument) {
        arguments
            .get(index + 1)
            .ok_or(PathArgumentError::MissingArgument)?;
        if rule.pattern_flags.contains(&argument) {
            *pattern_supplied = true;
        }
        return Ok(index + 2);
    }
    if rule.bare.contains(&argument) || is_short_bundle(argument, rule.short) {
        return Ok(index + 1);
    }
    if let Some((flag, value)) = argument.split_once('=') {
        if rule.path_inline.contains(&flag) {
            paths.push(value);
            if rule.pattern_flags.contains(&flag) {
                *pattern_supplied = true;
            }
            return Ok(index + 1);
        }
        if rule.inline.contains(&flag) {
            if rule.pattern_flags.contains(&flag) {
                *pattern_supplied = true;
            }
            return Ok(index + 1);
        }
    }
    Err(PathArgumentError::DisallowedArgument(argument))
}

fn is_flag(argument: &str) -> bool {
    argument.starts_with('-') && argument.len() > 1
}

fn is_short_bundle(argument: &str, short: &[char]) -> bool {
    argument.strip_prefix('-').is_some_and(|rest| {
        !rest.starts_with('-')
            && rest.len() > 1
            && rest.chars().all(|character| short.contains(&character))
    })
}
