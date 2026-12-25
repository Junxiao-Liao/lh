mod dock;
mod form;
pub mod glyphs;
mod hit_map;
mod i18n;
mod overlay_surface;
mod panel;
mod screen;
mod selected;
mod selection_render;
pub(crate) mod strings;
pub mod text;
pub mod viewport;
mod widgets;

pub use dock::{
    DockFrame, PinnedDockFrame, PinnedDockMetrics, render_dock_frame, render_dock_with_pinned,
};
pub use form::{
    FormControl, FormDialog, FormFieldError, FormFieldSpec, FormFieldState, FormFocus, FormOutcome,
    FormSpec, FormValue, FormValues, InlineFieldSpec, draw_inline_field, render_form_dialog,
    render_input_line,
};
pub use hit_map::{HitMap, HitTarget, OverlayInputMetrics, ScrollZone, ScrollbarZone};
pub use i18n::{tr, tr_replace};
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
pub use selected::{fill_focused_row, filled_style};
pub use selection_render::{selection_lines, selection_lines_windowed};
pub use text::{
    char_display_width, display_width, spans_display_width, truncate_ellipsis,
    truncate_spans_ellipsis, wrap_line, wrap_spans, wrap_with_joins,
};
pub use widgets::{
    Callout, CalloutTone, KeyHint, KvRow, RenderedActionBar, RenderedSegmented, ScrollbarMetrics,
    ScrollbarState, SplitResult, StatusBannerTone, clamp_scroll, lay_out_segments,
    register_action_bar_keys, render_action_bar, render_action_bar_with_hits, render_callout,
    render_chip_group, render_chip_group_with_hits, render_kv_row, render_scrollbar,
    render_section_header, render_section_header_wide, render_segmented_rows,
    render_segmented_with_hits, render_split_panes, render_status_banner,
};
