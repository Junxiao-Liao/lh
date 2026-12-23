mod dock;
mod screen;

use ratatui::text::Line;

use crate::ui::{KeyHint, OverlayInputMetrics, ScreenRenderMetrics};

pub(crate) use dock::{dock_height, draw_dock};
pub(crate) use screen::draw_screen;

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub screen: Option<ScreenRenderMetrics>,
    pub manages_scroll_zones: bool,
}

pub(super) type ChoiceHit = (usize, u16, u16, usize);
pub(super) type ChoiceRender = (Vec<Line<'static>>, Vec<ChoiceHit>);

pub(super) fn key_hints(pairs: &[(String, String)]) -> Vec<KeyHint<'_>> {
    pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect()
}
