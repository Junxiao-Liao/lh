use super::{command_tokens::CommandTokens, shell_kind::ShellKind};

#[derive(Clone, Copy)]
struct Rule {
    paths_allowed: bool,
    bare: &'static [&'static str],
    value: &'static [&'static str],
    inline: &'static [&'static str],
    path_value: &'static [&'static str],
    path_inline: &'static [&'static str],
    short: &'static [char],
    pattern_first: bool,
    pattern_flags: &'static [&'static str],
}

pub fn path_arguments_for(shell: ShellKind, tokens: &CommandTokens) -> Option<Vec<&str>> {
    match shell {
        ShellKind::Bash => bash_path_arguments(tokens, false),
        ShellKind::PowerShell => super::pwsh_static_gate::path_arguments(tokens),
    }
}

pub(super) fn native_search_path_arguments(tokens: &CommandTokens) -> Option<Vec<&str>> {
    bash_path_arguments(tokens, true)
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

pub(super) fn has_rule_for(shell: ShellKind, tokens: &CommandTokens) -> bool {
    match shell {
        ShellKind::Bash => rule_for(tokens).is_some(),
        ShellKind::PowerShell => super::pwsh_static_gate::has_rule(tokens),
    }
}

fn native_search_rule(tokens: &CommandTokens) -> Option<Rule> {
    let rule = match tokens.program.as_str() {
        "rg" => Rule {
            paths_allowed: true,
            bare: RG_BARE,
            value: RG_VALUE,
            inline: RG_INLINE,
            path_value: &["-f", "--file"],
            path_inline: &["--file"],
            short: RG_SHORT,
            pattern_first: true,
            pattern_flags: &["-e", "--regexp", "-f", "--file"],
        },
        "fd" | "fdfind" => Rule {
            paths_allowed: true,
            bare: FD_BARE,
            value: FD_VALUE,
            inline: FD_INLINE,
            path_value: FD_PATH_VALUE,
            path_inline: FD_PATH_INLINE,
            short: FD_SHORT,
            pattern_first: true,
            pattern_flags: &[],
        },
        _ => return None,
    };
    Some(rule)
}

fn rule_for(tokens: &CommandTokens) -> Option<Rule> {
    let rule = match tokens.program.as_str() {
        "pwd" => Rule {
            paths_allowed: false,
            bare: &["-P", "-L"],
            value: &[],
            inline: &[],
            path_value: &[],
            path_inline: &[],
            short: &['P', 'L'],
            pattern_first: false,
            pattern_flags: &[],
        },
        "ls" => Rule {
            paths_allowed: true,
            bare: LS_BARE,
            value: LS_VALUE,
            inline: LS_INLINE,
            path_value: &[],
            path_inline: &[],
            short: LS_SHORT,
            pattern_first: false,
            pattern_flags: &[],
        },
        "cat" => Rule {
            paths_allowed: true,
            bare: CAT_BARE,
            value: &[],
            inline: &[],
            path_value: &[],
            path_inline: &[],
            short: CAT_SHORT,
            pattern_first: false,
            pattern_flags: &[],
        },
        "head" => Rule {
            paths_allowed: true,
            bare: &["-q", "-v", "--quiet", "--verbose"],
            value: &["-n", "-c", "--lines", "--bytes"],
            inline: &["--lines", "--bytes"],
            path_value: &[],
            path_inline: &[],
            short: &['q', 'v'],
            pattern_first: false,
            pattern_flags: &[],
        },
        "tail" => Rule {
            paths_allowed: true,
            bare: &["-q", "-v", "-f", "-F", "--quiet", "--verbose", "--follow"],
            value: &["-n", "-c", "--lines", "--bytes"],
            inline: &["--lines", "--bytes"],
            path_value: &[],
            path_inline: &[],
            short: &['q', 'v', 'f', 'F'],
            pattern_first: false,
            pattern_flags: &[],
        },
        "wc" => Rule {
            paths_allowed: true,
            bare: WC_BARE,
            value: &[],
            inline: &[],
            path_value: &[],
            path_inline: &[],
            short: WC_SHORT,
            pattern_first: false,
            pattern_flags: &[],
        },
        "grep" => Rule {
            paths_allowed: true,
            bare: GREP_BARE,
            value: GREP_VALUE,
            inline: GREP_INLINE,
            path_value: &["-f", "--file"],
            path_inline: &["--file"],
            short: GREP_SHORT,
            pattern_first: true,
            pattern_flags: &["-e", "--regexp", "-f", "--file"],
        },
        "rg" => Rule {
            paths_allowed: true,
            bare: RG_BARE,
            value: RG_VALUE,
            inline: RG_INLINE,
            path_value: &["-f", "--file"],
            path_inline: &["--file"],
            short: RG_SHORT,
            pattern_first: true,
            pattern_flags: &["-e", "--regexp", "-f", "--file"],
        },
        "fd" | "fdfind" => Rule {
            paths_allowed: true,
            bare: FD_BARE,
            value: FD_VALUE,
            inline: FD_INLINE,
            path_value: FD_PATH_VALUE,
            path_inline: FD_PATH_INLINE,
            short: FD_SHORT,
            pattern_first: true,
            pattern_flags: &[],
        },
        _ => return None,
    };
    Some(rule)
}

const LS_BARE: &[&str] = &[
    "-a",
    "-A",
    "-l",
    "-h",
    "-R",
    "-1",
    "-t",
    "-r",
    "-S",
    "-d",
    "-F",
    "-C",
    "-G",
    "-i",
    "-n",
    "-p",
    "-q",
    "-s",
    "-u",
    "-x",
    "--all",
    "--almost-all",
    "--long",
    "--human-readable",
    "--recursive",
    "--directory",
    "--classify",
    "--inode",
    "--numeric-uid-gid",
    "--reverse",
    "--no-color",
    "--color",
];
const LS_VALUE: &[&str] = &["-w", "-T", "-I", "--width", "--tabsize", "--ignore"];
const LS_INLINE: &[&str] = &[
    "--width",
    "--tabsize",
    "--ignore",
    "--hide",
    "--sort",
    "--time",
    "--format",
    "--color",
    "--quoting-style",
    "--block-size",
    "--indicator-style",
    "--time-style",
];
const LS_SHORT: &[char] = &[
    'a', 'A', 'l', 'h', 'R', '1', 't', 'r', 'S', 'd', 'F', 'C', 'G', 'i', 'n', 'p', 'q', 's', 'u',
    'x',
];

const CAT_BARE: &[&str] = &[
    "-n",
    "-b",
    "-s",
    "-E",
    "-T",
    "-v",
    "-A",
    "-e",
    "-t",
    "-u",
    "--number",
    "--number-nonblank",
    "--squeeze-blank",
    "--show-ends",
    "--show-tabs",
    "--show-nonprinting",
];
const CAT_SHORT: &[char] = &['n', 'b', 's', 'E', 'T', 'v', 'A', 'e', 't', 'u'];

const WC_BARE: &[&str] = &[
    "-l",
    "-w",
    "-c",
    "-m",
    "-L",
    "--lines",
    "--words",
    "--bytes",
    "--chars",
    "--max-line-length",
];
const WC_SHORT: &[char] = &['l', 'w', 'c', 'm', 'L'];

const GREP_BARE: &[&str] = &[
    "-i",
    "-v",
    "-n",
    "-r",
    "-l",
    "-L",
    "-c",
    "-w",
    "-x",
    "-E",
    "-F",
    "-G",
    "-P",
    "-s",
    "-q",
    "-H",
    "-h",
    "-o",
    "-a",
    "-I",
    "-b",
    "--ignore-case",
    "--invert-match",
    "--line-number",
    "--recursive",
    "--files-with-matches",
    "--files-without-match",
    "--count",
    "--word-regexp",
    "--line-regexp",
    "--extended-regexp",
    "--fixed-strings",
    "--perl-regexp",
    "--quiet",
    "--silent",
    "--no-messages",
    "--with-filename",
    "--no-filename",
    "--only-matching",
    "--text",
    "--byte-offset",
    "--no-color",
    "--color",
];
const GREP_VALUE: &[&str] = &[
    "-e",
    "-f",
    "-m",
    "-A",
    "-B",
    "-C",
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--include",
    "--exclude",
    "--exclude-dir",
    "--binary-files",
];
const GREP_INLINE: &[&str] = &[
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--include",
    "--exclude",
    "--exclude-dir",
    "--binary-files",
    "--color",
];
const GREP_SHORT: &[char] = &[
    'i', 'v', 'n', 'r', 'l', 'L', 'c', 'w', 'x', 'E', 'F', 'G', 'P', 's', 'q', 'H', 'h', 'o', 'a',
    'I', 'b',
];

const RG_BARE: &[&str] = &[
    "-i",
    "-v",
    "-n",
    "-l",
    "-L",
    "-c",
    "-w",
    "-x",
    "-F",
    "-E",
    "-P",
    "-s",
    "-q",
    "-H",
    "-h",
    "-o",
    "-a",
    "-b",
    "--ignore-case",
    "--invert-match",
    "--line-number",
    "--files-with-matches",
    "--files-without-match",
    "--count",
    "--word-regexp",
    "--line-regexp",
    "--fixed-strings",
    "--quiet",
    "--hidden",
    "--no-ignore",
    "--no-ignore-vcs",
    "--no-ignore-parent",
    "--no-ignore-global",
    "--no-ignore-dot",
    "--no-ignore-exclude",
    "--no-ignore-files",
    "--no-ignore-messages",
    "--no-messages",
    "--with-filename",
    "--no-filename",
    "--only-matching",
    "--text",
    "--byte-offset",
    "--no-color",
    "--color",
];
const RG_VALUE: &[&str] = &[
    "-e",
    "-f",
    "-m",
    "-A",
    "-B",
    "-C",
    "-g",
    "-t",
    "-T",
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--glob",
    "--type",
    "--type-not",
    "--encoding",
];
const RG_INLINE: &[&str] = &[
    "--regexp",
    "--file",
    "--max-count",
    "--after-context",
    "--before-context",
    "--context",
    "--glob",
    "--type",
    "--type-not",
    "--encoding",
    "--color",
];
const RG_SHORT: &[char] = &[
    'i', 'v', 'n', 'l', 'L', 'c', 'w', 'x', 'F', 'E', 'P', 's', 'q', 'H', 'h', 'o', 'a', 'b',
];

const FD_BARE: &[&str] = &[
    "-H",
    "-I",
    "-u",
    "-s",
    "-i",
    "-g",
    "-F",
    "-a",
    "-p",
    "-0",
    "--hidden",
    "--no-hidden",
    "--no-ignore",
    "--ignore",
    "--no-ignore-vcs",
    "--ignore-vcs",
    "--no-ignore-parent",
    "--ignore-parent",
    "--no-require-git",
    "--require-git",
    "--unrestricted",
    "--case-sensitive",
    "--ignore-case",
    "--glob",
    "--regex",
    "--fixed-strings",
    "--exact",
    "--absolute-path",
    "--relative-path",
    "--full-path",
    "--print0",
    "--prune",
    "--one-file-system",
    "--no-follow",
    "--strip-cwd-prefix",
    "--hyperlink",
    "--help",
    "--version",
];
const FD_VALUE: &[&str] = &[
    "-d",
    "--max-depth",
    "--min-depth",
    "--exact-depth",
    "-t",
    "--type",
    "-e",
    "--extension",
    "-S",
    "--size",
    "--changed-within",
    "--changed-before",
    "-o",
    "--owner",
    "-E",
    "--exclude",
    "--format",
    "-c",
    "--color",
    "-j",
    "--threads",
    "--max-results",
    "--path-separator",
    "--batch-size",
    "--gen-completions",
    "--max-buffer-time",
    "--and",
    "--or",
];
const FD_INLINE: &[&str] = &[
    "--max-depth",
    "--min-depth",
    "--exact-depth",
    "--type",
    "--extension",
    "--size",
    "--changed-within",
    "--changed-before",
    "--owner",
    "--exclude",
    "--format",
    "--color",
    "--threads",
    "--max-results",
    "--path-separator",
    "--batch-size",
    "--gen-completions",
    "--max-buffer-time",
    "--and",
    "--or",
    "--strip-cwd-prefix",
    "--hyperlink",
];
const FD_PATH_VALUE: &[&str] = &["--search-path", "--ignore-file"];
const FD_PATH_INLINE: &[&str] = &["--search-path", "--ignore-file"];
const FD_SHORT: &[char] = &['H', 'I', 'u', 's', 'i', 'g', 'F', 'a', 'p', '0'];

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::approval::command_tokens::parse_for;

    fn paths(command: &str) -> Option<Vec<String>> {
        let tokens = parse_for(ShellKind::Bash, command).unwrap();
        path_arguments_for(ShellKind::Bash, &tokens)
            .map(|paths| paths.into_iter().map(str::to_owned).collect())
    }

    #[test]
    fn the_small_allowlist_accepts_its_commands() {
        assert_eq!(paths("pwd"), Some(vec![]));
        assert_eq!(paths("ls -la"), Some(vec![]));
        assert_eq!(paths("cat file.txt"), Some(vec!["file.txt".into()]));
        assert_eq!(paths("head -n 5 file.txt"), Some(vec!["file.txt".into()]));
        assert_eq!(paths("wc -l file.txt"), Some(vec!["file.txt".into()]));
        assert_eq!(
            paths("grep -i pattern file.txt"),
            Some(vec!["file.txt".into()])
        );
        assert_eq!(
            paths("rg --glob='*.rs' pattern src"),
            Some(vec!["src".into()])
        );
        assert_eq!(paths("fd pattern src"), Some(vec!["src".into()]));
        assert_eq!(paths("fdfind -e rs pattern src"), Some(vec!["src".into()]));
        assert_eq!(
            paths("fd --search-path src pattern"),
            Some(vec!["src".into()])
        );
        assert_eq!(
            paths("fd --ignore-file .fdignore pattern"),
            Some(vec![".fdignore".into()])
        );
        assert_eq!(paths("fd -HI pattern"), Some(vec![]));
    }

    #[test]
    fn fd_path_values_are_returned_for_confinement() {
        assert_eq!(
            paths("fd --search-path /etc pattern"),
            Some(vec!["/etc".into()])
        );
        assert_eq!(
            paths("fd --ignore-file /etc/passwd pattern"),
            Some(vec!["/etc/passwd".into()])
        );
    }

    #[test]
    fn a_pattern_is_not_a_path_but_a_pattern_file_is() {
        assert_eq!(
            paths("grep pattern file.txt"),
            Some(vec!["file.txt".into()])
        );
        assert_eq!(
            paths("grep -e pattern file.txt"),
            Some(vec!["file.txt".into()])
        );
        assert_eq!(
            paths("grep -f patterns.txt file.txt"),
            Some(vec!["patterns.txt".into(), "file.txt".into()])
        );
        assert_eq!(
            paths("grep --file=patterns.txt file.txt"),
            Some(vec!["patterns.txt".into(), "file.txt".into()])
        );
    }

    #[test]
    fn unknown_flags_and_programs_fall_through() {
        for command in [
            "ls --unknown",
            "head -n5 file.txt",
            "ls -w80",
            "pwd extra",
            "git status",
            "git diff HEAD",
            "git diff --output=out file.txt",
            "rg --pre cat pattern",
            "grep -R pattern .",
            "fd -x rm",
            "fd -X rm",
            "fd --exec rm",
            "fd --exec-batch rm",
            "fd -l",
            "fd --list-details",
            "fd -L pattern",
            "fd --follow pattern",
            "fd -C subdir pattern",
            "fd --base-directory subdir pattern",
            "find . -name x",
            "echo hello",
        ] {
            assert_eq!(paths(command), None, "{command} must fall through");
        }
    }

    #[test]
    fn short_bundles_and_inline_values_are_accepted() {
        assert_eq!(paths("ls -la"), Some(vec![]));
        assert_eq!(paths("ls --color=auto"), Some(vec![]));
        assert_eq!(paths("cat -n file.txt"), Some(vec!["file.txt".into()]));
    }

    #[test]
    fn a_separator_makes_the_rest_paths() {
        assert_eq!(paths("cat -- -n"), Some(vec!["-n".into()]));
        assert_eq!(
            paths("grep -- pattern file.txt"),
            Some(vec!["file.txt".into()])
        );
    }
}
