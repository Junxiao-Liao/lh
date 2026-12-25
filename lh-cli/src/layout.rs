use ratatui::layout::Rect;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 8;
pub const MAX_COMPOSER_LINES: u16 = 10;
pub const MAX_FOOTER_LINES: u16 = 4;
const DOCK_FIRST_BELOW_HEIGHT: u16 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub header: Rect,
    pub header_rule: Option<Rect>,
    pub transcript: Rect,
    pub waiting_prompts: Option<Rect>,
    pub dock: Option<Rect>,
    pub toast: Option<Rect>,
    pub composer_top_rule: Option<Rect>,
    pub composer: Rect,
    pub composer_bottom_rule: Option<Rect>,
    pub status: Rect,
    pub tasks: Option<Rect>,
}

pub struct LayoutSpec {
    pub width: u16,
    pub height: u16,
    pub composer_lines: u16,
    pub task_count: usize,
    pub footer_focus_rows: u16,
    pub has_toast: bool,
    pub dock_lines: u16,
    pub waiting_prompt_rows: u16,
}

pub fn compute(spec: &LayoutSpec) -> Layout {
    let LayoutSpec {
        width,
        height,
        composer_lines,
        task_count,
        footer_focus_rows,
        has_toast,
        dock_lines,
        waiting_prompt_rows,
    } = *spec;
    let dock_first = dock_lines > 0 && height < DOCK_FIRST_BELOW_HEIGHT;
    let header_h = u16::from(height >= 3 && !dock_first);
    let header_rule_h = u16::from(height >= 9 && header_h > 0);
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
        (task_count as u16).min(MAX_FOOTER_LINES) + 1 + footer_focus_rows
    } else {
        0
    };
    let footer_h = raw_footer.min(height.saturating_sub(header_h + header_rule_h + status_h + 2));

    let max_composer = height
        .saturating_sub(header_h + header_rule_h + status_h + rules_h + toast_h + footer_h + 1)
        .min(MAX_COMPOSER_LINES);
    let composer_h = if max_composer == 0 {
        0
    } else {
        composer_lines.clamp(1, max_composer)
    };

    let min_transcript = if dock_first { 0 } else { 2 };
    let max_dock = height.saturating_sub(
        header_h
            + header_rule_h
            + status_h
            + rules_h
            + toast_h
            + footer_h
            + composer_h
            + min_transcript,
    );
    let dock_h = dock_lines.min(max_dock);

    let used =
        header_h + header_rule_h + dock_h + toast_h + rules_h + composer_h + status_h + footer_h;
    let free_h = height.saturating_sub(used);
    let waiting_h = waiting_prompt_rows.min(free_h.saturating_sub(min_transcript));
    let transcript_h = free_h - waiting_h;

    let mut y = 0u16;
    let mut take = |h: u16| {
        let rect = Rect::new(0, y, width, h);
        y += h;
        rect
    };
    let header = take(header_h);
    let header_rule = (header_rule_h > 0).then(|| take(header_rule_h));
    let transcript = take(transcript_h);
    let waiting_prompts = (waiting_h > 0).then(|| take(waiting_h));
    let dock = (dock_h > 0).then(|| take(dock_h));
    let toast = (toast_h > 0).then(|| take(toast_h));
    let composer_top_rule = (show_rules && !suppress_composer_top_rule).then(|| take(1));
    let composer = take(composer_h);
    let composer_bottom_rule = show_rules.then(|| take(1));
    let status = take(status_h);
    let tasks =
        (footer_h > 0 && y < height).then(|| Rect::new(0, y, width, footer_h.min(height - y)));

    Layout {
        header,
        header_rule,
        transcript,
        waiting_prompts,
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
