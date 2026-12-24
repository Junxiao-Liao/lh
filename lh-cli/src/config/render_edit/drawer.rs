use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    ModelListViewport,
    drawer_fields::{DrawerFieldContext, push_drawer_field},
};
use crate::{
    config::{
        extension_drawer::{ExtensionDrawerField, ExtensionDrawerState},
        strings,
    },
    theme::Theme,
    ui::{
        HitTarget, PanelTone, tr,
        viewport::{LineWindow, ViewportHit},
    },
};

pub(super) fn extension_drawer_window(
    drawer: &ExtensionDrawerState,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let content_width = width.saturating_sub(4).max(1);
    let label_width = drawer
        .fields
        .iter()
        .map(|field| match field {
            ExtensionDrawerField::Enabled => {
                crate::ui::display_width(&tr(strings::EXT_LABEL_ENABLED))
            }
            ExtensionDrawerField::ConfigBool { decl }
            | ExtensionDrawerField::ConfigEnum { decl }
            | ExtensionDrawerField::ConfigText { decl } => {
                crate::ui::display_width(decl.label.as_deref().unwrap_or(&decl.name))
            }
            ExtensionDrawerField::Secret { secret } => {
                crate::ui::display_width(secret.label.as_deref().unwrap_or(&secret.name))
            }
        })
        .max()
        .unwrap_or(14)
        .clamp(12, 26);

    let mut content: Vec<Line<'static>> = Vec::new();
    let header_desc = drawer
        .description
        .clone()
        .unwrap_or_else(|| tr(strings::DEFAULT_EXTENSION_DESCRIPTION));
    for wrapped in crate::ui::wrap_line(&header_desc, content_width) {
        content.push(Line::from(Span::styled(
            wrapped,
            Style::default().fg(theme.text_muted),
        )));
    }
    content.push(Line::from(Span::styled(
        tr(strings::EXT_DRAWER_HINT),
        Style::default().fg(theme.text_faint),
    )));
    content.push(Line::default());

    let mut cursor = None;
    let mut follow_line = None;
    let mut hits = Vec::new();

    for (index, field) in drawer.fields.iter().enumerate() {
        let focused = index == drawer.focused_field;
        let content_line_index = content.len();
        if focused {
            follow_line = Some(1 + content_line_index);
        }
        let field_ctx = DrawerFieldContext {
            drawer,
            label_width,
            content_width,
            focused,
            content_line_index,
            theme,
        };
        if let Some(next_cursor) = push_drawer_field(&mut content, field, &field_ctx) {
            cursor = Some(next_cursor);
        }
        hits.push(ViewportHit {
            line: 1 + content_line_index,
            start_col: 0,
            end_col: width,
            target: HitTarget::ConfigBodyRow(index),
        });
    }

    if let Some(note) = &drawer.validation_note {
        content.push(Line::default());
        for wrapped in crate::ui::wrap_line(note, content_width) {
            content.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme.text_muted),
            )));
        }
    }

    let title = format!(
        "{} v{} - {}",
        drawer.extension_name, drawer.version, drawer.source_label
    );
    let lines = crate::ui::box_lines(
        Some(&title),
        None,
        content,
        width,
        true,
        PanelTone::Default,
        theme,
    );
    (
        LineWindow {
            lines,
            hits,
            cursor,
            follow_line,
        },
        None,
    )
}
