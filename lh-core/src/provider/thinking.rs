//! The canonical thinking contract: one float in `[0, 1]` edited through
//! configuration, mapped onto a model's ordered level ladder. Zero means off;
//! one means the model's maximum. The format translates the selected level to
//! the provider's parameter using the catalog-declared style.

/// How a format applies a thinking level: an effort string (`reasoning_effort`,
/// `reasoning.effort`, `output_config.effort`) or a token budget
/// (`thinking.budget_tokens`, legacy Anthropic).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingStyle {
    Effort,
    Budget,
}

impl ThinkingStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Effort => "effort",
            Self::Budget => "budget",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "effort" => Some(Self::Effort),
            "budget" => Some(Self::Budget),
            _ => None,
        }
    }
}

/// A canonical thinking value in `[0, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinkingValue(f64);

impl ThinkingValue {
    pub const OFF: Self = Self(0.0);

    pub fn new(value: f64) -> Option<Self> {
        (value.is_finite() && (0.0..=1.0).contains(&value)).then_some(Self(value))
    }

    pub fn parse(text: &str) -> Option<Self> {
        text.parse::<f64>().ok().and_then(Self::new)
    }

    pub fn as_f64(self) -> f64 {
        self.0
    }

    pub fn is_off(self) -> bool {
        self.0 == 0.0
    }
}

/// Selects the ladder index nearest the canonical value, breaking ties toward
/// less thinking. Levels sit evenly across `[0, 1]`; zero selects nothing (off).
/// An empty ladder accepts zero only, so any positive value returns `None` and
/// the caller refuses it.
pub fn select_level(value: ThinkingValue, levels: &[String]) -> Option<usize> {
    if value.is_off() || levels.is_empty() {
        return None;
    }
    let last = levels.len() - 1;
    let position = |index: usize| {
        if last == 0 {
            1.0
        } else {
            index as f64 / last as f64
        }
    };
    let mut best = 0;
    let mut best_distance = f64::INFINITY;
    for index in 0..levels.len() {
        let distance = (position(index) - value.as_f64()).abs();
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn levels(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_canonical_value_stays_in_the_unit_interval() {
        assert!(ThinkingValue::new(0.0).is_some());
        assert!(ThinkingValue::new(1.0).is_some());
        assert!(ThinkingValue::new(0.5).is_some());
        assert!(ThinkingValue::new(-0.1).is_none());
        assert!(ThinkingValue::new(1.1).is_none());
        assert!(ThinkingValue::new(f64::NAN).is_none());
        assert_eq!(ThinkingValue::parse("0.25").unwrap().as_f64(), 0.25);
        assert!(ThinkingValue::parse("high").is_none());
    }

    #[test]
    fn zero_is_off_and_an_empty_ladder_accepts_zero_only() {
        assert_eq!(
            select_level(ThinkingValue::OFF, &levels(&["low", "high"])),
            None
        );
        assert_eq!(select_level(ThinkingValue::new(0.5).unwrap(), &[]), None);
    }

    #[test]
    fn two_four_and_seven_level_ladders_map_deterministically() {
        let two = levels(&["low", "high"]);
        assert_eq!(
            select_level(ThinkingValue::new(0.2).unwrap(), &two),
            Some(0)
        );
        assert_eq!(
            select_level(ThinkingValue::new(0.8).unwrap(), &two),
            Some(1)
        );
        assert_eq!(
            select_level(ThinkingValue::new(1.0).unwrap(), &two),
            Some(1)
        );

        let four = levels(&["minimal", "low", "medium", "high"]);
        assert_eq!(
            select_level(ThinkingValue::new(1.0).unwrap(), &four),
            Some(3)
        );
        assert_eq!(select_level(ThinkingValue::new(0.0).unwrap(), &four), None);

        let seven = levels(&["a", "b", "c", "d", "e", "f", "g"]);
        assert_eq!(
            select_level(ThinkingValue::new(1.0).unwrap(), &seven),
            Some(6)
        );
        assert_eq!(
            select_level(ThinkingValue::new(0.5).unwrap(), &seven),
            Some(3)
        );
    }

    #[test]
    fn ties_break_toward_less_thinking() {
        let three = levels(&["low", "medium", "high"]);
        assert_eq!(
            select_level(ThinkingValue::new(0.25).unwrap(), &three),
            Some(0)
        );
        assert_eq!(
            select_level(ThinkingValue::new(0.75).unwrap(), &three),
            Some(1)
        );
        let single = levels(&["high"]);
        assert_eq!(
            select_level(ThinkingValue::new(0.3).unwrap(), &single),
            Some(0)
        );
    }
}
