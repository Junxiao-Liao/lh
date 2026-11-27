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
