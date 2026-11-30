use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::glyphs::{EMPTY_GUTTER, NAV_BACK, NAV_FINISH, NAV_NEXT, NAV_SKIP};
use crate::{theme::Theme, transcript::display_width};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavButton {
    Back,
    Skip,
    Next,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavBarSpec {
    pub show_back: bool,
    pub show_skip: bool,
    pub is_last: bool,
    pub can_advance: bool,
    pub focused: Option<NavButton>,
}

pub struct RenderedNavBar {
    pub line: Line<'static>,
    pub buttons: Vec<(u16, u16, NavButton)>,
}

pub fn render_nav_bar(spec: &NavBarSpec, width: usize, theme: &Theme) -> Line<'static> {
    render_nav_bar_with_hits(spec, width, theme).line
}

pub fn render_nav_bar_with_hits(spec: &NavBarSpec, width: usize, theme: &Theme) -> RenderedNavBar {
    if width == 0 {
        return RenderedNavBar {
            line: Line::default(),
            buttons: Vec::new(),
        };
    }
    let right_limit = width.saturating_sub(1).max(1);
    let mut spans = vec![Span::styled(EMPTY_GUTTER, Style::default())];
    let mut buttons = Vec::new();
    let mut used = display_width(EMPTY_GUTTER);

    if spec.show_back {
        used = push_button(
            &mut spans,
            &mut buttons,
            NAV_BACK,
            NavButton::Back,
            true,
            spec.focused == Some(NavButton::Back),
            used,
            theme,
        );
    }

    let advance_button = if spec.is_last {
        NavButton::Finish
    } else {
        NavButton::Next
    };
    let advance_label = if spec.is_last { NAV_FINISH } else { NAV_NEXT };
    let mut right_items: Vec<(&'static str, NavButton, bool, bool)> = Vec::new();
    if spec.show_skip {
        right_items.push((
            NAV_SKIP,
            NavButton::Skip,
            true,
            spec.focused == Some(NavButton::Skip),
        ));
    }
    right_items.push((
        advance_label,
        advance_button,
        spec.can_advance,
        spec.focused == Some(advance_button),
    ));

    let sep = "    ";
    let right_width: usize = right_items
        .iter()
        .enumerate()
        .map(|(index, (label, _, _, _))| {
            framed_width(label) + if index > 0 { display_width(sep) } else { 0 }
        })
        .sum();

    if used + 2 + right_width <= right_limit {
        let mut column = right_limit - right_width;
        spans.push(Span::raw(" ".repeat(column - used)));
        for (index, (label, button, enabled, focused)) in right_items.into_iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw(sep));
                column += display_width(sep);
            }
            column = push_button(
                &mut spans,
                &mut buttons,
                label,
                button,
                enabled,
                focused,
                column,
                theme,
            );
        }
    }

    RenderedNavBar {
        line: Line::from(spans),
        buttons,
    }
}

fn framed_width(label: &str) -> usize {
    display_width(label) + 4
}

#[allow(clippy::too_many_arguments)]
fn push_button(
    spans: &mut Vec<Span<'static>>,
    buttons: &mut Vec<(u16, u16, NavButton)>,
    label: &'static str,
    button: NavButton,
    enabled: bool,
    focused: bool,
    column: usize,
    theme: &Theme,
) -> usize {
    let start = column;
    if !enabled {
        spans.push(Span::styled(
            format!("[ {label} ]"),
            Style::default().fg(theme.text_faint),
        ));
    } else if focused {
        spans.push(Span::styled(
            format!("[ {label} ]"),
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        spans.push(Span::styled("[ ", Style::default().fg(theme.border)));
        spans.push(Span::styled(
            label.to_owned(),
            Style::default().fg(theme.text_strong),
        ));
        spans.push(Span::styled(" ]", Style::default().fg(theme.border)));
    }
    let end = start + framed_width(label);
    buttons.push((column16(start), column16(end), button));
    end
}

fn column16(column: usize) -> u16 {
    u16::try_from(column).unwrap_or(u16::MAX)
}
