mod drawer;
mod fields;

use rust_i18n::t;

use self::{
    drawer::extension_drawer_window,
    fields::{EditInputSpec, FieldKind, choice_window, confirm_window, edit_input_window},
};
use crate::{
    config::{grants, model::ConfigEdit, strings, surface::ConfigSurface},
    models::{render_effort_panel, render_model_list_panel_at},
    theme::Theme,
    ui::{
        HitTarget, glyphs, tr, tr_replace,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
    },
};

#[derive(Clone, Copy)]
pub(in crate::config) struct ModelListViewport {
    pub start_line: usize,
    pub height: usize,
    pub total_items: usize,
    pub offset: usize,
    pub width: usize,
}

pub(in crate::config) fn build_edit_window(
    surface: &ConfigSurface,
    width: usize,
    viewport_height: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            if picker.in_effort_stage() {
                let (effort_lines, effort_hits, effort_cursor) =
                    render_effort_panel(picker, width, true, theme);
                let hits = effort_hits
                    .into_iter()
                    .map(|(start, end, index)| ViewportHit {
                        line: 1,
                        start_col: start + 2,
                        end_col: end + 2,
                        target: HitTarget::ModelEffortOption(index),
                    })
                    .collect();
                let cursor = effort_cursor.map(|(line, prefix)| ViewportCursor {
                    line,
                    prefix_cols: prefix,
                    input_width: width.saturating_sub(4).max(1),
                });
                let follow_line = cursor.map(|cursor| cursor.line);
                return (
                    LineWindow {
                        lines: effort_lines,
                        hits,
                        cursor,
                        follow_line,
                    },
                    None,
                );
            }
            let list_budget = viewport_height.saturating_sub(5).max(4);
            let list = render_model_list_panel_at(
                picker,
                width,
                list_budget,
                true,
                theme,
                surface.model_list_scroll,
            );
            let list_viewport = ModelListViewport {
                start_line: list.list_start_line,
                height: list.list_height,
                total_items: list.total_items,
                offset: list.list_offset,
                width,
            };
            let row_hits = list.row_hits.clone();
            let hits: Vec<ViewportHit> = row_hits
                .iter()
                .copied()
                .map(|(line, position)| ViewportHit {
                    line,
                    start_col: 0,
                    end_col: width,
                    target: HitTarget::ModelRow(position),
                })
                .collect();
            let cursor = list.cursor.map(|(line, prefix)| ViewportCursor {
                line,
                prefix_cols: prefix,
                input_width: width.saturating_sub(4).max(1),
            });
            let follow_line = list
                .row_hits
                .iter()
                .find(|(_, position)| *position == picker.selection.selected_position())
                .map(|(line, _)| *line)
                .or_else(|| cursor.map(|cursor| cursor.line));
            (
                LineWindow {
                    lines: list.lines,
                    hits,
                    cursor,
                    follow_line,
                },
                Some(list_viewport),
            )
        }
        Some(ConfigEdit::NewModelProtocol { editor }) => {
            let title = tr(strings::TITLE_ADD_MODEL_PROTOCOL);
            let prompt = t!(strings::NEW_MODEL_PROTOCOL_PROMPT);
            let input_label = tr(strings::LABEL_MODEL_REF);
            edit_input_window(
                EditInputSpec {
                    title: &title,
                    prompt: prompt.as_ref(),
                    input_label: &input_label,
                    input_kind: FieldKind::ModelRef,
                    editor,
                },
                width,
                theme,
            )
        }
        Some(ConfigEdit::ModelProtocolChoice {
            model_ref,
            selection,
            filter_editor,
        }) => choice_window(
            model_ref,
            &tr(strings::TITLE_ADD_MODEL_PROTOCOL),
            selection,
            filter_editor,
            width,
            theme,
        ),
        Some(ConfigEdit::Value { key, label, editor }) => {
            let input_label = tr(strings::LABEL_VALUE);
            edit_input_window(
                EditInputSpec {
                    title: label,
                    prompt: key,
                    input_label: &input_label,
                    input_kind: FieldKind::Value,
                    editor,
                },
                width,
                theme,
            )
        }
        Some(ConfigEdit::ExtensionDrawer(drawer)) => {
            extension_drawer_window(drawer, width, theme)
        }
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            let body = tr_replace(
                strings::CONFIRM_REVOKE_BODY,
                &[
                    ("{warn}", glyphs::WARN),
                    ("{scope}", grants::scope_label(entry.scope)),
                    ("{label}", &entry.label),
                ],
            );
            confirm_window(&tr(strings::TITLE_CONFIRM_REVOKE), &body, width, theme)
        }
        None => (LineWindow::new(Vec::new()), None),
    }
}
