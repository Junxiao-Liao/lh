use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    HitMap, HitTarget, InlineFieldSpec, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone,
    ScrollbarZone, StatusBannerTone, display_width, draw_inline_field, fill_focused_row, glyphs,
    render_section_box, render_status_banner, strings, tr, truncate_ellipsis,
    viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
    wrap_line, wrap_metadata,
};
use crate::{composer::Editor, theme::Theme};

const SEARCH_HEIGHT: u16 = 3;
const SMALLEST_LIST_HEIGHT: u16 = 4;
const COLUMN_GAP: &str = "  ";
const SCROLLBAR_WIDTH: usize = 1;

pub struct PickRow {
    pub name: String,
    pub detail: String,
    pub detail_color: Option<Color>,
    pub about: String,
    pub target: HitTarget,
}

pub struct PickListSpec<'a> {
    pub search: Option<&'a Editor>,
    pub rows: &'a [PickRow],
    pub selected: Option<usize>,
    pub empty_text: &'a str,
    pub notice: Option<(&'a str, StatusBannerTone)>,
    pub scroll: Option<usize>,
    pub dragging: bool,
}

pub fn draw_search_field(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &Editor,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    draw_inline_field(
        frame,
        InlineFieldSpec {
            area,
            title: &tr(strings::SEARCH),
            prefix: glyphs::EMPTY_GUTTER,
            placeholder: None,
            editor,
            masked: false,
        },
        theme,
        hit_map,
    )
}

pub fn draw_notice(
    frame: &mut Frame<'_>,
    area: Rect,
    notice: Option<(&str, StatusBannerTone)>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Rect {
    let Some((text, tone)) = notice else {
        return area;
    };
    let lines = render_status_banner(text, tone, area.width as usize, theme);
    let (notice_area, rest) = split_top(area, lines.len() as u16);
    frame.render_widget(Paragraph::new(lines), notice_area);
    hit_map.push_selection_region(notice_area);
    rest
}

pub fn draw_pick_list(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &PickListSpec<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let (input, rest) = match spec.search {
        Some(editor) => {
            let (search_area, rest) = split_top(area, SEARCH_HEIGHT);
            let input = draw_search_field(frame, search_area, editor, theme, hit_map);
            (input, rest)
        }
        None => (None, area),
    };
    let rest = draw_notice(frame, rest, spec.notice, theme, hit_map);
    let columns = PickColumns::of(spec.rows, rest.width.saturating_sub(2) as usize);
    let most_about_lines = spec
        .rows
        .iter()
        .map(|row| columns.about_lines(row).len() as u16)
        .max()
        .unwrap_or(0);
    let about_height = most_about_lines
        .min(rest.height / 2)
        .min(rest.height.saturating_sub(SMALLEST_LIST_HEIGHT));
    let (list_area, about_area) = split_top(rest, rest.height - about_height);
    draw_rows(frame, list_area, spec, &columns, theme, hit_map);
    if let Some(row) = spec.selected.and_then(|selected| spec.rows.get(selected)) {
        draw_muted_lines(frame, about_area, columns.about_lines(row), theme);
        hit_map.push_selection_region(about_area);
    }
    input
}

pub fn split_top(area: Rect, height: u16) -> (Rect, Rect) {
    let height = height.min(area.height);
    let below = area.y.saturating_add(height);
    (
        Rect::new(area.x, area.y, area.width, height),
        Rect::new(area.x, below, area.width, area.height - height),
    )
}

pub struct PickColumns {
    name_width: usize,
    detail_width: usize,
}

impl PickColumns {
    pub fn of(rows: &[PickRow], width: usize) -> Self {
        let taken = display_width(glyphs::FOCUS_GUTTER) + SCROLLBAR_WIDTH;
        let available = width.saturating_sub(taken);
        let longest = |text: fn(&PickRow) -> &str| {
            rows.iter()
                .map(|row| display_width(text(row)))
                .max()
                .unwrap_or(0)
        };
        let longest_detail = longest(|row| &row.detail);
        if longest_detail == 0 {
            return Self {
                name_width: available,
                detail_width: 0,
            };
        }
        let for_both = available.saturating_sub(COLUMN_GAP.len());
        let name_width = longest(|row| &row.name).min(
            for_both
                .saturating_sub(longest_detail)
                .max(for_both * 2 / 5),
        );
        Self {
            name_width,
            detail_width: for_both - name_width,
        }
    }

    pub fn name_width(&self) -> usize {
        self.name_width
    }

    pub fn about_lines(&self, row: &PickRow) -> Vec<String> {
        let cut_name = (display_width(&row.name) > self.name_width).then_some(&row.name);
        let cut_detail = (display_width(&row.detail) > self.detail_width).then_some(&row.detail);
        let width = self.name_width + self.detail_width;
        cut_name
            .into_iter()
            .chain(cut_detail)
            .chain((!row.about.is_empty()).then_some(&row.about))
            .flat_map(|text| wrap_metadata(text, width.max(1)))
            .collect()
    }

    fn line(&self, row: &PickRow, focused: bool, width: usize, theme: &Theme) -> Line<'static> {
        let gutter = if focused {
            glyphs::FOCUS_GUTTER
        } else {
            glyphs::EMPTY_GUTTER
        };
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let name = truncate_ellipsis(&row.name, self.name_width);
        let padding = self.name_width.saturating_sub(display_width(&name));
        let detail_color = row.detail_color.unwrap_or(theme.text_muted);
        let spans = vec![
            Span::styled(gutter, bold.fg(theme.accent)),
            Span::styled(name, bold.fg(theme.text_strong)),
            Span::raw(" ".repeat(padding) + COLUMN_GAP),
            Span::styled(
                truncate_ellipsis(&row.detail, self.detail_width),
                Style::default().fg(detail_color),
            ),
        ];
        Line::from(if focused {
            fill_focused_row(spans, width, theme)
        } else {
            spans
        })
    }
}

pub fn draw_muted_lines(frame: &mut Frame<'_>, area: Rect, mut lines: Vec<String>, theme: &Theme) {
    let height = area.height as usize;
    if lines.len() > height {
        lines.truncate(height);
        if let Some(last) = lines.last_mut() {
            let width = (area.width as usize).saturating_sub(display_width(glyphs::EMPTY_GUTTER));
            *last = truncate_ellipsis(&format!("{last} …"), width);
        }
    }
    let lines: Vec<Line<'static>> = lines
        .into_iter()
        .map(|line| {
            Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(line, Style::default().fg(theme.text_muted)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &PickListSpec<'_>,
    columns: &PickColumns,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: None,
            badge: None,
            focused: spec.search.is_none() && spec.selected.is_some(),
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    );
    if spec.rows.is_empty() {
        let text_width = (inner.width as usize)
            .saturating_sub(display_width(glyphs::EMPTY_GUTTER) + SCROLLBAR_WIDTH);
        let lines = wrap_line(spec.empty_text, text_width.max(1));
        draw_muted_lines(frame, inner, lines, theme);
        hit_map.push_selection_region(inner);
        hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
        return;
    }
    draw_pick_rows(
        frame,
        inner,
        &PickRows {
            rows: spec.rows,
            columns,
            selected: spec.selected,
            view: LineWindowView {
                scroll: spec.scroll,
                scroll_zone: ScrollZone::OverlayList,
                scrollbar_zone: ScrollbarZone::OverlayList,
                dragging: spec.dragging,
            },
        },
        theme,
        hit_map,
    );
}

pub struct PickRows<'a> {
    pub rows: &'a [PickRow],
    pub columns: &'a PickColumns,
    pub selected: Option<usize>,
    pub view: LineWindowView,
}

pub fn draw_pick_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    list: &PickRows<'_>,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let width = area.width as usize;
    let mut window = LineWindow::new(
        list.rows
            .iter()
            .enumerate()
            .map(|(position, row)| {
                list.columns
                    .line(row, list.selected == Some(position), width, theme)
            })
            .collect(),
    );
    window.hits = list
        .rows
        .iter()
        .enumerate()
        .map(|(line, row)| ViewportHit {
            line,
            start_col: 0,
            end_col: width,
            target: row.target.clone(),
        })
        .collect();
    window.follow_line = list.selected.filter(|_| list.view.scroll.is_none());
    draw_line_window(frame, area, &window, list.view, hit_map, theme);
}
