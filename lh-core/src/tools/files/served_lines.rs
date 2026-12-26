use crate::tools::results::{Omission, OutputLimits, ReachedLimit};

#[derive(Clone, Copy, Debug)]
pub(crate) struct LineRange {
    pub first: u64,
    pub count: Option<u64>,
    pub limits: OutputLimits,
}

#[derive(Debug, PartialEq)]
pub(crate) struct ServedLines {
    pub text: String,
    pub first_line: u64,
    pub last_line: u64,
    pub total_lines: u64,
    pub omission: Option<Omission>,
}

impl ServedLines {
    pub(crate) fn ends_inside_a_line(&self) -> bool {
        self.omission
            .as_ref()
            .is_some_and(|omission| omission.first_line_partial)
    }
}

pub(crate) fn serve_lines(text: &str, range: LineRange) -> ServedLines {
    let mut lines = LineCollector::new(range);
    lines.push(text);
    lines.finish()
}

pub(super) struct LineCollector {
    range: LineRange,
    line: u64,
    line_bytes: u64,
    text: String,
    whole_lines_bytes: usize,
    served_lines: u64,
    selected_lines: u64,
    selected_bytes: u64,
    stopped_by: Option<ReachedLimit>,
    cut_line_bytes: Option<u64>,
}

impl LineCollector {
    pub(super) fn new(range: LineRange) -> Self {
        Self {
            range,
            line: 1,
            line_bytes: 0,
            text: String::new(),
            whole_lines_bytes: 0,
            served_lines: 0,
            selected_lines: 0,
            selected_bytes: 0,
            stopped_by: None,
            cut_line_bytes: None,
        }
    }

    pub(super) fn push(&mut self, text: &str) {
        for piece in text.split_inclusive('\n') {
            match piece.strip_suffix('\n') {
                Some(end_of_line) => {
                    self.extend_line(end_of_line);
                    self.end_line();
                }
                None => self.extend_line(piece),
            }
        }
    }

    pub(super) fn finish(mut self) -> ServedLines {
        let ends_without_newline = self.line_bytes > 0;
        if ends_without_newline {
            let last_line = self.line;
            self.end_line();
            let served_to_the_end = self.cut_line_bytes.is_none()
                && self.range.first + self.served_lines == last_line + 1;
            if served_to_the_end {
                self.text.pop();
            }
        }
        let cut = self.cut_line_bytes.is_some() || self.served_lines < self.selected_lines;
        let omission = cut.then(|| Omission {
            reached_limit: self.stopped_by.unwrap_or(ReachedLimit::Lines),
            omitted_lines: self.selected_lines - self.served_lines,
            omitted_bytes: self
                .cut_line_bytes
                .unwrap_or(self.selected_bytes)
                .saturating_sub(self.text.len() as u64),
            first_line_partial: self.cut_line_bytes.is_some(),
        });
        ServedLines {
            text: self.text,
            first_line: self.range.first,
            last_line: (self.range.first + self.served_lines).saturating_sub(1),
            total_lines: self.line - 1,
            omission,
        }
    }

    fn is_selected(&self) -> bool {
        self.line >= self.range.first
            && self
                .range
                .count
                .is_none_or(|count| self.line - self.range.first < count)
    }

    fn fits(&self) -> bool {
        self.whole_lines_bytes as u64 + self.line_bytes < self.range.limits.max_bytes
    }

    fn extend_line(&mut self, text: &str) {
        self.line_bytes += text.len() as u64;
        if self.stopped_by.is_some() || !self.is_selected() || text.is_empty() {
            return;
        }
        if self.served_lines >= self.range.limits.max_lines {
            self.stopped_by = Some(ReachedLimit::Lines);
        } else if self.fits() {
            self.text.push_str(text);
        } else if self.served_lines == 0 {
            let room = (self.range.limits.max_bytes as usize).saturating_sub(self.text.len());
            self.text.push_str(cut_at_char_boundary(text, room));
            self.served_lines = 1;
            self.cut_line_bytes = Some(0);
            self.stopped_by = Some(ReachedLimit::Bytes);
        } else {
            self.text.truncate(self.whole_lines_bytes);
            self.stopped_by = Some(ReachedLimit::Bytes);
        }
    }

    fn end_line(&mut self) {
        if self.is_selected() {
            self.selected_lines += 1;
            self.selected_bytes += self.line_bytes + 1;
            if self.line == self.range.first && self.cut_line_bytes.is_some() {
                self.cut_line_bytes = Some(self.line_bytes);
            }
            if self.stopped_by.is_none() {
                self.serve_whole_line();
            }
        }
        self.line += 1;
        self.line_bytes = 0;
    }

    fn serve_whole_line(&mut self) {
        if self.served_lines >= self.range.limits.max_lines {
            self.stopped_by = Some(ReachedLimit::Lines);
        } else if self.fits() {
            self.text.push('\n');
            self.whole_lines_bytes = self.text.len();
            self.served_lines += 1;
        } else {
            self.stopped_by = Some(ReachedLimit::Bytes);
        }
    }
}

fn cut_at_char_boundary(text: &str, limit: usize) -> &str {
    text.get(..text.floor_char_boundary(limit))
        .unwrap_or_default()
}
