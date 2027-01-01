use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use rust_i18n::t;

use crate::{
    theme::Theme,
    ui::{
        HitTarget, format_tokens,
        glyphs::{SKIP, spinner},
    },
};

const MARGINS: usize = 2;
const SIDE_GAP: usize = 2;
const SHORTEST_MODEL: usize = 8;
const DROPPED_FIRST: [Detail; 8] = [
    Detail::Rate,
    Detail::BriefKey,
    Detail::Cache,
    Detail::ContextTokens,
    Detail::Brief,
    Detail::Effort,
    Detail::BackgroundKey,
    Detail::Goal,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Rate,
    BriefKey,
    Cache,
    ContextTokens,
    Brief,
    Effort,
    BackgroundKey,
    Goal,
}

#[derive(Clone, Debug)]
pub struct StatusInfo {
    pub mode: String,
    pub model: String,
    pub effort: String,
    pub generation_rate: Option<f64>,
    pub running: bool,
    pub backgroundable_running: bool,
    pub stoppable: bool,
    pub elapsed_ms: Option<u64>,
    pub next_try_in_seconds: Option<u64>,
    pub waiting_for_user: bool,
    pub goal_turns: Option<(i64, i64)>,
    pub sandbox: Option<String>,
    pub brief_mode: bool,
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

struct Sides {
    left: Vec<Segment>,
    right: Vec<Segment>,
}

impl Sides {
    fn new(info: &StatusInfo, model_width: usize, shown: &[Detail], theme: &Theme) -> Self {
        Self {
            left: build_left_segments(info, model_width, shown, theme),
            right: build_right_segments(info, shown, theme),
        }
    }

    fn width(&self) -> usize {
        let (left, right) = (side_width(&self.left), side_width(&self.right));
        let gap = if left > 0 && right > 0 { SIDE_GAP } else { 0 };
        left + gap + right
    }
}

pub fn status_line_with_hits(info: &StatusInfo, width: usize, theme: &Theme) -> RenderedStatusLine {
    let room = width.saturating_sub(MARGINS);
    let model_width = short_model_alias(&info.model).width();
    let sides = (0..DROPPED_FIRST.len())
        .filter_map(|dropped| DROPPED_FIRST.get(dropped..))
        .map(|shown| Sides::new(info, model_width, shown, theme))
        .find(|sides| sides.width() <= room)
        .unwrap_or_else(|| shortened(info, model_width, room, theme));
    assemble_line(&sides.left, &sides.right, width, theme)
}

fn shortened(info: &StatusInfo, model_width: usize, room: usize, theme: &Theme) -> Sides {
    let with_model = |width| Sides::new(info, width, &[], theme);
    let excess = with_model(model_width).width().saturating_sub(room);
    let shorter = model_width.saturating_sub(excess);
    let mut sides = with_model(shorter.max(SHORTEST_MODEL.min(model_width)));
    if sides.width() > room {
        sides.right.clear();
    }
    while sides.width() > room && sides.left.len() > 1 {
        sides.left.pop();
    }
    sides
}

fn build_left_segments(
    info: &StatusInfo,
    model_width: usize,
    shown: &[Detail],
    theme: &Theme,
) -> Vec<Segment> {
    let mut segments = Vec::new();
    segments.push(Segment::targeted(
        info.mode.clone(),
        mode_style(&info.mode, theme),
        HitTarget::StatusMode,
    ));

    if let Some(sandbox) = &info.sandbox {
        segments.push(Segment::single(
            sandbox.clone(),
            Style::default().fg(theme.success),
        ));
    }

    let model_text = truncate_to(short_model_alias(&info.model), model_width);
    if !model_text.is_empty() {
        let model_color = if info.model == t!("app.no_model").as_ref() {
            theme.warning
        } else {
            theme.text
        };
        let mut spans = vec![(model_text, Style::default().fg(model_color))];
        let has_effort = !info.effort.is_empty() && info.effort != "off";
        if has_effort && shown.contains(&Detail::Effort) {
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

    segments.extend(activity_segments(info, shown, theme));

    if let Some((turn, max_turns)) = info.goal_turns
        && shown.contains(&Detail::Goal)
    {
        segments.push(Segment::single(
            t!("status.goal", turn = turn, max_turns = max_turns).to_string(),
            Style::default().fg(theme.accent),
        ));
    }

    if info.brief_mode && shown.contains(&Detail::Brief) {
        let mut spans = vec![(
            t!("status.brief").to_string(),
            Style::default().fg(theme.text_muted),
        )];
        if shown.contains(&Detail::BriefKey) {
            spans.push((
                format!(" {}", t!("status.brief_key")),
                Style::default().fg(theme.text_faint),
            ));
        }
        segments.push(Segment {
            spans,
            target: Some(HitTarget::StatusBrief),
        });
    }

    segments
}

fn activity_segments(info: &StatusInfo, shown: &[Detail], theme: &Theme) -> Vec<Segment> {
    if info.waiting_for_user {
        return vec![Segment::single(
            t!("status.waiting_for_user").to_string(),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )];
    }
    if !info.running {
        return Vec::new();
    }
    let frame = spinner(info.tick);
    let (activity, color) = match info.next_try_in_seconds {
        Some(seconds) => (
            t!("status.next_try", time = format_elapsed(seconds * 1000)),
            theme.warning,
        ),
        None => {
            let elapsed = info
                .elapsed_ms
                .map_or_default(|elapsed| format!(" {}", format_elapsed(elapsed)));
            (
                format!("{}{elapsed}", t!("status.running")).into(),
                theme.accent,
            )
        }
    };
    let mut segments = vec![Segment::single(
        format!("{frame} {activity}"),
        Style::default().fg(color).add_modifier(Modifier::BOLD),
    )];
    if info.backgroundable_running && shown.contains(&Detail::BackgroundKey) {
        segments.push(Segment::targeted(
            t!("status.ctrl_b_bg").to_string(),
            Style::default().fg(theme.text_muted),
            HitTarget::MainKey(crate::terminal::Key::Ctrl('b')),
        ));
    }
    if info.stoppable {
        segments.push(Segment::single(
            t!("status.esc_stop").to_string(),
            Style::default().fg(theme.text_muted),
        ));
    }
    segments
}

fn build_right_segments(info: &StatusInfo, shown: &[Detail], theme: &Theme) -> Vec<Segment> {
    let mut segments = Vec::new();

    if let Some(used) = info.ctx_used {
        match info.ctx_window.filter(|&window| window > 0) {
            Some(window) => {
                let pct = ((used as f64 / window as f64) * 100.0).round() as u64;
                let style = ctx_style(pct, theme);
                let text = if shown.contains(&Detail::ContextTokens) {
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

    if shown.contains(&Detail::Cache) {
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

    if info.running
        && shown.contains(&Detail::Rate)
        && let Some(rate) = info.generation_rate
    {
        segments.push(Segment::single(
            format!("{rate:.0} t/s"),
            Style::default().fg(theme.text_faint),
        ));
    }

    segments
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

pub(crate) fn mode_style(mode: &str, theme: &Theme) -> Style {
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
