use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

use super::{
    ModelListViewport,
    drawer_fields::{DrawerFieldContext, push_drawer_field},
    mcp_servers::server_form_window,
};
use crate::{
    config::{ExtensionDrawerField, ExtensionDrawerState, strings},
    theme::Theme,
    ui::{
        HitTarget, PanelTone, tr,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
    },
};

pub(super) struct DrawerRow {
    pub(super) label: String,
    pub(super) heading: Option<String>,
}

pub(super) struct DrawerRows<'a> {
    pub(super) title: String,
    pub(super) content: Vec<Line<'static>>,
    pub(super) rows: Vec<DrawerRow>,
    pub(super) focused_row: usize,
    pub(super) width: usize,
    pub(super) theme: &'a Theme,
}

pub(super) fn drawer_content_width(width: usize) -> usize {
    width.saturating_sub(4).max(1)
}

impl<'a> DrawerRows<'a> {
    pub(super) fn into_window(
        self,
        editor: Option<&'a crate::composer::Editor>,
        push_row: impl Fn(
            &mut Vec<Line<'static>>,
            usize,
            &DrawerFieldContext<'a>,
        ) -> Option<ViewportCursor>,
        footer: Vec<Line<'static>>,
    ) -> LineWindow {
        let label_width = self
            .rows
            .iter()
            .map(|row| crate::ui::display_width(&row.label))
            .max()
            .unwrap_or(14)
            .clamp(12, 26);
        let mut content = self.content;
        let mut hits = Vec::new();
        let mut cursor = None;
        let mut follow_line = None;
        for (index, row) in self.rows.into_iter().enumerate() {
            if let Some(heading) = row.heading {
                content.push(Line::default());
                content.push(Line::from(Span::styled(
                    heading,
                    Style::default().fg(self.theme.title),
                )));
            }
            let content_line_index = content.len();
            let focused = index == self.focused_row;
            let row_cursor = push_row(
                &mut content,
                index,
                &DrawerFieldContext {
                    editor,
                    label_width,
                    content_width: drawer_content_width(self.width),
                    focused,
                    content_line_index,
                    theme: self.theme,
                },
            );
            cursor = cursor.or(row_cursor);
            if focused {
                follow_line = Some(1 + content_line_index);
            }
            hits.push(ViewportHit {
                line: 1 + content_line_index,
                start_col: 0,
                end_col: self.width,
                target: HitTarget::ConfigBodyRow(index),
            });
        }
        content.extend(footer);
        LineWindow {
            lines: crate::ui::box_lines(
                Some(&self.title),
                None,
                content,
                self.width,
                true,
                PanelTone::Default,
                self.theme,
            ),
            hits,
            cursor,
            follow_line,
        }
    }
}

pub(super) fn wrapped_lines(text: &str, width: usize, color: Color) -> Vec<Line<'static>> {
    crate::ui::wrap_line(text, drawer_content_width(width))
        .into_iter()
        .map(|line| Line::from(Span::styled(line, Style::default().fg(color))))
        .collect()
}

pub(super) fn extension_drawer_window(
    drawer: &ExtensionDrawerState,
    width: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    if let Some(servers) = drawer
        .mcp_servers
        .as_ref()
        .filter(|servers| servers.form.is_some())
    {
        let window = server_form_window(servers, drawer.editor.as_ref(), width, theme);
        return (window, None);
    }
    let description = drawer
        .description
        .clone()
        .unwrap_or_else(|| tr(strings::DEFAULT_EXTENSION_DESCRIPTION));
    let mut content = wrapped_lines(&description, width, theme.text_muted);
    content.extend(wrapped_lines(
        &tr(strings::EXT_DRAWER_HINT),
        width,
        theme.text_faint,
    ));
    content.push(Line::default());
    let footer = drawer.validation_note.as_ref().map_or_default(|note| {
        std::iter::once(Line::default())
            .chain(wrapped_lines(note, width, theme.text_muted))
            .collect()
    });
    let first_server_row = drawer.fields.iter().position(|field| {
        matches!(
            field,
            ExtensionDrawerField::McpServer { .. } | ExtensionDrawerField::AddMcpServer
        )
    });
    let rows = DrawerRows {
        title: format!(
            "{} v{} - {}",
            drawer.extension_name, drawer.version, drawer.source_label
        ),
        content,
        rows: drawer
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| DrawerRow {
                label: field_label(drawer, field),
                heading: (Some(index) == first_server_row)
                    .then(|| tr(strings::MCP_SECTION_SERVERS)),
            })
            .collect(),
        focused_row: drawer.focused_field,
        width,
        theme,
    };
    let window = rows.into_window(
        drawer.editor.as_ref(),
        |content, row, ctx| {
            let field = drawer.fields.get(row)?;
            push_drawer_field(content, drawer, field, ctx)
        },
        footer,
    );
    (window, None)
}

fn field_label(drawer: &ExtensionDrawerState, field: &ExtensionDrawerField) -> String {
    match field {
        ExtensionDrawerField::Enabled => tr(strings::EXT_LABEL_ENABLED),
        ExtensionDrawerField::ConfigBool { decl }
        | ExtensionDrawerField::ConfigEnum { decl }
        | ExtensionDrawerField::ConfigText { decl } => {
            decl.label.clone().unwrap_or_else(|| decl.name.clone())
        }
        ExtensionDrawerField::Secret { secret } => {
            secret.label.clone().unwrap_or_else(|| secret.name.clone())
        }
        ExtensionDrawerField::McpServer { index } => drawer
            .mcp_servers
            .as_ref()
            .and_then(|servers| servers.entry(*index))
            .map_or_default(|entry| entry.shown_name()),
        ExtensionDrawerField::AddMcpServer => String::new(),
    }
}
