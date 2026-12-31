use super::strings;
use crate::ui::{tr, tr_replace};

const SIZE_UNITS: [(&str, u64); 4] = [("GB", 1 << 30), ("MB", 1 << 20), ("KB", 1 << 10), ("B", 1)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum NumberUnit {
    Count,
    Days,
    Seconds,
    Bytes,
}

pub(super) struct NumberSetting {
    smallest: u64,
    largest: u64,
    unit: NumberUnit,
}

impl NumberSetting {
    pub(super) fn of(key: &str) -> Option<Self> {
        let (smallest, unit) = match key {
            "compaction.fallback_context_window" => (4096, NumberUnit::Count),
            "debug_log.max_files" => (0, NumberUnit::Count),
            "bash.foreground.stop_seconds" => (1, NumberUnit::Seconds),
            "dynamic_workflows.max_concurrent_agents"
            | "goal.max_turns"
            | "goal.max_turns_without_progress"
            | "storage.max_sessions_per_project" => (1, NumberUnit::Count),
            "storage.max_session_age_days" => (1, NumberUnit::Days),
            "debug_log.max_bytes" | "storage.max_project_bytes" => (1, NumberUnit::Bytes),
            _ => return None,
        };
        let largest = match key {
            "bash.foreground.stop_seconds" => 86_400,
            "dynamic_workflows.max_concurrent_agents" => 100,
            "goal.max_turns" => 500,
            "goal.max_turns_without_progress" => 20,
            _ => u64::MAX,
        };
        Some(Self {
            smallest,
            largest,
            unit,
        })
    }

    pub(super) fn parse(&self, text: &str) -> Option<u64> {
        let number = match self.unit {
            NumberUnit::Bytes => parse_size(text),
            NumberUnit::Count | NumberUnit::Days | NumberUnit::Seconds => {
                text.trim().parse::<u64>().ok()
            }
        };
        number.filter(|number| (self.smallest..=self.largest).contains(number))
    }

    pub(super) fn editable(&self, stored: &str) -> String {
        match self.unit {
            NumberUnit::Bytes => self.shown(stored),
            NumberUnit::Count | NumberUnit::Days | NumberUnit::Seconds => stored.trim().to_owned(),
        }
    }

    pub(super) fn shown(&self, stored: &str) -> String {
        match (self.unit, stored.trim().parse::<u64>()) {
            (NumberUnit::Bytes, Ok(bytes)) => shown_size(bytes),
            (NumberUnit::Days, Ok(1)) => tr(strings::FORMAT_ONE_DAY),
            (NumberUnit::Days, Ok(days)) => {
                tr_replace(strings::FORMAT_DAYS, &[("{count}", &days.to_string())])
            }
            (NumberUnit::Seconds, Ok(seconds)) => format!("{seconds}s"),
            _ => stored.trim().to_owned(),
        }
    }

    pub(super) fn expected(&self) -> String {
        match self.unit {
            NumberUnit::Bytes => tr(strings::MESSAGE_EXPECTED_SIZE),
            NumberUnit::Count | NumberUnit::Days | NumberUnit::Seconds
                if self.largest < u64::MAX =>
            {
                tr_replace(
                    strings::MESSAGE_EXPECTED_NUMBER_WITHIN,
                    &[
                        ("{smallest}", &self.smallest.to_string()),
                        ("{largest}", &self.largest.to_string()),
                    ],
                )
            }
            NumberUnit::Count | NumberUnit::Days | NumberUnit::Seconds => tr_replace(
                strings::MESSAGE_EXPECTED_NUMBER,
                &[("{smallest}", &self.smallest.to_string())],
            ),
        }
    }
}

fn shown_size(bytes: u64) -> String {
    SIZE_UNITS
        .iter()
        .find(|(_, size)| bytes >= *size && bytes.is_multiple_of(*size))
        .map_or_else(
            || format!("{bytes} B"),
            |(unit, size)| format!("{} {unit}", bytes / size),
        )
}

fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let unit_start = text
        .find(|character: char| character.is_ascii_alphabetic())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(unit_start);
    let unit_size = if unit.is_empty() {
        1
    } else {
        let unit = unit.to_ascii_uppercase();
        SIZE_UNITS
            .iter()
            .find(|(name, _)| *name == unit || name.strip_suffix('B') == Some(unit.as_str()))?
            .1
    };
    let number = number.trim();
    if let Ok(whole) = number.parse::<u64>() {
        return whole.checked_mul(unit_size);
    }
    let bytes = number.parse::<f64>().ok()? * unit_size as f64;
    (bytes.is_finite() && bytes >= 0.0 && bytes < u64::MAX as f64).then_some(bytes.round() as u64)
}
