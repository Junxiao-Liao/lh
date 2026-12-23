use crate::tools::approval::{
    command_tokens::CommandTokens,
    shell_kind::ShellKind,
    static_gate_rules::{native_search_rule, rule_for},
};

pub(crate) fn path_arguments_for(shell: ShellKind, tokens: &CommandTokens) -> Option<Vec<&str>> {
    match shell {
        ShellKind::Bash => bash_path_arguments(tokens, false),
        ShellKind::PowerShell => crate::tools::approval::pwsh_static_gate::path_arguments(tokens),
    }
}

pub(in crate::tools::approval) fn native_search_path_arguments(
    tokens: &CommandTokens,
) -> Option<Vec<&str>> {
    bash_path_arguments(tokens, true)
}

pub(in crate::tools::approval) fn has_rule_for(shell: ShellKind, tokens: &CommandTokens) -> bool {
    match shell {
        ShellKind::Bash => rule_for(tokens).is_some(),
        ShellKind::PowerShell => crate::tools::approval::pwsh_static_gate::has_rule(tokens),
    }
}

fn bash_path_arguments(tokens: &CommandTokens, search_only: bool) -> Option<Vec<&str>> {
    let rule = if search_only {
        native_search_rule(tokens)?
    } else {
        rule_for(tokens)?
    };
    let arguments = &tokens.arguments;
    let mut paths = Vec::new();
    let mut index = 0;
    let mut pattern_supplied = false;
    while index < arguments.len() {
        let argument = arguments[index].as_str();
        if argument == "--" {
            if !rule.paths_allowed {
                return None;
            }
            let rest = &arguments[index + 1..];
            let mut rest_index = 0;
            if rule.pattern_first && !pattern_supplied {
                if rest.is_empty() {
                    return None;
                }
                rest_index = 1;
            }
            paths.extend(rest[rest_index..].iter().map(String::as_str));
            return Some(paths);
        }
        if is_flag(argument) {
            if rule.path_value.contains(&argument) {
                let value = arguments.get(index + 1)?;
                paths.push(value.as_str());
                if rule.pattern_flags.contains(&argument) {
                    pattern_supplied = true;
                }
                index += 2;
                continue;
            }
            if rule.value.contains(&argument) {
                arguments.get(index + 1)?;
                if rule.pattern_flags.contains(&argument) {
                    pattern_supplied = true;
                }
                index += 2;
                continue;
            }
            if rule.bare.contains(&argument) {
                index += 1;
                continue;
            }
            if let Some((flag, value)) = argument.split_once('=') {
                if rule.path_inline.contains(&flag) {
                    paths.push(value);
                    if rule.pattern_flags.contains(&flag) {
                        pattern_supplied = true;
                    }
                    index += 1;
                    continue;
                }
                if rule.inline.contains(&flag) {
                    if rule.pattern_flags.contains(&flag) {
                        pattern_supplied = true;
                    }
                    index += 1;
                    continue;
                }
            }
            if is_short_bundle(argument, rule.short) {
                index += 1;
                continue;
            }
            return None;
        }
        if !rule.paths_allowed {
            return None;
        }
        if rule.pattern_first && !pattern_supplied {
            pattern_supplied = true;
            index += 1;
            continue;
        }
        paths.push(argument);
        index += 1;
    }
    Some(paths)
}

fn is_flag(argument: &str) -> bool {
    argument.starts_with('-') && argument.len() > 1
}

fn is_short_bundle(argument: &str, short: &[char]) -> bool {
    argument.starts_with('-')
        && !argument.starts_with("--")
        && argument.len() > 2
        && argument[1..]
            .chars()
            .all(|character| short.contains(&character))
}
