use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    model::{ConfigItem, ConfigPageGroup, ConfigPageId, ConfigPane},
    strings::EMPTY,
    surface::ConfigSurface,
};
use crate::{
    theme::Theme,
    ui::viewport::{LineWindow, ViewportHit},
    ui::{
        HitTarget, KvRow, PanelTone, display_width, glyphs, render_kv_row,
        render_section_header_wide, truncate_ellipsis,
    },
};

pub(super) fn build_rail_window(
    surface: &ConfigSurface,
    width: usize,
    theme: &Theme,
) -> LineWindow {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut follow_line = None;
    let selected_page = surface.active_rail_page();
    let rail_focused = surface.pane == ConfigPane::Rail && surface.edit.is_none();

    for (group_index, &group) in ConfigPageGroup::ALL.iter().enumerate() {
        if group_index > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header_wide(&group.title(), width, theme));
        for &page in ConfigPageId::ALL {
            if page.group() != group {
                continue;
            }
            let page_index = ConfigPageId::ALL
                .iter()
                .position(|candidate| *candidate == page)
                .unwrap_or(0);
            let is_current = page == selected_page;
            if is_current {
                follow_line = Some(lines.len());
            }
            let gutter = if is_current {
                Span::styled(
                    glyphs::FOCUS_GUTTER,
                    Style::default()
                        .fg(if rail_focused {
                            theme.accent
                        } else {
                            theme.text_muted
                        })
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(glyphs::EMPTY_GUTTER)
            };
            let style = if is_current {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_muted)
            };
            let title = truncate_ellipsis(&page.title(), width.saturating_sub(2));
            let title_width = display_width(&title);
            let mut spans = vec![
                gutter,
                Span::styled(title, style),
                Span::raw(" ".repeat(width.saturating_sub(2 + title_width))),
            ];
            if rail_focused && is_current && theme.row_focus_bg != ratatui::style::Color::Reset {
                for span in &mut spans {
                    span.style = span.style.patch(Style::default().bg(theme.row_focus_bg));
                }
            }
            lines.push(Line::from(spans));
            if surface.edit.is_none() {
                hits.push(ViewportHit {
                    line: lines.len() - 1,
                    start_col: 0,
                    end_col: width,
                    target: HitTarget::ConfigRailPage(page_index),
                });
            }
        }
    }
    LineWindow {
        lines,
        hits,
        cursor: None,
        follow_line,
    }
}

struct SectionAccumulator<'a> {
    lines: Vec<Line<'static>>,
    hits: Vec<ViewportHit>,
    extra_hits: Vec<(usize, HitTarget)>,
    follow_line: Option<usize>,
    selectable_items: &'a [usize],
    width: usize,
    focus_rows: bool,
    theme: &'a Theme,
}

impl<'a> SectionAccumulator<'a> {
    fn finish(
        &mut self,
        title: Option<&str>,
        section_lines: &mut Vec<Line<'static>>,
        section_hits: &mut Vec<(usize, usize)>,
        section_focus: &mut Option<usize>,
    ) {
        if section_lines.is_empty() {
            return;
        }
        if !self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        let base = self.lines.len();
        let section_is_focused = self.focus_rows && section_focus.is_some();
        let boxed = crate::ui::box_lines(
            title,
            Some(""),
            std::mem::take(section_lines),
            self.width,
            section_is_focused,
            PanelTone::Default,
            self.theme,
        );
        self.lines.extend(boxed);
        for (row, selection_position) in std::mem::take(section_hits) {
            if self.selectable_items.get(selection_position).is_some() {
                self.hits.push(ViewportHit {
                    line: base + 1 + row,
                    start_col: 0,
                    end_col: self.width,
                    target: HitTarget::ConfigBodyRow(selection_position),
                });
            }
        }
        for (row, target) in std::mem::take(&mut self.extra_hits) {
            self.hits.push(ViewportHit {
                line: base + 1 + row,
                start_col: 0,
                end_col: self.width,
                target,
            });
        }
        if self.focus_rows
            && let Some(row) = section_focus.take()
        {
            self.follow_line = Some(base + 1 + row);
        }
    }
}

pub(super) struct ItemsWindowSpec<'a> {
    pub items: &'a [ConfigItem],
    pub selectable_items: &'a [usize],
    pub selected_position: Option<usize>,
    pub focus_rows: bool,
    pub width: usize,
    pub inline_choice: Option<&'a super::model::InlineChoice>,
}

pub(super) fn build_items_window(spec: &ItemsWindowSpec<'_>, theme: &Theme) -> LineWindow {
    let ItemsWindowSpec {
        items,
        selectable_items,
        selected_position,
        focus_rows,
        width,
        inline_choice,
    } = *spec;
    let label_width = items
        .iter()
        .filter(|item| !item.is_section_header())
        .map(|item| {
            display_width(item.prefix.as_deref().unwrap_or("")) + display_width(&item.label) + 2
        })
        .max()
        .unwrap_or(14)
        .clamp(14, 24);
    let content_width = width.saturating_sub(4).max(1);
    let selected_item_index =
        selected_position.and_then(|position| selectable_items.get(position).copied());

    let mut acc = SectionAccumulator {
        lines: Vec::new(),
        hits: Vec::new(),
        extra_hits: Vec::new(),
        follow_line: None,
        selectable_items,
        width,
        focus_rows,
        theme,
    };
    let mut section_title: Option<String> = None;
    let mut section_lines: Vec<Line<'static>> = Vec::new();
    let mut section_hits: Vec<(usize, usize)> = Vec::new();
    let mut section_focus: Option<usize> = None;
    let mut saw_section = false;

    for (item_index, item) in items.iter().enumerate() {
        if item.is_section_header() {
            acc.finish(
                section_title.as_deref(),
                &mut section_lines,
                &mut section_hits,
                &mut section_focus,
            );
            section_title = Some(item.label.clone());
            saw_section = true;
            continue;
        }
        let selection_position = selectable_items
            .iter()
            .position(|candidate| *candidate == item_index);
        let focused = focus_rows && selected_item_index == Some(item_index);
        if focused {
            section_focus = Some(section_lines.len());
        }
        let (line, is_choice) =
            render_config_item_line(item, label_width, content_width, focused, theme);
        if item.is_selectable()
            && let Some(position) = selection_position
        {
            section_hits.push((section_lines.len(), position));
        }
        section_lines.push(line);
        if focused
            && let Some(choice) = inline_choice
            && is_choice
        {
            append_inline_choice_lines(
                &mut section_lines,
                &mut acc.extra_hits,
                choice,
                label_width,
                theme,
            );
        }
    }
    acc.finish(
        section_title.as_deref(),
        &mut section_lines,
        &mut section_hits,
        &mut section_focus,
    );

    if acc.lines.is_empty() && !saw_section {
        acc.lines.push(Line::from(Span::styled(
            format!("{}{}", glyphs::EMPTY_GUTTER, t!(EMPTY)),
            Style::default().fg(theme.text_faint),
        )));
    }
    LineWindow {
        lines: acc.lines,
        hits: acc.hits,
        cursor: None,
        follow_line: acc.follow_line,
    }
}

fn render_config_item_line(
    item: &ConfigItem,
    label_width: usize,
    content_width: usize,
    focused: bool,
    theme: &Theme,
) -> (Line<'static>, bool) {
    let muted_value = item.value == crate::ui::tr(super::strings::STATE_UNSET)
        || item.value == crate::ui::tr(super::strings::STATE_NONE)
        || item.value.as_str() == "none"
        || item.value == crate::ui::tr(super::strings::STATE_NONE_INSTALLED)
        || item
            .value
            .ends_with(crate::ui::tr(super::strings::STATE_OFF).as_str());
    let is_choice = matches!(
        item.action,
        super::model::ConfigItemAction::PickChoice { .. }
            | super::model::ConfigItemAction::PickModelProtocol { .. }
    );
    let decorated_value;
    let row = KvRow {
        label: &item.label,
        value: if is_choice {
            decorated_value = format!("\u{2039} {} \u{25be} \u{203a}", item.value);
            &decorated_value
        } else {
            &item.value
        },
        meta: item.meta.as_deref().unwrap_or(""),
        inherited: item.inherited,
        focused,
        muted_value,
        warning: item.warning,
        prefix: item.prefix.as_deref(),
    };
    let mut line = render_kv_row(&row, label_width, content_width, theme);
    tint_toggle_value(&mut line, theme);
    (line, is_choice)
}

fn append_inline_choice_lines(
    section_lines: &mut Vec<Line<'static>>,
    extra_hits: &mut Vec<(usize, HitTarget)>,
    choice: &super::model::InlineChoice,
    label_width: usize,
    theme: &Theme,
) {
    for (option_index, option) in choice.options.iter().enumerate() {
        let highlighted = option_index == choice.position;
        let marker = if option == &choice.current {
            "\u{2713}"
        } else {
            " "
        };
        let gutter = if highlighted { "\u{25b8}" } else { " " };
        let style = if highlighted {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        let indent = " ".repeat(label_width);
        let line_index = section_lines.len();
        section_lines.push(Line::from(vec![
            Span::raw(format!(
                "{}{indent}{gutter} {marker} ",
                glyphs::EMPTY_GUTTER
            )),
            Span::styled(option.clone(), style),
        ]));
        extra_hits.push((line_index, HitTarget::ConfigChoiceRow(option_index)));
    }
}

fn tint_toggle_value(line: &mut Line<'static>, theme: &Theme) {
    for span in &mut line.spans {
        let text = span.content.trim_start();
        if text.starts_with(glyphs::ON) {
            span.style = span.style.fg(theme.success);
        } else if text.starts_with(glyphs::OFF) {
            span.style = span.style.fg(theme.text_muted);
        }
    }
}
