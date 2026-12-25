use lh_core::api::config::WriteScope;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    drawer::{DrawerRow, DrawerRows, wrapped_lines},
    drawer_fields::{
        DrawerFieldContext, FieldValue, field_gutter, label_color, push_enum_field, push_text_field,
    },
};
use crate::{
    composer::Editor,
    config::{
        mcp_servers::{McpServerEntry, McpServerField, McpServerList},
        strings,
    },
    theme::Theme,
    ui::{glyphs, tr, tr_replace, viewport::LineWindow},
};

pub(super) fn push_server_row(
    content: &mut Vec<Line<'static>>,
    servers: &McpServerList,
    index: usize,
    ctx: &DrawerFieldContext<'_>,
) {
    let Some(entry) = servers.entry(index) else {
        return;
    };
    let is_incomplete = servers.is_incomplete(index);
    let name = entry.shown_name();
    let pad = " ".repeat(
        ctx.label_width
            .saturating_sub(crate::ui::display_width(&name)),
    );
    let theme = ctx.theme;
    let (glyph, state, state_color) = if entry.removed {
        (glyphs::FAIL, strings::MCP_STATE_REMOVED, theme.warning)
    } else if is_incomplete {
        (glyphs::WARN, strings::MCP_STATE_INCOMPLETE, theme.warning)
    } else if entry.draft.enabled {
        (glyphs::ON, strings::STATE_ON, theme.success)
    } else {
        (glyphs::OFF, strings::STATE_OFF, theme.text_muted)
    };
    let name_style = Style::default().fg(label_color(ctx.focused, theme));
    let state = Span::styled(
        format!("{glyph}  {:<3}", tr(state)),
        Style::default().fg(state_color),
    );
    let origin = Span::styled(
        format!(
            "  {} · {}",
            entry.draft.transport.as_str(),
            entry.scope.as_str()
        ),
        Style::default().fg(theme.text_faint),
    );
    let label = Span::styled(format!("{name}{pad}  "), name_style);
    let gutter = field_gutter(ctx.focused, theme);
    let row = Line::from(vec![gutter.clone(), label, state.clone(), origin.clone()]);
    if row.width() <= ctx.content_width {
        content.push(row);
    } else {
        let name_width = ctx.content_width.saturating_sub(2).max(1);
        content.extend(
            crate::ui::wrap_line(&name, name_width)
                .into_iter()
                .zip(std::iter::once(gutter).chain(std::iter::repeat(Span::raw("  "))))
                .map(|(line, gutter)| Line::from(vec![gutter, Span::styled(line, name_style)])),
        );
        content.push(Line::from(vec![Span::raw("    "), state, origin]));
    }
    if ctx.focused {
        push_server_details(content, entry, is_incomplete, ctx);
    }
}

fn push_server_details(
    content: &mut Vec<Line<'static>>,
    entry: &McpServerEntry,
    is_incomplete: bool,
    ctx: &DrawerFieldContext<'_>,
) {
    push_indented(content, entry.draft.target(), ctx.theme.text_muted, ctx);
    push_indented(
        content,
        entry.draft.text(McpServerField::Description),
        ctx.theme.text_faint,
        ctx,
    );
    if is_incomplete {
        push_indented(
            content,
            &tr(strings::MCP_INCOMPLETE_DETAIL),
            ctx.theme.warning,
            ctx,
        );
    }
}

pub(super) fn push_add_server_row(content: &mut Vec<Line<'static>>, ctx: &DrawerFieldContext<'_>) {
    content.push(Line::from(vec![
        field_gutter(ctx.focused, ctx.theme),
        Span::styled(
            tr(strings::MCP_ADD_SERVER),
            Style::default().fg(label_color(ctx.focused, ctx.theme)),
        ),
    ]));
    if ctx.focused {
        push_indented(
            content,
            &tr(strings::MCP_ADD_SERVER_DETAIL),
            ctx.theme.text_muted,
            ctx,
        );
    }
}

fn push_indented(
    content: &mut Vec<Line<'static>>,
    text: &str,
    color: ratatui::style::Color,
    ctx: &DrawerFieldContext<'_>,
) {
    if text.is_empty() {
        return;
    }
    let width = ctx.content_width.saturating_sub(4).max(8);
    content.extend(crate::ui::wrap_line(text, width).into_iter().map(|line| {
        Line::from(Span::styled(
            format!("    {line}"),
            Style::default().fg(color),
        ))
    }));
}

pub(super) fn server_form_window(
    servers: &McpServerList,
    editor: Option<&Editor>,
    width: usize,
    theme: &Theme,
) -> LineWindow {
    let Some((form, entry)) = servers.form.zip(servers.open_entry()) else {
        return LineWindow::new(Vec::new());
    };
    let fields = servers.form_fields();
    let title = if entry.is_new() {
        tr(strings::MCP_NEW_SERVER)
    } else {
        tr_replace(strings::MCP_SERVER_TITLE, &[("{name}", &entry.draft.name)])
    };
    let copies_global_server =
        !entry.is_new() && !entry.is_stored && entry.scope == WriteScope::Project;
    let mut content = Vec::new();
    if copies_global_server {
        content.extend(wrapped_lines(
            &tr(strings::MCP_PROJECT_COPY_DETAIL),
            width,
            theme.text_muted,
        ));
        content.push(Line::default());
    }
    let rows = DrawerRows {
        title,
        content,
        rows: fields
            .iter()
            .map(|field| DrawerRow {
                label: field.declaration().label.unwrap_or_default(),
                heading: None,
            })
            .collect(),
        focused_row: form.focused_field,
        width,
        theme,
    };
    rows.into_window(
        editor,
        |content, row, ctx| {
            let field = *fields.get(row)?;
            let declaration = field.declaration();
            let value = FieldValue {
                shown: entry.draft.shown_text(field),
                error: servers.field_error(form.entry, field),
            };
            if field == McpServerField::Transport {
                push_enum_field(content, &declaration, &value, ctx);
                return None;
            }
            push_text_field(content, &declaration, &value, ctx)
        },
        Vec::new(),
    )
}
