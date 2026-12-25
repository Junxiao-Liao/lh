mod dock;
mod screen;
mod text_screen;

use crate::ui::{OverlayInputMetrics, ScreenRenderMetrics};

pub(crate) use dock::{dock_height, draw_model_dock};
pub(crate) use screen::draw_screen;

#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRenderResult {
    pub input: Option<OverlayInputMetrics>,
    pub screen: Option<ScreenRenderMetrics>,
    pub manages_scroll_zones: bool,
}
