use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::INPUT_PREFIX;
use crate::{
    question::{
        strings::{
            ANSWER_PLACEHOLDER, ANSWER_TITLE, NOTE_PLACEHOLDER, NOTE_PREVIEW, NOTE_TITLE,
            REVIEW_CANCEL, REVIEW_SUBMIT,
        },
        view::{QuestionFocus, QuestionView},
    },
    theme::Theme,
    transcript::display_width,
    ui::{
        PanelTone, box_lines, filled_style, glyphs::FOCUS_GUTTER, render_input_line,
        truncate_ellipsis,
    },
};

pub(super) struct PinnedChoiceHit {
    pub(super) row: u16,
    pub(super) start_col: u16,
    pub(super) end_col: u16,
    pub(super) index: usize,
}

pub(super) struct PinnedFooter {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) input_row_offset: Option<u16>,
    pub(super) note_preview_row_offset: Option<u16>,
    pub(super) choice_hits: Vec<PinnedChoiceHit>,
}

pub(super) fn render_pinned_footer(
    view: &QuestionView,
    ready: bool,
    width: usize,
    theme: &Theme,
) -> PinnedFooter {
    let width = width.max(4);
    let inner = width.saturating_sub(4).max(1);
    let mut lines = Vec::new();
    let mut note_preview_row_offset = None;

    if let Some(message) = &view.validation_message {
        lines.push(Line::from(Span::styled(
            format!("  {message}"),
            Style::default().fg(theme.warning),
        )));
    }
    if view.is_in_review() {
        return render_review_footer(lines, view, ready, theme);
    }
    let Some(entry) = view.current_entry() else {
        return PinnedFooter {
            lines,
            input_row_offset: None,
            note_preview_row_offset: None,
            choice_hits: Vec::new(),
        };
    };
    match view.focus {
        QuestionFocus::Options => {
            if let Some(note) = entry.trimmed_note() {
                note_preview_row_offset = Some(lines.len() as u16);
                let preview = t!(NOTE_PREVIEW, text = note.as_str()).to_string();
                lines.push(Line::from(Span::styled(
                    format!("  {preview}"),
                    Style::default().fg(theme.accent_secondary),
                )));
            }
            PinnedFooter {
                lines,
                input_row_offset: None,
                note_preview_row_offset,
                choice_hits: Vec::new(),
            }
        }
        QuestionFocus::CustomAnswer => {
            if let Some(note) = entry.trimmed_note() {
                note_preview_row_offset = Some(lines.len() as u16);
                let preview = t!(NOTE_PREVIEW, text = note.as_str()).to_string();
                lines.push(Line::from(Span::styled(
                    format!("  {preview}"),
                    Style::default().fg(theme.accent_secondary),
                )));
            }
            push_input_box_footer(
                lines,
                &InputBoxFooterSpec {
                    editor: &entry.custom_editor,
                    title_key: ANSWER_TITLE,
                    placeholder_key: ANSWER_PLACEHOLDER,
                    width,
                    inner,
                    note_preview_row_offset,
                    ready,
                },
                theme,
            )
        }
        QuestionFocus::Note => push_input_box_footer(
            lines,
            &InputBoxFooterSpec {
                editor: &entry.note_editor,
                title_key: NOTE_TITLE,
                placeholder_key: NOTE_PLACEHOLDER,
                width,
                inner,
                note_preview_row_offset: None,
                ready,
            },
            theme,
        ),
    }
}

struct InputBoxFooterSpec<'a> {
    editor: &'a crate::composer::Editor,
    title_key: &'a str,
    placeholder_key: &'a str,
    width: usize,
    inner: usize,
    note_preview_row_offset: Option<u16>,
    ready: bool,
}

fn push_input_box_footer(
    mut lines: Vec<Line<'static>>,
    spec: &InputBoxFooterSpec<'_>,
    theme: &Theme,
) -> PinnedFooter {
    let input_row_offset = Some(lines.len() as u16 + 1);
    let placeholder = t!(spec.placeholder_key).to_string();
    let input_line = if spec.ready {
        render_input_line(
            INPUT_PREFIX,
            Some(&placeholder),
            spec.editor,
            false,
            spec.inner,
            theme,
        )
    } else {
        waiting_input_line(spec.editor.text(), placeholder, spec.inner, theme)
    };
    let title = t!(spec.title_key).to_string();
    lines.extend(box_lines(
        Some(&title),
        None,
        vec![input_line],
        spec.width,
        spec.ready,
        PanelTone::Default,
        theme,
    ));
    PinnedFooter {
        lines,
        input_row_offset,
        note_preview_row_offset: spec.note_preview_row_offset,
        choice_hits: Vec::new(),
    }
}

fn waiting_input_line(
    text: String,
    placeholder: String,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let (shown, color) = if text.is_empty() {
        (placeholder, theme.text_faint)
    } else {
        (text, theme.text)
    };
    Line::from(Span::styled(
        truncate_ellipsis(&format!("{INPUT_PREFIX}{shown}"), width),
        Style::default().fg(color),
    ))
}

fn render_review_footer(
    mut lines: Vec<Line<'static>>,
    view: &QuestionView,
    ready: bool,
    theme: &Theme,
) -> PinnedFooter {
    let row = lines.len() as u16;
    let labels = [t!(REVIEW_SUBMIT).to_string(), t!(REVIEW_CANCEL).to_string()];
    let mut spans = vec![Span::raw(" ")];
    let mut col = 1usize;
    let mut choice_hits = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
            col += 2;
        }
        let focused = ready && view.review_selected == index;
        let token = format!("[{}] {}", index + 1, label);
        let start = col as u16;
        if focused {
            let text = format!(" {FOCUS_GUTTER}{token} ");
            col += display_width(&text);
            spans.push(Span::styled(text, filled_style(theme)));
        } else {
            let prefix = format!("[{}] ", index + 1);
            col += display_width(&prefix) + display_width(label);
            spans.push(Span::styled(prefix, Style::default().fg(theme.border)));
            spans.push(Span::styled(
                label.clone(),
                Style::default().fg(theme.text_muted),
            ));
        }
        choice_hits.push(PinnedChoiceHit {
            row,
            start_col: start,
            end_col: col.min(u16::MAX as usize) as u16,
            index,
        });
    }
    lines.push(Line::from(spans));
    PinnedFooter {
        lines,
        input_row_offset: None,
        note_preview_row_offset: None,
        choice_hits,
    }
}
