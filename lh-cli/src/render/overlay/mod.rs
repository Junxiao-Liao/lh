mod dock;
mod screen;

use crate::ui::{KeyHint, OverlayInputMetrics, ScreenRenderMetrics};

pub(crate) use dock::{dock_height, draw_model_dock};
pub(crate) use screen::draw_screen;

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub screen: Option<ScreenRenderMetrics>,
    pub manages_scroll_zones: bool,
}

pub(super) fn key_hints(pairs: &[(String, String)]) -> Vec<KeyHint<'_>> {
    pairs
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect()
}
