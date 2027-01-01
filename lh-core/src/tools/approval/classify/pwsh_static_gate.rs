use crate::tools::approval::{
    command_tokens::CommandTokens,
    static_gate::{PathArgumentError, check_native_search_path_arguments},
};

pub(in crate::tools::approval) const ALLOWED_PROGRAMS: &str = "Get-Location, Get-ChildItem, Get-Content, Select-String, Test-Path, Resolve-Path, Get-Item, Measure-Object, rg, fd, fdfind";

#[derive(Clone, Copy)]
struct PwshRule {
    paths_allowed: bool,
    bare: &'static [&'static str],
    value: &'static [&'static str],
    path_value: &'static [&'static str],
    pattern_first: bool,
    pattern_flags: &'static [&'static str],
}

pub(in crate::tools::approval) fn check_path_arguments(
    tokens: &CommandTokens,
) -> Result<Vec<&str>, PathArgumentError<'_>> {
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
        return match check_native_search_path_arguments(&normalized) {
            Ok(paths) => Ok(paths
                .into_iter()
                .filter_map(|path| {
                    tokens
                        .arguments
                        .iter()
                        .find(|arg| arg.as_str() == path)
                        .map(String::as_str)
                })
                .collect()),
            Err(PathArgumentError::DisallowedArgument(bad)) => {
                let argument = tokens
                    .arguments
                    .iter()
                    .find(|arg| arg.as_str() == bad)
                    .map_or(tokens.program.as_str(), String::as_str);
                Err(PathArgumentError::DisallowedArgument(argument))
            }
            Err(PathArgumentError::MissingArgument) => Err(PathArgumentError::MissingArgument),
        };
    }
    let rule = rule_for(&lower).ok_or(PathArgumentError::DisallowedArgument(
        tokens.program.as_str(),
    ))?;
    let arguments = &tokens.arguments;
    let mut paths = Vec::new();
    let mut index = 0;
    let mut pattern_supplied = false;
    while let Some(argument) = arguments.get(index).map(String::as_str) {
        if argument == "--" {
            let rest = arguments.get(index + 1..).unwrap_or_default();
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
            return Ok(paths);
        }
        if argument.starts_with('-') && argument.len() > 1 {
            let flag = argument.to_ascii_lowercase();
            let flag = flag.as_str();
            if rule.path_value.contains(&flag) {
                let value = arguments
                    .get(index + 1)
                    .ok_or(PathArgumentError::MissingArgument)?;
                paths.push(value.as_str());
                if rule.pattern_flags.contains(&flag) {
                    pattern_supplied = true;
                }
                index += 2;
                continue;
            }
            if rule.value.contains(&flag) {
                arguments
                    .get(index + 1)
                    .ok_or(PathArgumentError::MissingArgument)?;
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
            return Err(PathArgumentError::DisallowedArgument(argument));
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

pub(in crate::tools::approval) fn has_rule(tokens: &CommandTokens) -> bool {
    let lower = tokens.program.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "rg" | "rg.exe" | "fd" | "fd.exe" | "fdfind" | "fdfind.exe"
    ) || rule_for(&lower).is_some()
}

const RULE_GET_LOCATION: PwshRule = PwshRule {
    paths_allowed: false,
    bare: &[],
    value: &[],
    path_value: &[],
    pattern_first: false,
    pattern_flags: &[],
};

const RULE_GET_CHILDITEM: PwshRule = PwshRule {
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
};

const RULE_GET_CONTENT: PwshRule = PwshRule {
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
};

const RULE_SELECT_STRING: PwshRule = PwshRule {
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
};

const RULE_TEST_PATH: PwshRule = PwshRule {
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
};

const RULE_RESOLVE_PATH: PwshRule = PwshRule {
    paths_allowed: true,
    bare: &["-relative"],
    value: &[],
    path_value: &["-path", "-literalpath", "-relativebasepath"],
    pattern_first: false,
    pattern_flags: &[],
};

const RULE_GET_ITEM: PwshRule = PwshRule {
    paths_allowed: true,
    bare: &["-force"],
    value: &["-filter", "-include", "-exclude"],
    path_value: &["-path", "-literalpath"],
    pattern_first: false,
    pattern_flags: &[],
};

const RULE_MEASURE_OBJECT: PwshRule = PwshRule {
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
};

fn rule_for(program_lower: &str) -> Option<PwshRule> {
    let rule = match program_lower {
        "get-location" | "gl" | "pwd" => RULE_GET_LOCATION,
        "get-childitem" | "gci" | "ls" | "dir" => RULE_GET_CHILDITEM,
        "get-content" | "gc" | "cat" | "type" => RULE_GET_CONTENT,
        "select-string" | "sls" => RULE_SELECT_STRING,
        "test-path" => RULE_TEST_PATH,
        "resolve-path" | "rvpa" => RULE_RESOLVE_PATH,
        "get-item" | "gi" => RULE_GET_ITEM,
        "measure-object" | "measure" => RULE_MEASURE_OBJECT,
        _ => return None,
    };
    Some(rule)
}
