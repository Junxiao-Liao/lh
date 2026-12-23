use crate::tools::approval::{
    command_tokens::CommandTokens, static_gate::native_search_path_arguments,
};

#[derive(Clone, Copy)]
struct PwshRule {
    paths_allowed: bool,
    bare: &'static [&'static str],
    value: &'static [&'static str],
    path_value: &'static [&'static str],
    pattern_first: bool,
    pattern_flags: &'static [&'static str],
}

pub(crate) fn path_arguments(tokens: &CommandTokens) -> Option<Vec<&str>> {
    let lower = tokens.program.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "rg" | "rg.exe" | "fd" | "fd.exe" | "fdfind" | "fdfind.exe"
    ) {
        let stripped = lower.strip_suffix(".exe").unwrap_or(&lower);
        let normalized = CommandTokens {
            program: stripped.to_owned(),
            arguments: tokens.arguments.clone(),
        };
        return native_search_path_arguments(&normalized).map(|paths| {
            paths
                .into_iter()
                .filter_map(|path| {
                    tokens
                        .arguments
                        .iter()
                        .find(|arg| arg.as_str() == path)
                        .map(String::as_str)
                })
                .collect()
        });
    }
    let rule = rule_for(&lower)?;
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
        if argument.starts_with('-') && argument.len() > 1 {
            let flag = argument.to_ascii_lowercase();
            let flag = flag.as_str();
            if rule.path_value.contains(&flag) {
                let value = arguments.get(index + 1)?;
                paths.push(value.as_str());
                if rule.pattern_flags.contains(&flag) {
                    pattern_supplied = true;
                }
                index += 2;
                continue;
            }
            if rule.value.contains(&flag) {
                arguments.get(index + 1)?;
                if rule.pattern_flags.contains(&flag) {
                    pattern_supplied = true;
                }
                index += 2;
                continue;
            }
            if rule.bare.contains(&flag) {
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

pub(in crate::tools::approval) fn has_rule(tokens: &CommandTokens) -> bool {
    let lower = tokens.program.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "rg" | "rg.exe" | "fd" | "fd.exe" | "fdfind" | "fdfind.exe"
    ) || rule_for(&lower).is_some()
}

fn rule_for(program_lower: &str) -> Option<PwshRule> {
    let rule = match program_lower {
        "get-location" | "gl" | "pwd" => PwshRule {
            paths_allowed: false,
            bare: &[],
            value: &[],
            path_value: &[],
            pattern_first: false,
            pattern_flags: &[],
        },
        "get-childitem" | "gci" | "ls" | "dir" => PwshRule {
            paths_allowed: true,
            bare: &[
                "-force",
                "-name",
                "-recurse",
                "-directory",
                "-file",
                "-hidden",
                "-readonly",
                "-system",
            ],
            value: &["-filter", "-include", "-exclude", "-depth", "-attributes"],
            path_value: &["-path", "-literalpath"],
            pattern_first: false,
            pattern_flags: &[],
        },
        "get-content" | "gc" | "cat" | "type" => PwshRule {
            paths_allowed: true,
            bare: &["-raw", "-force"],
            value: &[
                "-totalcount",
                "-head",
                "-first",
                "-tail",
                "-last",
                "-readcount",
                "-encoding",
                "-delimiter",
            ],
            path_value: &["-path", "-literalpath"],
            pattern_first: false,
            pattern_flags: &[],
        },
        "select-string" | "sls" => PwshRule {
            paths_allowed: true,
            bare: &[
                "-simplematch",
                "-casesensitive",
                "-quiet",
                "-list",
                "-allmatches",
                "-notmatch",
                "-raw",
            ],
            value: &["-pattern", "-context", "-encoding", "-include", "-exclude"],
            path_value: &["-path", "-literalpath"],
            pattern_first: true,
            pattern_flags: &["-pattern"],
        },
        "test-path" => PwshRule {
            paths_allowed: true,
            bare: &["-isvalid"],
            value: &[
                "-pathtype",
                "-newerthan",
                "-olderthan",
                "-exclude",
                "-include",
                "-filter",
            ],
            path_value: &["-path", "-literalpath"],
            pattern_first: false,
            pattern_flags: &[],
        },
        "resolve-path" | "rvpa" => PwshRule {
            paths_allowed: true,
            bare: &["-relative"],
            value: &[],
            path_value: &["-path", "-literalpath", "-relativebasepath"],
            pattern_first: false,
            pattern_flags: &[],
        },
        "get-item" | "gi" => PwshRule {
            paths_allowed: true,
            bare: &["-force"],
            value: &["-filter", "-include", "-exclude"],
            path_value: &["-path", "-literalpath"],
            pattern_first: false,
            pattern_flags: &[],
        },
        "measure-object" | "measure" => PwshRule {
            paths_allowed: false,
            bare: &[
                "-line",
                "-word",
                "-character",
                "-ignorewhitespace",
                "-sum",
                "-average",
                "-maximum",
                "-minimum",
            ],
            value: &["-property"],
            path_value: &[],
            pattern_first: false,
            pattern_flags: &[],
        },
        _ => return None,
    };
    Some(rule)
}
