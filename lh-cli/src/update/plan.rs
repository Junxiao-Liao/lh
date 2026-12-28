use std::path::Path;

use rust_i18n::t;

use crate::cli_ui;

use super::{
    strings::{
        CHECK_AVAILABLE, CHECK_UP_TO_DATE, DATA_NOT_PRESENT, UNINSTALL_DATA_KEPT,
        UNINSTALL_PATH_HINT, UNINSTALL_REMOVE_BINARY, UNINSTALL_REMOVE_DATA_HINT, UNINSTALLED,
        UNINSTALLED_PURGED, UP_TO_DATE, UPDATED,
    },
    types::{ReleaseVariant, UninstallOutcome, UpdateError, UpdateOutcome},
};

pub(super) const DEFAULT_GITHUB_REPO: &str = "Junxiao-Liao/lh";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArchiveFormat {
    TarGz,
    Zip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PlatformTarget {
    pub triple: &'static str,
    pub format: ArchiveFormat,
    pub binary_name: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReleaseEndpoints {
    pub api_base: String,
    pub download_base: String,
}

impl ReleaseEndpoints {
    pub(super) fn resolve(
        repo: Option<&str>,
        api_override: Option<&str>,
        download_override: Option<&str>,
    ) -> Self {
        let repo = repo
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_GITHUB_REPO);
        let api_base = api_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(
                || format!("https://api.github.com/repos/{repo}/releases"),
                |value| value.trim_end_matches('/').to_owned(),
            );
        let download_base = download_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map_or_else(
                || format!("https://github.com/{repo}/releases/download"),
                |value| value.trim_end_matches('/').to_owned(),
            );
        Self {
            api_base,
            download_base,
        }
    }

    pub(super) fn releases_url(&self) -> String {
        self.api_base.clone()
    }

    pub(super) fn tag_metadata_url(&self, tag: &str) -> String {
        format!("{}/tags/{tag}", self.api_base)
    }

    pub(super) fn checksums_url(&self, tag: &str) -> String {
        format!("{}/{tag}/SHA256SUMS.txt", self.download_base)
    }

    pub(super) fn asset_url(&self, tag: &str, asset_name: &str) -> String {
        format!("{}/{tag}/{asset_name}", self.download_base)
    }
}

pub(super) fn platform_target(os: &str, arch: &str) -> Result<PlatformTarget, UpdateError> {
    match (os, arch) {
        ("linux", "x86_64") => Ok(PlatformTarget {
            triple: "x86_64-unknown-linux-gnu",
            format: ArchiveFormat::TarGz,
            binary_name: "lh",
        }),
        ("linux", "aarch64") => Ok(PlatformTarget {
            triple: "aarch64-unknown-linux-gnu",
            format: ArchiveFormat::TarGz,
            binary_name: "lh",
        }),
        ("macos", "aarch64") => Ok(PlatformTarget {
            triple: "aarch64-apple-darwin",
            format: ArchiveFormat::TarGz,
            binary_name: "lh",
        }),
        ("windows", "x86_64") => Ok(PlatformTarget {
            triple: "x86_64-pc-windows-msvc",
            format: ArchiveFormat::Zip,
            binary_name: "lh.exe",
        }),
        _ => Err(UpdateError::UnsupportedPlatform(format!("{os}/{arch}"))),
    }
}

pub(super) fn asset_name(variant: ReleaseVariant, target: PlatformTarget) -> String {
    let ext = match target.format {
        ArchiveFormat::TarGz => "tar.gz",
        ArchiveFormat::Zip => "zip",
    };
    format!("lh-{}-{}.{ext}", variant.as_str(), target.triple)
}

pub(super) fn validate_tag(raw: &str) -> Result<String, UpdateError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(UpdateError::InvalidTag(raw.to_owned()));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn same_release(current_version: &str, target_tag: &str) -> bool {
    current_version.trim() == target_tag.trim()
}

pub(super) fn is_up_to_date(current_version: &str, target_tag: &str) -> bool {
    if same_release(current_version, target_tag) {
        return true;
    }
    match (parse_semver(current_version), parse_semver(target_tag)) {
        (Some(cur), Some(tgt)) => cur >= tgt,
        _ => false,
    }
}

pub(super) fn parse_rfc3339_timestamp(raw: &str) -> Option<(i64, u32)> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    if bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b't' | b' '))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let year = trimmed.get(0..4)?.parse::<i64>().ok()?;
    let month = trimmed.get(5..7)?.parse::<u32>().ok()?;
    let day = trimmed.get(8..10)?.parse::<u32>().ok()?;
    let hour = trimmed.get(11..13)?.parse::<i64>().ok()?;
    let minute = trimmed.get(14..16)?.parse::<i64>().ok()?;
    let second = trimmed.get(17..19)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }
    let mut rest = trimmed.get(19..)?;
    let nanos = if let Some(after_dot) = rest.strip_prefix('.') {
        let digit_count = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        if digit_count == 0 {
            return None;
        }
        let frac_str = &after_dot[..digit_count];
        rest = &after_dot[digit_count..];
        parse_nanos(frac_str)?
    } else {
        0
    };
    let offset_secs = match rest {
        "Z" | "z" => 0_i64,
        _ => {
            let (sign, hm) = if let Some(hm) = rest.strip_prefix('+') {
                (1_i64, hm)
            } else {
                (-1_i64, rest.strip_prefix('-')?)
            };
            let (off_h, off_m) = hm.split_once(':')?;
            if off_h.len() != 2 || off_m.len() != 2 {
                return None;
            }
            let hours = off_h.parse::<i64>().ok()?;
            let mins = off_m.parse::<i64>().ok()?;
            if !(0..=23).contains(&hours) || !(0..=59).contains(&mins) {
                return None;
            }
            sign * (hours * 3600 + mins * 60)
        }
    };
    let days = days_from_civil(year, month, day);
    let unix_secs = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?
        .checked_sub(offset_secs)?;
    Some((unix_secs, nanos))
}

fn parse_nanos(frac: &str) -> Option<u32> {
    let mut value = 0_u32;
    let mut digits = 0_u32;
    for byte in frac.bytes().take(9) {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10 + u32::from(byte - b'0');
        digits += 1;
    }
    for _ in digits..9 {
        value *= 10;
    }
    Some(value)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let yoe = adjusted_year - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PrereleaseToken {
    Number(u64),
    Text(String),
}

fn parse_prerelease_tokens(raw: &str) -> Vec<PrereleaseToken> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut current_is_digit = None;
    for ch in raw.chars() {
        if matches!(ch, '.' | '-') {
            if !current.is_empty() {
                push_prerelease_token(&mut tokens, &mut current, current_is_digit == Some(true));
                current_is_digit = None;
            }
            continue;
        }
        let is_digit = ch.is_ascii_digit();
        if let Some(prev_is_digit) = current_is_digit
            && prev_is_digit != is_digit
        {
            push_prerelease_token(&mut tokens, &mut current, prev_is_digit);
        }
        current.push(ch);
        current_is_digit = Some(is_digit);
    }
    if !current.is_empty() {
        push_prerelease_token(&mut tokens, &mut current, current_is_digit == Some(true));
    }
    tokens
}

fn push_prerelease_token(tokens: &mut Vec<PrereleaseToken>, buf: &mut String, is_digit: bool) {
    let value = std::mem::take(buf);
    if is_digit && let Ok(number) = value.parse::<u64>() {
        tokens.push(PrereleaseToken::Number(number));
    } else {
        tokens.push(PrereleaseToken::Text(value));
    }
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool, Vec<PrereleaseToken>)> {
    let trimmed = raw.trim();
    let without_build = trimmed
        .split_once('+')
        .map_or(trimmed, |(before, _)| before);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let is_stable = pre.is_none();
    let pre_tokens = pre.map_or_default(parse_prerelease_tokens);
    Some((major, minor, patch, is_stable, pre_tokens))
}

pub(super) fn find_expected_checksum(
    checksums_text: &str,
    asset: &str,
) -> Result<String, UpdateError> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(raw_name) = parts.next() else {
            continue;
        };
        let normalized_name = raw_name.trim_start_matches('*').trim_start_matches("./");
        if normalized_name == asset
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(UpdateError::ChecksumMissing(asset.to_owned()))
}

pub(super) fn format_update_outcome(
    outcome: &UpdateOutcome,
    user_data_dir: &Path,
    styled: bool,
) -> String {
    if outcome.check_only {
        if is_up_to_date(&outcome.current_tag, &outcome.target_tag) {
            let text = t!(
                CHECK_UP_TO_DATE,
                current = outcome.current_tag.as_str(),
                variant = outcome.variant.as_str()
            )
            .to_string();
            return cli_ui::format_ok(&text, styled);
        }
        let text = t!(
            CHECK_AVAILABLE,
            current = outcome.current_tag.as_str(),
            target = outcome.target_tag.as_str(),
            variant = outcome.variant.as_str()
        )
        .to_string();
        return cli_ui::format_note(&text, styled);
    }
    if !outcome.updated {
        let text = t!(
            UP_TO_DATE,
            current = outcome.current_tag.as_str(),
            variant = outcome.variant.as_str()
        )
        .to_string();
        return cli_ui::format_ok(&text, styled);
    }
    let text = t!(
        UPDATED,
        current = outcome.current_tag.as_str(),
        target = outcome.target_tag.as_str(),
        variant = outcome.variant.as_str(),
        path = outcome.binary_path.display().to_string(),
        state = user_data_dir.display().to_string()
    )
    .to_string();
    format_first_line_ok(&text, styled)
}

pub(super) fn format_uninstall_plan(
    binary_path: &Path,
    user_data_dir: &Path,
    user_data_bytes: Option<u64>,
    styled: bool,
) -> String {
    let heading = cli_ui::format_heading("lh uninstall", styled);
    let data_status = match user_data_bytes {
        Some(bytes) => format!(
            "{} ({})",
            user_data_dir.display(),
            cli_ui::format_bytes(bytes)
        ),
        None => t!(DATA_NOT_PRESENT, path = user_data_dir.display().to_string()).to_string(),
    };
    let bar = cli_ui::format_tone("36", "│ ", styled);
    let lines = [
        heading,
        format!(
            "  {}",
            t!(
                UNINSTALL_REMOVE_BINARY,
                path = binary_path.display().to_string()
            )
        ),
        String::new(),
        format!(
            "  {bar}{}",
            t!(UNINSTALL_DATA_KEPT, status = data_status.as_str())
        ),
        format!("  {bar}{}", t!(UNINSTALL_REMOVE_DATA_HINT)),
    ];
    lines.join("\n")
}

pub(super) fn format_uninstall_outcome(outcome: &UninstallOutcome, styled: bool) -> String {
    let key = if outcome.removed_user_data {
        UNINSTALLED_PURGED
    } else {
        UNINSTALLED
    };
    let base = t!(
        key,
        binary = outcome.removed_binary.display().to_string(),
        state = outcome.user_data_directory.display().to_string(),
        cache = outcome.cache_directory.display().to_string(),
        config = outcome.config_directory.display().to_string(),
        logs = outcome.state_directory.display().to_string()
    )
    .to_string();
    let mut out = format_first_line_ok(&base, styled);
    if let Some(bin_dir) = outcome
        .removed_binary
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        let reminder = t!(UNINSTALL_PATH_HINT, path = bin_dir.display().to_string()).to_string();
        out.push('\n');
        out.push_str(&cli_ui::format_note(&reminder, styled));
    }
    out
}

fn format_first_line_ok(text: &str, styled: bool) -> String {
    match text.split_once('\n') {
        Some((first, rest)) => format!("{}\n{rest}", cli_ui::format_ok(first, styled)),
        None => cli_ui::format_ok(text, styled),
    }
}
