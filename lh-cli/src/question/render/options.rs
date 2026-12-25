use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    question::{
        strings::{NEXT_BUTTON, OTHER_FILLED, OTHER_LABEL},
        view::QuestionEntryState,
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        filled_style,
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
    },
};

pub(super) struct RowSpan {
    pub(super) start_line: usize,
    pub(super) end_line: usize,
    pub(super) index: usize,
}

struct OptionLineSpec<'a> {
    index: usize,
    label: &'a str,
    description: Option<&'a str>,
    checkbox: Option<bool>,
    focus: RowFocus,
    inner: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowFocus {
    Elsewhere,
    Marked,
    Filled,
}

#[derive(Clone, Copy)]
pub(super) struct OptionsFocus {
    pub(super) marked: bool,
    pub(super) filled: bool,
}

impl OptionsFocus {
    fn of(self, entry: &QuestionEntryState, index: usize) -> RowFocus {
        match entry.cursor == index && self.marked {
            true if self.filled => RowFocus::Filled,
            true => RowFocus::Marked,
            false => RowFocus::Elsewhere,
        }
    }
}

pub(super) fn render_options(
    entry: &QuestionEntryState,
    focus: OptionsFocus,
    first_line: usize,
    inner: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<RowSpan>) {
    let mut lines = Vec::new();
    let mut row_spans = Vec::new();
    let options = entry
        .item
        .options
        .iter()
        .map(|option| (option.label.clone(), option.description.as_deref()));
    let other = entry.other_index().map(|_| {
        let label = match entry.trimmed_custom() {
            Some(text) => t!(OTHER_FILLED, text = text.as_str()).to_string(),
            None => t!(OTHER_LABEL).to_string(),
        };
        (label, None)
    });
    for (index, (label, description)) in options.chain(other).enumerate() {
        let start_line = first_line + lines.len();
        push_option_lines(
            &mut lines,
            &OptionLineSpec {
                index,
                label: &label,
                description,
                checkbox: entry
                    .item
                    .allow_multiple
                    .then(|| entry.is_option_checked(index)),
                focus: focus.of(entry, index),
                inner,
            },
            theme,
        );
        row_spans.push(RowSpan {
            start_line,
            end_line: first_line + lines.len(),
            index,
        });
    }
    if let Some(index) = entry.next_button_index() {
        let start_line = first_line + lines.len();
        lines.push(next_button_line(focus.of(entry, index), theme));
        row_spans.push(RowSpan {
            start_line,
            end_line: start_line + 1,
            index,
        });
    }
    (lines, row_spans)
}

fn next_button_line(focus: RowFocus, theme: &Theme) -> Line<'static> {
    let label = format!("[ {} → ]", t!(NEXT_BUTTON));
    let accent = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    match focus {
        RowFocus::Filled => Line::from(Span::styled(
            format!("{FOCUS_GUTTER}{label}"),
            filled_style(theme),
        )),
        RowFocus::Marked => Line::from(Span::styled(format!("{FOCUS_GUTTER}{label}"), accent)),
        RowFocus::Elsewhere => {
            Line::from(vec![Span::raw(EMPTY_GUTTER), Span::styled(label, accent)])
        }
    }
}

fn push_option_lines(out: &mut Vec<Line<'static>>, spec: &OptionLineSpec<'_>, theme: &Theme) {
    let number_prefix = format!("[{}] ", spec.index + 1);
    let checkbox_prefix = match spec.checkbox {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    let marker = if spec.focus == RowFocus::Elsewhere {
        EMPTY_GUTTER
    } else {
        FOCUS_GUTTER
    };
    let first_prefix = format!("{marker}{checkbox_prefix}{number_prefix}");
    let prefix_width = display_width(&first_prefix);
    let label_budget = spec.inner.saturating_sub(prefix_width).max(1);
    let indent = " ".repeat(prefix_width);
    for (line_idx, segment) in wrap_line(spec.label, label_budget).into_iter().enumerate() {
        if spec.focus == RowFocus::Filled {
            let text = if line_idx == 0 {
                format!("{first_prefix}{segment}")
            } else {
                format!("{indent}{segment}")
            };
            out.push(Line::from(Span::styled(text, filled_style(theme))));
        } else if line_idx == 0 {
            let mut spans = vec![Span::raw(marker.to_owned())];
            if let Some(checked) = spec.checkbox {
                let check_style = if checked {
                    Style::default()
                        .fg(theme.success)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.border)
                };
                spans.push(Span::styled(checkbox_prefix.to_owned(), check_style));
            }
            spans.push(Span::styled(
                number_prefix.clone(),
                Style::default().fg(theme.border),
            ));
            spans.push(Span::styled(
                segment,
                Style::default().fg(theme.text_strong),
            ));
            out.push(Line::from(spans));
        } else {
            out.push(Line::from(vec![
                Span::raw(indent.clone()),
                Span::styled(segment, Style::default().fg(theme.text_strong)),
            ]));
        }
    }
    if let Some(description) = spec.description {
        let desc_budget = spec.inner.saturating_sub(prefix_width).max(1);
        let desc_style = Style::default().fg(theme.text_muted);
        for raw in description.lines() {
            for segment in wrap_line(raw, desc_budget) {
                out.push(Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(segment, desc_style),
                ]));
            }
        }
    }
}
