use std::sync::Arc;

use super::blocks::{render_thinking_header, render_thinking_text};
use crate::{
    theme::Theme,
    transcript::{
        code_fence::{
            is_code_fence, render_code_fence_bottom, render_code_fence_top, render_code_lines,
        },
        markdown::render_markdown,
        rendered_line::RenderedLine,
    },
};

type SharedLines = Arc<[RenderedLine]>;

#[derive(Default)]
pub(super) struct StreamingText {
    finished_len: usize,
    in_code: bool,
    parts: Vec<SharedLines>,
}

struct FinishedPart {
    len: usize,
    in_code_afterwards: bool,
    lines: Vec<RenderedLine>,
}

impl StreamingText {
    pub(super) fn continues_with(&self, text: &str) -> bool {
        text.is_char_boundary(self.finished_len)
    }

    pub(super) fn render_markdown(
        &mut self,
        text: &str,
        width: usize,
        theme: &Theme,
    ) -> Vec<SharedLines> {
        while let Some(part) = text.get(self.finished_len..).and_then(|rest| {
            if self.in_code {
                next_code_part(rest, width, theme)
            } else {
                next_text_part(rest, width, theme)
            }
        }) {
            self.finish(part);
        }
        let tail = text.get(self.finished_len..).unwrap_or_default();
        let tail_lines = if self.in_code {
            render_unfinished_code(tail, width, theme)
        } else {
            render_markdown(tail, width, theme)
        };
        self.parts_and(tail_lines)
    }

    pub(super) fn render_thinking(
        &mut self,
        thinking: &str,
        width: usize,
        theme: &Theme,
    ) -> Vec<SharedLines> {
        if self.parts.is_empty() {
            self.parts.push(Arc::from([render_thinking_header(theme)]));
        }
        let rest = thinking.get(self.finished_len..).unwrap_or_default();
        let (complete, tail) = rest.split_at(complete_lines_len(rest));
        if let Some(lines) = complete.strip_suffix('\n') {
            self.finish(FinishedPart {
                len: complete.len(),
                in_code_afterwards: false,
                lines: render_thinking_text(lines, width, theme).collect(),
            });
        }
        self.parts_and(render_thinking_text(tail, width, theme).collect())
    }

    fn finish(&mut self, part: FinishedPart) {
        self.finished_len += part.len;
        self.in_code = part.in_code_afterwards;
        self.parts.push(Arc::from(part.lines));
    }

    fn parts_and(&self, tail_lines: Vec<RenderedLine>) -> Vec<SharedLines> {
        self.parts
            .iter()
            .cloned()
            .chain(std::iter::once(Arc::from(tail_lines)))
            .collect()
    }
}

fn complete_lines_len(text: &str) -> usize {
    text.rfind('\n').map_or(0, |line_end| line_end + 1)
}

fn next_text_part(rest: &str, width: usize, theme: &Theme) -> Option<FinishedPart> {
    let (complete, _) = rest.split_at(complete_lines_len(rest));
    let mut offset = 0usize;
    for line in complete.split_inclusive('\n') {
        let line_end = offset + line.len();
        if is_code_fence(line) {
            return Some(if offset == 0 {
                FinishedPart {
                    len: line_end,
                    in_code_afterwards: true,
                    lines: render_code_fence_top(line.trim_end(), width, theme),
                }
            } else {
                finished_text(rest, offset, width, theme)
            });
        }
        if line.trim().is_empty() {
            return Some(finished_text(rest, line_end, width, theme));
        }
        offset = line_end;
    }
    None
}

fn finished_text(rest: &str, len: usize, width: usize, theme: &Theme) -> FinishedPart {
    let (text, _) = rest.split_at(len);
    FinishedPart {
        len,
        in_code_afterwards: false,
        lines: render_markdown(text, width, theme),
    }
}

fn next_code_part(rest: &str, width: usize, theme: &Theme) -> Option<FinishedPart> {
    let (complete, _) = rest.split_at(complete_lines_len(rest));
    let code_len = complete
        .split_inclusive('\n')
        .take_while(|line| !is_code_fence(line))
        .map(str::len)
        .sum();
    let (code, after_code) = complete.split_at(code_len);
    let closing = after_code.split_inclusive('\n').next();
    let len = code_len + closing.map_or(0, str::len);
    (len > 0).then(|| FinishedPart {
        len,
        in_code_afterwards: closing.is_none(),
        lines: code
            .lines()
            .flat_map(|line| render_code_lines(line, width, theme))
            .chain(closing.map(|line| render_code_fence_bottom(line.trim_end(), width, theme)))
            .collect(),
    })
}

fn render_unfinished_code(tail: &str, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    if is_code_fence(tail) {
        return vec![render_code_fence_bottom(tail, width, theme)];
    }
    tail.lines()
        .flat_map(|line| render_code_lines(line, width, theme))
        .chain(std::iter::once(render_code_fence_bottom("", width, theme)))
        .collect()
}
