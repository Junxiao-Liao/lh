//! Screen region computation. The transcript owns the flexible middle; the
//! status line and composer anchor the bottom; the tab strip appears only with
//! more than one view. Below the minimum height the transcript collapses
//! rather than clipping the composer.

use ratatui::layout::Rect;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;
pub const MAX_COMPOSER_LINES: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub header: Rect,
    pub tabs: Option<Rect>,
    pub transcript: Rect,
    pub status: Rect,
    pub composer: Rect,
}

pub fn compute(width: u16, height: u16, composer_lines: u16, tab_count: usize) -> Layout {
    let composer_height = composer_lines.clamp(1, MAX_COMPOSER_LINES);
    let tab_height = if tab_count > 1 { 1 } else { 0 };
    let header = Rect::new(0, 0, width, 1);
    let tabs = if tab_height > 0 {
        Some(Rect::new(0, 1, width, 1))
    } else {
        None
    };
    let fixed = 1 + tab_height + 1 + composer_height;
    let transcript_height = height.saturating_sub(fixed);
    let transcript_top = 1 + tab_height;
    let transcript = Rect::new(0, transcript_top, width, transcript_height);
    let status = Rect::new(0, transcript_top + transcript_height, width, 1);
    let composer = Rect::new(0, status.y + 1, width, composer_height);
    Layout {
        header,
        tabs,
        transcript,
        status,
        composer,
    }
}

/// Whether the terminal is below the usable minimum and needs the compact form.
pub fn is_compact(width: u16, height: u16) -> bool {
    width < MIN_WIDTH || height < MIN_HEIGHT
}