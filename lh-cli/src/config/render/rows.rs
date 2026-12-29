use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::{
    composer::Editor,
    config::{
        choice_values::value_meaning,
        model::{ConfigItem, ConfigItemAction, InlineChoice, InlineChoiceTarget, ValueTone},
    },
    theme::Theme,
    ui::{
        HitTarget, display_width, fill_focused_row, glyphs, render_input_line,
        render_section_header_wide, truncate_ellipsis,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
        wrap_metadata,
    },
};

const GUTTER_WIDTH: usize = 2;
const COLUMN_GAP: usize = 2;
const NARROWEST_LABEL: usize = 14;
const OPTION_INDENT: &str = "    ";

pub(super) struct EditedValue<'a> {
    pub editor: &'a Editor,
    pub masked: bool,
    pub placeholder: Option<String>,
}

pub(super) struct RowsView<'a> {
    pub items: &'a [ConfigItem],
    pub selected: Option<usize>,
    pub edited: Option<EditedValue<'a>>,
    pub choice: Option<&'a InlineChoice>,
}

pub(super) struct RowColumns {
    label: usize,
    meta: usize,
    width: usize,
}

impl RowColumns {
    pub(super) fn of(items: &[ConfigItem], width: usize) -> Self {
        let longest = |lengths: &mut dyn Iterator<Item = usize>| lengths.max().unwrap_or(0);
        let meta = longest(&mut items.iter().map(|item| display_width(&item.meta)));
        let label = longest(
            &mut items
                .iter()
                .filter(|item| !item.value.is_empty() || item.is_edited_in_place())
                .map(label_width),
        );
        Self {
            label: label.clamp(NARROWEST_LABEL, NARROWEST_LABEL.max(width / 2)),
            meta: if meta == 0 { 0 } else { meta + COLUMN_GAP },
            width,
        }
    }

    fn value_column(&self) -> usize {
        GUTTER_WIDTH + self.label + COLUMN_GAP
    }

    fn value_room(&self) -> usize {
        self.width.saturating_sub(self.value_column() + self.meta)
    }

    fn label_room(&self, item: &ConfigItem) -> usize {
        if item.value.is_empty() {
            self.width.saturating_sub(GUTTER_WIDTH + self.meta)
        } else {
            self.label
        }
    }

    pub(super) fn note_lines(&self, item: &ConfigItem) -> Vec<String> {
        let label_is_cut = label_width(item) > self.label_room(item);
        let value = shown_value(item);
        let value_is_cut = display_width(&value) > self.value_room();
        [
            label_is_cut.then_some(item.label.as_str()),
            value_is_cut.then_some(item.value.as_str()),
            Some(item.note.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter(|text| !text.is_empty())
        .flat_map(str::lines)
        .flat_map(|text| wrap_metadata(text, self.width.saturating_sub(GUTTER_WIDTH).max(1)))
        .collect()
    }
}

fn label_width(item: &ConfigItem) -> usize {
    display_width(&item.prefix) + display_width(&item.label)
}

fn shown_value(item: &ConfigItem) -> String {
    match item.action {
        ConfigItemAction::PickChoice { .. } | ConfigItemAction::PickModelProtocol { .. } => {
            format!("‹ {} ▾ ›", item.value)
        }
        _ => item.value.clone(),
    }
}

pub(super) fn rows_window(view: &RowsView<'_>, columns: &RowColumns, theme: &Theme) -> LineWindow {
    let mut window = LineWindow::new(Vec::new());
    let mut position = 0;
    for item in view.items {
        if item.is_section_header() {
            if !window.lines.is_empty() {
                window.lines.push(Line::default());
            }
            window.lines.push(render_section_header_wide(
                &item.label,
                columns.width,
                theme,
            ));
            continue;
        }
        let line = window.lines.len();
        let focused = item.is_selectable() && view.selected == Some(position);
        let edited = view.edited.as_ref().filter(|_| focused);
        window.lines.push(match edited {
            Some(edited) => edited_line(item, edited, columns, theme),
            None => match view.choice.filter(|_| focused) {
                Some(choice) => item_line(&named_choice(item, choice), columns, true, theme),
                None => item_line(item, columns, focused, theme),
            },
        });
        if edited.is_some() {
            window.cursor = Some(ViewportCursor {
                line,
                prefix_cols: columns.value_column(),
                input_width: columns.width,
            });
        }
        if item.is_selectable() {
            window.hits.push(ViewportHit {
                line,
                start_col: 0,
                end_col: columns.width,
                target: HitTarget::ConfigBodyRow(position),
            });
            position += 1;
        }
        if focused {
            window.follow_line = Some(line);
            if let Some(choice) = view.choice {
                push_options(&mut window, choice, columns.width, theme);
            }
        }
    }
    window
}

fn named_choice(item: &ConfigItem, choice: &InlineChoice) -> ConfigItem {
    match &choice.target {
        InlineChoiceTarget::ModelProtocol(model_ref) if item.value.is_empty() => ConfigItem {
            value: model_ref.clone(),
            ..item.clone()
        },
        _ => item.clone(),
    }
}

fn gutter(focused: bool, theme: &Theme) -> Span<'static> {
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

fn label_spans(item: &ConfigItem, room: usize, focused: bool, theme: &Theme) -> [Span<'static>; 3] {
    let prefix_width = display_width(&item.prefix);
    let label = truncate_ellipsis(&item.label, room.saturating_sub(prefix_width));
    let padding = room.saturating_sub(prefix_width + display_width(&label)) + COLUMN_GAP;
    let style = if focused {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    [
        Span::styled(item.prefix.clone(), Style::default().fg(theme.text_faint)),
        Span::styled(label, style),
        Span::raw(" ".repeat(padding)),
    ]
}

fn item_line(
    item: &ConfigItem,
    columns: &RowColumns,
    focused: bool,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![gutter(focused, theme)];
    let label_room = columns.label_room(item);
    spans.extend(label_spans(item, label_room, focused, theme));
    if !item.value.is_empty() {
        let value = truncate_ellipsis(&shown_value(item), columns.value_room());
        let padding = columns.value_room().saturating_sub(display_width(&value)) + COLUMN_GAP;
        spans.push(Span::styled(
            value,
            Style::default().fg(tone_color(item.tone, theme)),
        ));
        spans.push(Span::raw(" ".repeat(padding)));
    }
    if !item.meta.is_empty() {
        let padding = columns
            .meta
            .saturating_sub(COLUMN_GAP + display_width(&item.meta));
        spans.push(Span::raw(" ".repeat(padding)));
        spans.push(Span::styled(
            item.meta.clone(),
            Style::default().fg(theme.text_faint),
        ));
    }
    Line::from(if focused {
        fill_focused_row(spans, columns.width, theme)
    } else {
        spans
    })
}

fn tone_color(tone: ValueTone, theme: &Theme) -> Color {
    match tone {
        ValueTone::Plain => theme.text,
        ValueTone::On => theme.success,
        ValueTone::Muted => theme.text_muted,
        ValueTone::Warning => theme.warning,
    }
}

fn edited_line(
    item: &ConfigItem,
    edited: &EditedValue<'_>,
    columns: &RowColumns,
    theme: &Theme,
) -> Line<'static> {
    let input = render_input_line(
        "",
        edited.placeholder.as_deref(),
        edited.editor,
        edited.masked,
        columns.width.saturating_sub(columns.value_column()),
        theme,
    );
    Line::from(
        std::iter::once(gutter(true, theme))
            .chain(label_spans(item, columns.label, true, theme))
            .chain(input.spans)
            .collect::<Vec<_>>(),
    )
}

fn longest_option(choice: &InlineChoice) -> usize {
    let widths = choice.options.iter().map(|option| display_width(option));
    widths.max().unwrap_or(0)
}

fn option_meaning(choice: &InlineChoice, option: &str) -> String {
    match &choice.target {
        InlineChoiceTarget::Key(key) => value_meaning(key, option),
        InlineChoiceTarget::ModelProtocol(_) => value_meaning("protocol", option),
    }
}

fn meaning_room(choice: &InlineChoice, width: usize) -> usize {
    width.saturating_sub(OPTION_INDENT.len() + 4 + longest_option(choice) + COLUMN_GAP + 1)
}

pub(super) fn cut_meaning(choice: &InlineChoice, width: usize) -> String {
    let meaning = choice
        .selected_value()
        .map_or_default(|option| option_meaning(choice, option));
    if display_width(&meaning) > meaning_room(choice, width) {
        meaning
    } else {
        String::new()
    }
}

fn push_options(window: &mut LineWindow, choice: &InlineChoice, width: usize, theme: &Theme) {
    let name_width = longest_option(choice);
    for (index, option) in choice.options.iter().enumerate() {
        let highlighted = index == choice.position;
        let line = window.lines.len();
        let mark = if option == &choice.current {
            glyphs::CHOSEN
        } else {
            glyphs::NOT_CHOSEN
        };
        let name_style = if highlighted {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let padding = " ".repeat(name_width - display_width(option) + COLUMN_GAP);
        window.lines.push(Line::from(vec![
            Span::raw(OPTION_INDENT),
            gutter(highlighted, theme),
            Span::styled(format!("{mark} {option}{padding}"), name_style),
            Span::styled(
                truncate_ellipsis(&option_meaning(choice, option), meaning_room(choice, width)),
                Style::default().fg(theme.text_muted),
            ),
        ]));
        window.hits.push(ViewportHit {
            line,
            start_col: 0,
            end_col: width,
            target: HitTarget::ConfigChoiceRow(index),
        });
        if highlighted {
            window.follow_line = Some(line);
        }
    }
}
