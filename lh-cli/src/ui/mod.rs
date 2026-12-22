mod action_bar;
mod callout;
mod dock;
mod form_dialog;
mod form_dialog_render;
mod form_spec;
pub mod glyphs;
mod hit_map;
mod i18n;
mod inline_field;
mod kv_rows;
mod overlay_surface;
mod panel;
mod screen;
mod scrollbar;
mod segmented;
mod selection_render;
mod split;
mod status_banner;
pub(crate) mod strings;
pub mod text;
pub mod viewport;

pub use action_bar::{
    KeyHint, RenderedActionBar, register_action_bar_keys, render_action_bar,
    render_action_bar_with_hits,
};
pub use callout::{Callout, CalloutTone, render_callout};
pub use dock::{
    DockFrame, PinnedDockMetrics, render_dock, render_dock_frame, render_dock_with_metrics,
    render_dock_with_pinned,
};
pub use form_dialog::FormDialog;
pub use form_dialog_render::{FormRenderMetrics, render_form_dialog};
pub use form_spec::{
    FormControl, FormFieldError, FormFieldSpec, FormFieldState, FormFocus, FormOutcome, FormSpec,
    FormValue, FormValues,
};
pub use hit_map::{HitMap, HitTarget, OverlayInputMetrics, ScrollZone, ScrollbarZone};
pub use i18n::{tr, tr_replace};
pub use inline_field::{draw_inline_field, render_input_line};
pub use kv_rows::{KvRow, render_kv_row, render_section_header, render_section_header_wide};
pub use overlay_surface::{
    APPROVAL_GRACE_MS, approval_grace_deadline_ms, is_approval_commit_key, is_approval_in_grace,
};
pub use panel::{
    PanelSpec, PanelTone, box_lines, register_box_line_regions, render_panel, render_section_box,
};
pub use screen::{
    ScreenFrame, ScreenRenderMetrics, build_breadcrumb_spans, render_screen,
    render_screen_with_metrics, render_screen_with_metrics_drag,
    render_screen_with_metrics_drag_hits, render_screen_with_metrics_hits, title_row_right_start,
};
pub use scrollbar::{ScrollbarMetrics, ScrollbarState, clamp_scroll, render_scrollbar};
pub use segmented::{
    RenderedSegmented, render_chip_group, render_chip_group_with_hits, render_segmented,
    render_segmented_with_hits,
};
pub use selection_render::{selection_lines, selection_lines_windowed};
pub use split::{SplitResult, render_split_panes};
pub use status_banner::{StatusBannerTone, render_status_banner};
pub use text::{
    char_display_width, display_width, spans_display_width, truncate_ellipsis,
    truncate_spans_ellipsis, wrap_line, wrap_spans, wrap_with_joins,
};
