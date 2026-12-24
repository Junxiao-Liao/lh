use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    composer::Editor,
    config::{
        extension_drawer::{ExtensionDrawerField, ExtensionDrawerState},
        strings,
    },
    theme::Theme,
    ui::{glyphs, tr, viewport::ViewportCursor},
};

pub(super) struct DrawerFieldContext<'a> {
    pub(super) drawer: &'a ExtensionDrawerState,
    pub(super) label_width: usize,
    pub(super) content_width: usize,
    pub(super) focused: bool,
    pub(super) content_line_index: usize,
    pub(super) theme: &'a Theme,
}

pub(super) fn push_drawer_field(
    content: &mut Vec<Line<'static>>,
    field: &ExtensionDrawerField,
    ctx: &DrawerFieldContext<'_>,
) -> Option<ViewportCursor> {
    match field {
        ExtensionDrawerField::Enabled => {
            push_bool_field(
                content,
                &tr(strings::EXT_LABEL_ENABLED),
                ctx.drawer.enabled,
                ctx,
            );
            None
        }
        ExtensionDrawerField::ConfigBool { decl } => {
            let label = decl.label.as_deref().unwrap_or(&decl.name);
            push_bool_field(content, label, ctx.drawer.is_bool_on(&decl.name), ctx);
            None
        }
        ExtensionDrawerField::ConfigEnum { decl } => {
            push_enum_field(content, decl, ctx);
            None
        }
        ExtensionDrawerField::ConfigText { decl } => push_text_field(content, decl, ctx),
        ExtensionDrawerField::Secret { secret } => push_secret_field(content, secret, ctx),
    }
}

fn push_field_details(
    content: &mut Vec<Line<'static>>,
    decl: &lh_core::api::extensions::ConfigKeyDecl,
    error: Option<&str>,
    content_width: usize,
    theme: &Theme,
) {
    let wrap_width = content_width.saturating_sub(4).max(8);
    let mut meta = Vec::new();
    meta.push(decl.value_type.clone());
    if decl.required {
        meta.push(tr(strings::EXT_REQUIRED_MARKER));
    }
    if let Some(default) = &decl.default
        && !default.is_empty()
    {
        meta.push(t!(strings::EXT_DEFAULT_LABEL, value = default.as_str()).to_string());
    }
    if !decl.options.is_empty() {
        let joined = decl.options.join("|");
        meta.push(t!(strings::EXT_OPTIONS_LABEL, options = joined.as_str()).to_string());
    }
    if decl.min.is_some() || decl.max.is_some() {
        let min_text = decl.min.map_or_else(String::new, |v| v.to_string());
        let max_text = decl.max.map_or_else(String::new, |v| v.to_string());
        meta.push(
            t!(
                strings::EXT_RANGE_LABEL,
                min = min_text.as_str(),
                max = max_text.as_str()
            )
            .to_string(),
        );
    }
    content.push(Line::from(Span::styled(
        format!("    {}", meta.join(" · ")),
        Style::default().fg(theme.text_faint),
    )));
    if let Some(desc) = &decl.description {
        for wrapped in crate::ui::wrap_line(desc, wrap_width) {
            content.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme.text_muted),
            )));
        }
    }
    if let Some(error) = error {
        for wrapped in crate::ui::wrap_line(error, wrap_width) {
            content.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(theme.warning),
            )));
        }
    }
}

fn render_drawer_input_line(
    label: &str,
    editor: &Editor,
    placeholder: &str,
    masked: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::styled(
            glyphs::FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{label}  "), Style::default().fg(theme.text_strong)),
    ];
    if editor.is_empty() {
        spans.push(Span::styled(
            " ",
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
        if !placeholder.is_empty() {
            spans.push(Span::styled(
                placeholder.to_owned(),
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }
    let raw = editor.text();
    let chars: Vec<char> = if masked {
        vec!['•'; raw.chars().count()]
    } else {
        raw.chars().collect()
    };
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + crate::ui::display_width(label) + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = chars.get(view_start..view_end).unwrap_or(&[]);
    let before: String = visible
        .get(..local_cursor.min(visible.len()))
        .unwrap_or(&[])
        .iter()
        .collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = visible
        .get(local_cursor.saturating_add(1)..)
        .unwrap_or(&[])
        .iter()
        .collect();
    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    spans.push(Span::styled(
        cursor_ch.to_string(),
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::REVERSED),
    ));
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}

fn field_gutter(focused: bool, theme: &Theme) -> Span<'static> {
    if focused {
        Span::styled(
            glyphs::FOCUS_GUTTER,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw(glyphs::EMPTY_GUTTER)
    }
}

fn label_color(focused: bool, theme: &Theme) -> ratatui::style::Color {
    if focused {
        theme.text_strong
    } else {
        theme.text
    }
}

fn push_bool_field(
    content: &mut Vec<Line<'static>>,
    label: &str,
    on: bool,
    ctx: &DrawerFieldContext<'_>,
) {
    let pad = " ".repeat(
        ctx.label_width
            .saturating_sub(crate::ui::display_width(label)),
    );
    let (glyph, text, color) = if on {
        (glyphs::ON, tr(strings::STATE_ON), ctx.theme.success)
    } else {
        (glyphs::OFF, tr(strings::STATE_OFF), ctx.theme.text_muted)
    };
    content.push(Line::from(vec![
        field_gutter(ctx.focused, ctx.theme),
        Span::styled(
            format!("{label}{pad}  "),
            Style::default().fg(label_color(ctx.focused, ctx.theme)),
        ),
        Span::styled(format!("{glyph}  {text}"), Style::default().fg(color)),
    ]));
}

fn push_enum_field(
    content: &mut Vec<Line<'static>>,
    decl: &lh_core::api::extensions::ConfigKeyDecl,
    ctx: &DrawerFieldContext<'_>,
) {
    let label = decl.label.as_deref().unwrap_or(&decl.name);
    let pad = " ".repeat(
        ctx.label_width
            .saturating_sub(crate::ui::display_width(label)),
    );
    let value = ctx
        .drawer
        .config_values
        .get(&decl.name)
        .map_or("", String::as_str);
    let error = ctx.drawer.field_error(&decl.name);
    let value_style = if error.is_some() {
        Style::default().fg(ctx.theme.warning)
    } else if ctx.focused {
        Style::default()
            .fg(ctx.theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(ctx.theme.text)
    };
    content.push(Line::from(vec![
        field_gutter(ctx.focused, ctx.theme),
        Span::styled(
            format!("{label}{pad}  "),
            Style::default().fg(label_color(ctx.focused, ctx.theme)),
        ),
        Span::styled(format!("\u{2039} {value} \u{203a}"), value_style),
    ]));
    if ctx.focused {
        push_field_details(
            content,
            decl,
            error.as_deref(),
            ctx.content_width,
            ctx.theme,
        );
    }
}

fn push_text_field(
    content: &mut Vec<Line<'static>>,
    decl: &lh_core::api::extensions::ConfigKeyDecl,
    ctx: &DrawerFieldContext<'_>,
) -> Option<ViewportCursor> {
    let label = decl.label.as_deref().unwrap_or(&decl.name);
    let pad = " ".repeat(
        ctx.label_width
            .saturating_sub(crate::ui::display_width(label)),
    );
    let mut cursor = None;
    if ctx.focused
        && let Some(editor) = &ctx.drawer.editor
    {
        let placeholder = decl.placeholder.as_deref().unwrap_or("");
        content.push(render_drawer_input_line(
            &format!("{label}{pad}"),
            editor,
            placeholder,
            false,
            ctx.content_width,
            ctx.theme,
        ));
        cursor = Some(ViewportCursor {
            line: 1 + ctx.content_line_index,
            prefix_cols: 2 + ctx.label_width + 2,
            input_width: ctx.content_width,
        });
    } else {
        let raw = ctx
            .drawer
            .config_values
            .get(&decl.name)
            .map_or("", String::as_str);
        let error = ctx.drawer.field_error(&decl.name);
        let display = if raw.trim().is_empty() {
            decl.placeholder
                .clone()
                .unwrap_or_else(|| tr(strings::STATE_UNSET))
        } else {
            raw.to_owned()
        };
        let val_color = if error.is_some() {
            ctx.theme.warning
        } else if raw.trim().is_empty() {
            ctx.theme.text_faint
        } else {
            ctx.theme.text_strong
        };
        let mut spans = vec![
            field_gutter(ctx.focused, ctx.theme),
            Span::styled(
                format!("{label}{pad}  "),
                Style::default().fg(label_color(ctx.focused, ctx.theme)),
            ),
            Span::styled(display, Style::default().fg(val_color)),
        ];
        if decl.required && raw.trim().is_empty() {
            spans.push(Span::styled(
                format!(" ({})", tr(strings::EXT_REQUIRED_MARKER)),
                Style::default().fg(ctx.theme.warning),
            ));
        }
        content.push(Line::from(spans));
    }
    if ctx.focused {
        push_field_details(
            content,
            decl,
            ctx.drawer.field_error(&decl.name).as_deref(),
            ctx.content_width,
            ctx.theme,
        );
    }
    cursor
}

fn push_secret_field(
    content: &mut Vec<Line<'static>>,
    secret: &crate::config::ExtensionSecretSummary,
    ctx: &DrawerFieldContext<'_>,
) -> Option<ViewportCursor> {
    let label = secret.label.as_deref().unwrap_or(&secret.name);
    let pad = " ".repeat(
        ctx.label_width
            .saturating_sub(crate::ui::display_width(label)),
    );
    let mut cursor = None;
    if ctx.focused
        && let Some(editor) = &ctx.drawer.editor
    {
        content.push(render_drawer_input_line(
            &format!("{label}{pad}"),
            editor,
            &tr(strings::EXT_SECRET_PLACEHOLDER),
            true,
            ctx.content_width,
            ctx.theme,
        ));
        cursor = Some(ViewportCursor {
            line: 1 + ctx.content_line_index,
            prefix_cols: 2 + ctx.label_width + 2,
            input_width: ctx.content_width,
        });
    } else {
        let (state_text, color) = if ctx.drawer.secret_values.contains_key(&secret.name) {
            (tr(strings::EXT_SECRET_PENDING), ctx.theme.accent)
        } else if secret.configured {
            (tr(strings::STATE_CONFIGURED), ctx.theme.success)
        } else {
            (
                tr(strings::STATE_MISSING),
                if secret.required {
                    ctx.theme.warning
                } else {
                    ctx.theme.text_muted
                },
            )
        };
        let mut spans = vec![
            field_gutter(ctx.focused, ctx.theme),
            Span::styled(
                format!("{label}{pad}  "),
                Style::default().fg(label_color(ctx.focused, ctx.theme)),
            ),
            Span::styled(state_text, Style::default().fg(color)),
            Span::styled(
                format!("  ({})", secret.env_var),
                Style::default().fg(ctx.theme.text_faint),
            ),
        ];
        if secret.required && !ctx.drawer.secret_configured_after_edits(&secret.name) {
            spans.push(Span::styled(
                format!(" [{}]", tr(strings::EXT_REQUIRED_MARKER)),
                Style::default().fg(ctx.theme.warning),
            ));
        }
        content.push(Line::from(spans));
    }
    if ctx.focused
        && let Some(description) = &secret.description
    {
        for wrapped in crate::ui::wrap_line(description, ctx.content_width.saturating_sub(4)) {
            content.push(Line::from(Span::styled(
                format!("    {wrapped}"),
                Style::default().fg(ctx.theme.text_faint),
            )));
        }
    }
    cursor
}
