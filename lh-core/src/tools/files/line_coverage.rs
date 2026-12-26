#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineCoverage {
    ranges: Vec<(u64, u64)>,
}

impl LineCoverage {
    pub(crate) fn add(&mut self, first: u64, last: u64) {
        if first > last {
            return;
        }
        let touches = |&(start, end): &(u64, u64)| {
            start <= last.saturating_add(1) && first <= end.saturating_add(1)
        };
        let (joined, mut apart): (Vec<_>, Vec<_>) = self.ranges.drain(..).partition(touches);
        let merged = joined
            .into_iter()
            .fold((first, last), |(start, end), (other_start, other_end)| {
                (start.min(other_start), end.max(other_end))
            });
        apart.push(merged);
        apart.sort_unstable();
        self.ranges = apart;
    }

    pub(crate) fn add_all(&mut self, other: &Self) {
        for &(first, last) in &other.ranges {
            self.add(first, last);
        }
    }

    pub(crate) fn contains(&self, line: u64) -> bool {
        self.covers(line, line)
    }

    pub(crate) fn covers(&self, first: u64, last: u64) -> bool {
        first > last
            || self
                .ranges
                .iter()
                .any(|&(start, end)| start <= first && last <= end)
    }
}
