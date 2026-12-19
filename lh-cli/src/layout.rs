use ratatui::layout::Rect;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;
pub const MAX_COMPOSER_LINES: u16 = 10;
pub const MAX_FOOTER_LINES: u16 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub header: Rect,
    pub header_rule: Option<Rect>,
    pub tabs: Option<Rect>,
    pub transcript: Rect,
    pub dock: Option<Rect>,
    pub toast: Option<Rect>,
    pub composer_top_rule: Option<Rect>,
    pub composer: Rect,
    pub composer_bottom_rule: Option<Rect>,
    pub status: Rect,
    pub tasks: Option<Rect>,
}

#[allow(clippy::too_many_arguments)]
pub fn compute(
    width: u16,
    height: u16,
    composer_lines: u16,
    tab_count: usize,
    task_count: usize,
    footer_focused: bool,
    has_toast: bool,
    dock_lines: u16,
) -> Layout {
    let header_h = if height >= 3 { 1 } else { 0 };
    let header_rule_h = u16::from(height >= 9 && header_h > 0);
    let tab_h = if tab_count > 1 && height >= 7 { 2 } else { 0 };
    let status_h = if height >= 2 { 1 } else { 0 };
    let show_rules = height >= 9;
    let suppress_composer_top_rule = dock_lines > 0 && !has_toast;
    let rules_h = if show_rules {
        if suppress_composer_top_rule { 1 } else { 2 }
    } else {
        0
    };
    let toast_h = if has_toast && height >= 6 { 1 } else { 0 };
    let raw_footer = if task_count > 0 {
        let base = (task_count as u16).min(MAX_FOOTER_LINES) + 1;
        if footer_focused { base + 1 } else { base }
    } else {
        0
    };
    let footer_h =
        raw_footer.min(height.saturating_sub(header_h + header_rule_h + tab_h + status_h + 2));

    let max_composer = height
        .saturating_sub(
            header_h + header_rule_h + tab_h + status_h + rules_h + toast_h + footer_h + 1,
        )
        .min(MAX_COMPOSER_LINES);
    let composer_h = if max_composer == 0 {
        0
    } else {
        composer_lines.clamp(1, max_composer)
    };

    let max_dock = height.saturating_sub(
        header_h + header_rule_h + tab_h + status_h + rules_h + toast_h + footer_h + composer_h + 2,
    );
    let dock_h = dock_lines.min(max_dock);

    let used = header_h
        + header_rule_h
        + tab_h
        + dock_h
        + toast_h
        + rules_h
        + composer_h
        + status_h
        + footer_h;
    let transcript_h = height.saturating_sub(used);

    let mut y = 0u16;
    let header = Rect::new(0, y, width, header_h);
    y += header_h;

    let header_rule = if header_rule_h > 0 {
        let rect = Rect::new(0, y, width, 1);
        y += 1;
        Some(rect)
    } else {
        None
    };

    let tabs = if tab_h > 0 {
        let rect = Rect::new(0, y, width, tab_h);
        y += tab_h;
        Some(rect)
    } else {
        None
    };

    let transcript = Rect::new(0, y, width, transcript_h);
    y += transcript_h;

    let dock = if dock_h > 0 {
        let rect = Rect::new(0, y, width, dock_h);
        y += dock_h;
        Some(rect)
    } else {
        None
    };

    let toast = if toast_h > 0 {
        let rect = Rect::new(0, y, width, toast_h);
        y += toast_h;
        Some(rect)
    } else {
        None
    };

    let composer_top_rule = if show_rules && !suppress_composer_top_rule {
        let rect = Rect::new(0, y, width, 1);
        y += 1;
        Some(rect)
    } else {
        None
    };

    let composer = Rect::new(0, y, width, composer_h);
    y += composer_h;

    let composer_bottom_rule = if show_rules {
        let rect = Rect::new(0, y, width, 1);
        y += 1;
        Some(rect)
    } else {
        None
    };

    let status = Rect::new(0, y, width, status_h);
    y += status_h;

    let tasks = if footer_h > 0 && y < height {
        Some(Rect::new(0, y, width, footer_h.min(height - y)))
    } else {
        None
    };

    Layout {
        header,
        header_rule,
        tabs,
        transcript,
        dock,
        toast,
        composer_top_rule,
        composer,
        composer_bottom_rule,
        status,
        tasks,
    }
}

pub fn is_compact(width: u16, height: u16) -> bool {
    width < MIN_WIDTH || height < MIN_HEIGHT
}
