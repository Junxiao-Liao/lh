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

pub fn render_nav_bar(spec: &NavBarSpec, width: usize, theme: &Theme) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let right_limit = width.saturating_sub(1).max(1);
    let mut spans = vec![Span::styled(EMPTY_GUTTER, Style::default())];
    let mut used = display_width(EMPTY_GUTTER);

    if spec.show_back {
        let style = button_style(true, spec.focused == Some(NavButton::Back), theme);
        spans.push(Span::styled(NAV_BACK, style));
        used += display_width(NAV_BACK);
    }

    let mut right_items: Vec<(&'static str, Style)> = Vec::new();
    if spec.show_skip {
        right_items.push((
            NAV_SKIP,
            button_style(true, spec.focused == Some(NavButton::Skip), theme),
        ));
    }
    let advance_button = if spec.is_last {
        NavButton::Finish
    } else {
        NavButton::Next
    };
    let advance_label = if spec.is_last { NAV_FINISH } else { NAV_NEXT };
    right_items.push((
        advance_label,
        button_style(spec.can_advance, spec.focused == Some(advance_button), theme),
    ));

    let sep = "    ";
    let right_width: usize = right_items
        .iter()
        .enumerate()
        .map(|(index, (label, _))| {
            display_width(label) + if index > 0 { display_width(sep) } else { 0 }
        })
        .sum();

    if used + 2 + right_width <= right_limit {
        let gap = right_limit - used - right_width;
        spans.push(Span::raw(" ".repeat(gap)));
        for (index, (label, style)) in right_items.into_iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw(sep));
            }
            spans.push(Span::styled(label, style));
        }
    }

    Line::from(spans)
}

fn button_style(enabled: bool, focused: bool, theme: &Theme) -> Style {
    if !enabled {
        Style::default().fg(theme.text_faint)
    } else if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_strong)
    }
}
