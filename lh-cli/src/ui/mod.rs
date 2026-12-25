mod dock;
mod form;
pub mod glyphs;
mod hit_map;
mod i18n;
mod local_time;
mod panel;
mod pick_list;
mod row_move;
mod screen;
mod selected;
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
pub use local_time::local_time;
pub use panel::{
    PanelSpec, PanelTone, box_lines, register_box_line_regions, render_panel, render_section_box,
};
pub use pick_list::{
    PickListSpec, PickRow, draw_muted_lines, draw_notice, draw_pick_list, draw_search_field,
    split_top,
};
pub use row_move::RowMove;
pub use screen::{
    ScreenFrame, ScreenRenderMetrics, ScreenWithInput, build_breadcrumb_spans, draw_empty_screen,
    draw_empty_screen_with_chips, draw_empty_screen_with_scope, render_hairline, render_screen,
    render_screen_with_metrics, render_screen_with_metrics_drag,
    render_screen_with_metrics_drag_hits, render_screen_with_metrics_hits, title_row_right_start,
};
pub use selected::{fill_focused_row, filled_style};
pub use text::{
    char_display_width, display_width, format_tokens, on_one_line, spans_display_width,
    truncate_ellipsis, truncate_spans_ellipsis, wrap_line, wrap_spans, wrap_with_joins,
};
pub use widgets::{
    Callout, CalloutTone, KeyHint, RenderedActionBar, RenderedSegmented, ScrollbarMetrics,
    ScrollbarState, StatusBannerTone, clamp_scroll, lay_out_segments, register_action_bar_keys,
    register_scope_chips, render_action_bar, render_action_bar_with_hits, render_callout,
    render_chip_group_with_hits, render_scope_chips, render_scrollbar, render_section_header,
    render_section_header_wide, render_segmented_rows, render_segmented_with_hits,
    render_status_banner,
};
