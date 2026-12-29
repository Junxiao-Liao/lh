use lh_core::api::models::{ModelEntry, infer_thinking};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    model_effort::{ModelEffortPicker, PickerRow},
    strings,
};
use crate::{
    theme::Theme,
    ui::{
        display_width, fill_focused_row, format_tokens, glyphs, render_input_line,
        strings::NO_MATCH, tr, truncate_ellipsis, wrap_line, wrap_metadata,
    },
};

const LIST_START_LINE: usize = 2;
const COLUMN_GAP: usize = 2;
const SMALLEST_NAME_WIDTH: usize = 24;
const MOST_DETAIL_LINES: usize = 3;
const MOST_WARNING_LINES: usize = 2;

pub(crate) struct ModelListRender {
    pub lines: Vec<Line<'static>>,
    pub cursor_column: usize,
    pub row_hits: Vec<(usize, usize)>,
    pub list_start_line: usize,
    pub list_height: usize,
    pub total_items: usize,
    pub list_offset: usize,
}

pub(crate) fn render_model_list(
    picker: &ModelEffortPicker,
    width: usize,
    height: usize,
    manual_offset: Option<usize>,
    theme: &Theme,
) -> ModelListRender {
    let search_label = format!("{}{}  ", glyphs::EMPTY_GUTTER, tr(strings::SEARCH_LABEL));
    let search = render_input_line(
        &search_label,
        None,
        &picker.search_editor,
        false,
        width,
        theme,
    );
    let mut render = ModelListRender {
        lines: vec![search, Line::default()],
        cursor_column: display_width(&search_label),
        row_hits: Vec::new(),
        list_start_line: LIST_START_LINE,
        list_height: 0,
        total_items: 0,
        list_offset: 0,
    };
    if let Some(message) = empty_message(picker) {
        render.lines.extend(message_lines(message, width, theme));
        return render;
    }

    let rows: Vec<ModelColumns> = picker
        .selection
        .visible()
        .iter()
        .filter_map(|(index, _)| picker.row_at(*index))
        .map(|row| columns_of(picker, &row))
        .collect();
    let widths = ColumnWidths::fit(&rows, width.saturating_sub(1));
    let detail_height = rows
        .iter()
        .map(|row| widths.cut_text(row).len())
        .max()
        .unwrap_or(0)
        .min(MOST_DETAIL_LINES)
        .min(height.saturating_sub(LIST_START_LINE + 1));
    let warnings: Vec<Line<'static>> = message_lines(picker.warnings.clone(), width, theme)
        .take(MOST_WARNING_LINES)
        .collect();
    let budget = height
        .saturating_sub(LIST_START_LINE + detail_height + warnings.len())
        .max(1);
    let (start, slice) = match manual_offset {
        Some(offset) => picker.selection.window_at(budget, offset),
        None => picker.selection.window(budget),
    };
    let shown = slice.len();
    let selected = picker.selection.selected_position();
    for position in start..start + shown {
        let Some(row) = rows.get(position) else {
            continue;
        };
        render.row_hits.push((render.lines.len(), position));
        render
            .lines
            .push(widths.line(row, position == selected, theme));
    }
    let muted = Style::default().fg(theme.text_muted);
    render.lines.extend(
        rows.get(selected)
            .map_or_default(|row| widths.cut_text(row))
            .into_iter()
            .chain(std::iter::repeat(String::new()))
            .take(detail_height)
            .map(|line| Line::from(Span::styled(line, muted))),
    );
    render.lines.extend(warnings);
    render.list_height = shown;
    render.total_items = rows.len();
    render.list_offset = start;
    render
}

fn empty_message(picker: &ModelEffortPicker) -> Option<Vec<String>> {
    if picker.loading {
        return Some(vec![tr(strings::LOADING)]);
    }
    if picker.providers.is_empty() {
        return Some(vec![tr(strings::NO_PROVIDERS)]);
    }
    if picker.models.is_empty() {
        return Some(if picker.warnings.is_empty() {
            vec![tr(strings::NO_MODELS)]
        } else {
            picker.warnings.clone()
        });
    }
    picker.selection.is_empty().then(|| vec![tr(NO_MATCH)])
}

fn message_lines(
    message: Vec<String>,
    width: usize,
    theme: &Theme,
) -> impl Iterator<Item = Line<'static>> {
    let style = Style::default().fg(theme.text_muted);
    let text_width = width.saturating_sub(glyphs::EMPTY_GUTTER.len() + 1).max(1);
    message
        .into_iter()
        .flat_map(move |text| wrap_line(&text, text_width))
        .map(move |line| {
            Line::from(Span::styled(
                format!("{}{line}", glyphs::EMPTY_GUTTER),
                style,
            ))
        })
}

struct ModelColumns {
    name: String,
    in_use: bool,
    details: Vec<String>,
}

fn columns_of(picker: &ModelEffortPicker, row: &PickerRow<'_>) -> ModelColumns {
    match row {
        PickerRow::SkipAutoMode => ModelColumns {
            name: tr(strings::SKIP_AUTO_ROW),
            in_use: false,
            details: Vec::new(),
        },
        PickerRow::Inherit => ModelColumns {
            name: picker.inherit_label(),
            in_use: picker.active_model.is_none(),
            details: picker.inherited_summary.clone().into_iter().collect(),
        },
        PickerRow::Model { provider, entry } => {
            let reference = format!("{provider}/{}", entry.id);
            ModelColumns {
                name: entry.id.clone(),
                in_use: picker.active_model.as_deref() == Some(reference.as_str()),
                details: vec![
                    (*provider).to_owned(),
                    entry.context_window.map_or_default(format_tokens),
                    effort_levels(&reference, entry),
                ],
            }
        }
    }
}

fn effort_levels(reference: &str, entry: &ModelEntry) -> String {
    let levels = if entry.thinking_levels.is_empty() {
        infer_thinking(reference, None).0
    } else {
        entry.thinking_levels.clone()
    };
    if levels.is_empty() && entry.thinking_style.is_some() {
        return t!(strings::REASONING).to_string();
    }
    levels.join("/")
}

struct ColumnWidths {
    width: usize,
    name: usize,
    details: Vec<usize>,
}

impl ColumnWidths {
    fn fit(rows: &[ModelColumns], width: usize) -> Self {
        let marks = display_width(glyphs::FOCUS_GUTTER) + display_width(glyphs::CHOSEN) + 1;
        let available = width.saturating_sub(marks);
        let longest = |text: &dyn Fn(&ModelColumns) -> usize| rows.iter().map(text).max();
        let longest_name = longest(&|row| display_width(&row.name)).unwrap_or(0);
        let column_count = longest(&|row| match row.details.len() {
            0 | 1 => 0,
            count => count,
        })
        .unwrap_or(0);
        let mut details: Vec<usize> = (0..column_count)
            .map(|column| {
                rows.iter()
                    .filter(|row| row.details.len() == column_count)
                    .filter_map(|row| row.details.get(column))
                    .map(|text| display_width(text))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let smallest_name = longest_name.min(SMALLEST_NAME_WIDTH);
        let taken = |details: &[usize]| {
            details
                .iter()
                .filter(|width| **width > 0)
                .map(|width| width + COLUMN_GAP)
                .sum::<usize>()
        };
        while !details.is_empty() && available < smallest_name + taken(&details) {
            details.pop();
        }
        Self {
            width,
            name: longest_name.min(available.saturating_sub(taken(&details))),
            details,
        }
    }

    fn cut_text(&self, row: &ModelColumns) -> Vec<String> {
        let shown_details = if row.details.len() == 1 {
            1
        } else {
            self.details.len()
        };
        let is_cut = display_width(&row.name) > self.name
            || row
                .details
                .iter()
                .skip(shown_details)
                .any(|text| !text.is_empty());
        if !is_cut {
            return Vec::new();
        }
        let indent = " ".repeat(self.width.saturating_sub(self.text_width()).min(4));
        let text = [row.name.as_str()]
            .into_iter()
            .chain(row.details.iter().map(String::as_str))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        wrap_metadata(&text, self.text_width().max(1))
            .into_iter()
            .map(|line| format!("{indent}{line}"))
            .collect()
    }

    fn text_width(&self) -> usize {
        self.width.saturating_sub(4)
    }

    fn line(&self, row: &ModelColumns, focused: bool, theme: &Theme) -> Line<'static> {
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let muted = Style::default().fg(theme.text_muted);
        let gutter = if focused {
            glyphs::FOCUS_GUTTER
        } else {
            glyphs::EMPTY_GUTTER
        };
        let mark = if row.in_use { glyphs::CHOSEN } else { " " };
        let mut spans = vec![
            Span::styled(gutter, bold.fg(theme.accent)),
            Span::styled(format!("{mark} "), Style::default().fg(theme.success)),
            Span::styled(
                pad(&truncate_ellipsis(&row.name, self.name), self.name),
                bold.fg(theme.text_strong),
            ),
        ];
        if let [only] = row.details.as_slice() {
            let used = 4 + self.name + COLUMN_GAP;
            let text = truncate_ellipsis(only, self.width.saturating_sub(used));
            spans.push(Span::styled(
                format!("{}{text}", " ".repeat(COLUMN_GAP)),
                muted,
            ));
        } else {
            spans.extend(
                self.details
                    .iter()
                    .zip(&row.details)
                    .filter(|(width, _)| **width > 0)
                    .map(|(width, text)| {
                        Span::styled(
                            format!("{}{}", " ".repeat(COLUMN_GAP), pad(text, *width)),
                            muted,
                        )
                    }),
            );
        }
        Line::from(if focused {
            fill_focused_row(spans, self.width, theme)
        } else {
            spans
        })
    }
}

fn pad(text: &str, width: usize) -> String {
    let padding = width.saturating_sub(display_width(text));
    format!("{text}{}", " ".repeat(padding))
}
