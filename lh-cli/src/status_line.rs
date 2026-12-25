use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use rust_i18n::t;

use crate::{
    theme::Theme,
    ui::{HitTarget, glyphs::SKIP},
};

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Clone, Debug)]
pub struct StatusInfo {
    pub mode: String,
    pub model: String,
    pub effort: String,
    pub generation_rate: Option<f64>,
    pub running: bool,
    pub backgroundable_running: bool,
    pub elapsed_ms: u64,
    pub waiting_for_user: bool,
    pub queued: usize,
    pub sandbox: Option<String>,
    pub scroll_offset: usize,
    pub brief_mode: bool,
    pub read_only: bool,
    pub tick: u64,
    pub ctx_used: Option<u64>,
    pub ctx_window: Option<u64>,
    pub cache_hit: Option<f64>,
    pub has_request: bool,
}

#[derive(Clone)]
struct Segment {
    spans: Vec<(String, Style)>,
    target: Option<HitTarget>,
}

pub struct RenderedStatusLine {
    pub line: Line<'static>,
    pub hits: Vec<(u16, u16, HitTarget)>,
}

impl Segment {
    fn single(text: impl Into<String>, style: Style) -> Self {
        Self {
            spans: vec![(text.into(), style)],
            target: None,
        }
    }

    fn targeted(text: impl Into<String>, style: Style, target: HitTarget) -> Self {
        Self {
            spans: vec![(text.into(), style)],
            target: Some(target),
        }
    }

    fn width(&self) -> usize {
        self.spans.iter().map(|(text, _)| text.width()).sum()
    }
}

pub fn status_line(info: &StatusInfo, width: usize, theme: &Theme) -> Line<'static> {
    status_line_with_hits(info, width, theme).line
}

pub fn status_line_with_hits(info: &StatusInfo, width: usize, theme: &Theme) -> RenderedStatusLine {
    if width == 0 {
        return RenderedStatusLine {
            line: Line::default(),
            hits: Vec::new(),
        };
    }

    let mut show_rate = info.running && info.generation_rate.is_some();
    let mut show_ctx_abs = true;
    let mut show_cache = info.cache_hit.is_some() || info.has_request;
    let mut show_effort = !info.effort.is_empty() && info.effort != "off";
    let mut show_bg_hint = info.running && info.backgroundable_running;

    let raw_model = short_model_alias(&info.model);
    let mut model_limit = usize::MAX;

    loop {
        let left = build_left_segments(
            info,
            raw_model,
            model_limit,
            show_effort,
            show_bg_hint,
            theme,
        );
        let right = build_right_segments(info, show_rate, show_ctx_abs, show_cache, theme);
        let needed = total_line_width(&left, &right);
        if needed <= width {
            return assemble_line(&left, &right, width, theme);
        }

        if show_rate {
            show_rate = false;
            continue;
        }
        if show_ctx_abs && info.ctx_used.is_some() && info.ctx_window.is_some_and(|w| w > 0) {
            show_ctx_abs = false;
            continue;
        }
        if show_cache {
            show_cache = false;
            continue;
        }
        if show_effort {
            show_effort = false;
            continue;
        }
        if show_bg_hint {
            show_bg_hint = false;
            continue;
        }

        let current_model_w = truncate_to(raw_model, model_limit).width();
        let excess = needed - width;
        if current_model_w > 2 {
            let next_limit = current_model_w.saturating_sub(excess).max(2);
            if next_limit < model_limit {
                model_limit = next_limit;
                continue;
            }
        }
        break;
    }

    let mut left = build_left_segments(info, raw_model, model_limit.min(8), false, false, theme);
    let mut right = build_right_segments(info, false, false, false, theme);
    while total_line_width(&left, &right) > width && !right.is_empty() {
        right.pop();
    }
    while total_line_width(&left, &right) > width && left.len() > 1 {
        left.pop();
    }
    assemble_line(&left, &right, width, theme)
}

fn build_left_segments(
    info: &StatusInfo,
    raw_model: &str,
    model_limit: usize,
    show_effort: bool,
    show_bg_hint: bool,
    theme: &Theme,
) -> Vec<Segment> {
    let mut segments = Vec::new();
    segments.push(Segment::targeted(
        info.mode.clone(),
        mode_style(&info.mode, theme),
        HitTarget::StatusMode,
    ));

    if info.read_only {
        segments.push(Segment::single(
            "read-only",
            Style::default().fg(theme.warning),
        ));
    }

    if let Some(sandbox) = &info.sandbox {
        segments.push(Segment::single(
            sandbox.clone(),
            Style::default().fg(theme.success),
        ));
    }

    let model_text = truncate_to(raw_model, model_limit);
    if !model_text.is_empty() {
        let mut spans = vec![(model_text, Style::default().fg(theme.text))];
        if show_effort {
            spans.push((
                format!(" {}", info.effort),
                Style::default().fg(theme.text_muted),
            ));
        }
        segments.push(Segment {
            spans,
            target: Some(HitTarget::StatusModel),
        });
    }

    if info.waiting_for_user {
        segments.push(Segment::single(
            t!("status.waiting_for_user").to_string(),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        ));
    } else if info.running {
        let frame = SPINNER
            .get((info.tick as usize) % SPINNER.len())
            .copied()
            .unwrap_or("⠋");
        segments.push(Segment::single(
            format!(
                "{frame} {} {}",
                t!("status.running"),
                format_elapsed(info.elapsed_ms)
            ),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
        if show_bg_hint {
            segments.push(Segment::targeted(
                t!("status.ctrl_b_bg").to_string(),
                Style::default().fg(theme.text_muted),
                HitTarget::MainKey(crate::terminal::Key::Ctrl('b')),
            ));
        }
        segments.push(Segment::single(
            t!("status.esc_stop").to_string(),
            Style::default().fg(theme.text_muted),
        ));
    }

    if info.queued > 0 {
        segments.push(Segment::single(
            format!("{} queued", info.queued),
            Style::default().fg(theme.warning),
        ));
    }

    if info.scroll_offset > 0 {
        segments.push(Segment::targeted(
            format!("↑ {} lines", info.scroll_offset),
            Style::default().fg(theme.accent),
            HitTarget::StatusScrollBottom,
        ));
    }

    if info.brief_mode {
        segments.push(Segment {
            spans: vec![
                (
                    t!("status.brief").to_string(),
                    Style::default().fg(theme.text_muted),
                ),
                (
                    format!(" {}", t!("status.brief_key")),
                    Style::default().fg(theme.text_faint),
                ),
            ],
            target: Some(HitTarget::StatusBrief),
        });
    }

    segments
}

fn build_right_segments(
    info: &StatusInfo,
    show_rate: bool,
    show_ctx_abs: bool,
    show_cache: bool,
    theme: &Theme,
) -> Vec<Segment> {
    let mut segments = Vec::new();

    if let Some(used) = info.ctx_used {
        match info.ctx_window.filter(|&window| window > 0) {
            Some(window) => {
                let pct = ((used as f64 / window as f64) * 100.0).round() as u64;
                let style = ctx_style(pct, theme);
                let text = if show_ctx_abs {
                    format!(
                        "ctx {pct}% {}/{}",
                        format_tokens(used),
                        format_tokens(window)
                    )
                } else {
                    format!("ctx {pct}%")
                };
                segments.push(Segment::targeted(text, style, HitTarget::StatusContext));
            }
            None => {
                segments.push(Segment::targeted(
                    format!("ctx {}", format_tokens(used)),
                    Style::default().fg(theme.text_muted),
                    HitTarget::StatusContext,
                ));
            }
        }
    }

    if show_cache {
        match info.cache_hit {
            Some(ratio) => {
                let pct = (ratio.clamp(0.0, 1.0) * 100.0).round() as u64;
                segments.push(Segment::single(
                    format!("cache {pct}%"),
                    Style::default().fg(theme.text_muted),
                ));
            }
            None if info.has_request => {
                segments.push(Segment::single(
                    format!("cache {SKIP}"),
                    Style::default().fg(theme.text_faint),
                ));
            }
            None => {}
        }
    }

    if show_rate && let Some(rate) = info.generation_rate {
        segments.push(Segment::single(
            format!("{rate:.0} t/s"),
            Style::default().fg(theme.text_faint),
        ));
    }

    segments
}

fn total_line_width(left: &[Segment], right: &[Segment]) -> usize {
    let lw = side_width(left);
    let rw = side_width(right);
    if lw > 0 && rw > 0 {
        lw + 2 + rw
    } else {
        lw + rw
    }
}

fn side_width(segments: &[Segment]) -> usize {
    if segments.is_empty() {
        return 0;
    }
    let inner: usize = segments.iter().map(Segment::width).sum();
    inner + segments.len().saturating_sub(1) * 3
}

fn assemble_line(
    left: &[Segment],
    right: &[Segment],
    width: usize,
    theme: &Theme,
) -> RenderedStatusLine {
    let mut spans = Vec::new();
    let mut hits = Vec::new();
    let mut used = 0usize;
    let right_w = side_width(right);
    let content_right = width.saturating_sub(1);
    if width > 2 {
        spans.push(Span::raw(" "));
        used = 1;
    }
    let left_budget = if right_w > 0 {
        content_right.saturating_sub(right_w + 2)
    } else {
        content_right
    };

    let left_limit = left_budget.max(used + 1).min(content_right.max(1));
    push_side(&mut spans, &mut hits, &mut used, left, left_limit, theme);

    if right_w > 0 && used + 2 + right_w <= content_right {
        let gap = content_right - used - right_w;
        spans.push(Span::raw(" ".repeat(gap)));
        used += gap;
        push_side(
            &mut spans,
            &mut hits,
            &mut used,
            right,
            content_right,
            theme,
        );
    }

    RenderedStatusLine {
        line: Line::from(spans),
        hits,
    }
}

fn push_side(
    spans: &mut Vec<Span<'static>>,
    hits: &mut Vec<(u16, u16, HitTarget)>,
    used: &mut usize,
    segments: &[Segment],
    limit: usize,
    theme: &Theme,
) {
    let sep_style = Style::default().fg(theme.text_faint);
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 {
            if *used + 3 > limit {
                break;
            }
            spans.push(Span::styled(" · ", sep_style));
            *used += 3;
        }
        let segment_start = *used;
        for (text, style) in &segment.spans {
            if *used >= limit {
                break;
            }
            let remaining = limit - *used;
            let fitted = truncate_to(text, remaining);
            *used += fitted.width();
            spans.push(Span::styled(fitted, *style));
        }
        if *used > segment_start
            && let Some(target) = &segment.target
        {
            hits.push((segment_start as u16, *used as u16, target.clone()));
        }
    }
}

fn short_model_alias(model: &str) -> &str {
    model.split_once('/').map_or(model, |(_, rest)| rest)
}

fn format_tokens(tokens: u64) -> String {
    if tokens >= 999_500 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 9_950 {
        format!("{}k", (tokens + 500) / 1000)
    } else if tokens >= 1_000 {
        let tenths = (tokens + 50) / 100;
        if tenths.is_multiple_of(10) {
            format!("{}k", tenths / 10)
        } else {
            format!("{:.1}k", tokens as f64 / 1000.0)
        }
    } else {
        tokens.to_string()
    }
}

fn ctx_style(pct: u64, theme: &Theme) -> Style {
    if pct >= 90 {
        Style::default()
            .fg(theme.error)
            .add_modifier(Modifier::BOLD)
    } else if pct >= 70 {
        Style::default().fg(theme.warning)
    } else {
        Style::default().fg(theme.text_muted)
    }
}

fn mode_style(mode: &str, theme: &Theme) -> Style {
    let color: Color = match mode {
        "yolo" => theme.error,
        "auto" | "more_auto" => theme.warning,
        "allow_edits" => theme.accent,
        _ => theme.text_muted,
    };
    let style = Style::default().fg(color);
    if matches!(mode, "yolo" | "auto" | "more_auto") {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

fn truncate_to(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(0);
        if used + cw > width.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}

fn format_elapsed(elapsed_ms: u64) -> String {
    let seconds = elapsed_ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    }
}
