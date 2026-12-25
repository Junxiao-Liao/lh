use lh_core::api::config::WriteScope;
use ratatui::layout::Rect;

use super::segmented::{RenderedSegmented, render_chip_group_with_hits};
use crate::{
    theme::Theme,
    ui::{HitMap, HitTarget, strings, tr},
};

const SCOPES: [WriteScope; 2] = [WriteScope::Project, WriteScope::Global];

pub fn render_scope_chips(scope: WriteScope, theme: &Theme) -> RenderedSegmented {
    let selected = SCOPES
        .iter()
        .position(|candidate| *candidate == scope)
        .unwrap_or(0);
    render_chip_group_with_hits(
        &tr(strings::SCOPE),
        &[&tr(strings::SCOPE_PROJECT), &tr(strings::SCOPE_GLOBAL)],
        selected,
        Some("ctrl+s"),
        theme,
    )
}

pub fn register_scope_chips(chips: &RenderedSegmented, x: u16, row: u16, hit_map: &mut HitMap) {
    for (start, end, index) in &chips.ranges {
        if let Some(scope) = SCOPES.get(*index) {
            hit_map.push_target(
                Rect::new(
                    x.saturating_add(*start as u16),
                    row,
                    end.saturating_sub(*start) as u16,
                    1,
                ),
                HitTarget::Scope(*scope),
            );
        }
    }
}
