mod action_bar;
mod callout;
mod form_dialog;
mod form_dialog_render;
pub mod glyphs;
mod hit_map;
mod inline_field;
mod kv_rows;
mod nav_buttons;
mod panel;
mod screen;
mod scrollbar;
mod segmented;
mod split;
mod status_banner;
pub mod viewport;

pub use action_bar::{
    KeyHint, RenderedActionBar, register_action_bar_keys, render_action_bar,
    render_action_bar_with_hits,
};
pub use callout::{Callout, CalloutTone, render_callout};
pub use form_dialog::{
    FormControl, FormDialog, FormFieldError, FormFieldSpec, FormFieldState, FormFocus, FormOutcome,
    FormSpec, FormValue, FormValues,
};
pub use form_dialog_render::{FormRenderMetrics, render_form_dialog};
pub use hit_map::{HitMap, HitTarget, OverlayInputMetrics, ScrollZone, ScrollbarZone};
pub use inline_field::{draw_inline_field, render_input_line};
pub use kv_rows::{KvRow, render_kv_row, render_section_header, render_section_header_wide};
pub use nav_buttons::{
    NavBarSpec, NavButton, RenderedNavBar, render_nav_bar, render_nav_bar_with_hits,
};
pub(crate) use panel::clip_line;
pub use panel::{PanelSpec, PanelTone, box_lines, render_panel, render_section_box};
pub use screen::{
    PinnedDockMetrics, ScreenFrame, ScreenRenderMetrics, build_breadcrumb_spans, render_dock,
    render_dock_with_metrics, render_dock_with_pinned, render_screen, render_screen_with_metrics,
    render_screen_with_metrics_drag, title_row_right_start, truncate_ellipsis,
};
pub use scrollbar::{ScrollbarMetrics, ScrollbarState, clamp_scroll, render_scrollbar};
pub use segmented::{
    RenderedSegmented, render_chip_group, render_chip_group_with_hits, render_segmented,
    render_segmented_with_hits,
};
pub use split::{SplitResult, render_split_panes};
pub use status_banner::{StatusBannerTone, render_status_banner};
