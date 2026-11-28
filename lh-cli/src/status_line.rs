use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use crate::theme::Theme;

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Clone, Debug)]
pub struct StatusInfo {
    pub mode: String,
    pub model: String,
    pub effort: String,
    pub generation_rate: Option<f64>,
    pub running: bool,
    pub elapsed_ms: u64,
    pub queued: usize,
    pub sandbox: Option<String>,
    pub scroll_offset: usize,
    pub brief_mode: bool,
    pub copy_mode: bool,
    pub read_only: bool,
    pub tick: u64,
}

struct Segment {
    priority: u8,
    text: String,
    style: Style,
}

pub fn status_line(info: &StatusInfo, width: usize, theme: &Theme) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let mut segments: Vec<Segment> = Vec::new();

    if info.copy_mode {
        segments.push(Segment {
            priority: 0,
            text: "COPY MODE (ctrl+s)".to_owned(),
            style: Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        });
    }

    segments.push(Segment {
        priority: 0,
        text: info.mode.clone(),
        style: mode_style(&info.mode, theme),
    });

    if info.read_only {
        segments.push(Segment {
            priority: 0,
            text: "read-only".to_owned(),
            style: Style::default().fg(theme.warning),
        });
    }

    if let Some(sandbox) = &info.sandbox {
        segments.push(Segment {
            priority: 1,
            text: sandbox.clone(),
            style: Style::default().fg(theme.success),
        });
    }

    if info.running {
        let frame = SPINNER[(info.tick as usize) % SPINNER.len()];
        segments.push(Segment {
            priority: 0,
            text: format!("{frame} {}", format_elapsed(info.elapsed_ms)),
            style: Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        });
    }

    if info.queued > 0 {
        segments.push(Segment {
            priority: 0,
            text: format!("{} queued", info.queued),
            style: Style::default().fg(theme.warning),
        });
    }

    if info.scroll_offset > 0 {
        segments.push(Segment {
            priority: 1,
            text: format!("↑ {} lines", info.scroll_offset),
            style: Style::default().fg(theme.accent),
        });
    }

    segments.push(Segment {
        priority: 2,
        text: info.model.clone(),
        style: Style::default().fg(theme.text),
    });

    if !info.effort.is_empty() {
        segments.push(Segment {
            priority: 3,
            text: format!("effort:{}", info.effort),
            style: Style::default().fg(theme.text_muted),
        });
    }

    if info.brief_mode {
        segments.push(Segment {
            priority: 3,
            text: "brief (ctrl+o)".to_owned(),
            style: Style::default().fg(theme.text_muted),
        });
    }

    if let Some(rate) = info.generation_rate {
        segments.push(Segment {
            priority: 4,
            text: format!("{rate:.0} tok/s"),
            style: Style::default().fg(theme.text_faint),
        });
    }

    segments.push(Segment {
        priority: 5,
        text: "shift+tab mode · ctrl+o full/brief · f1 help".to_owned(),
        style: Style::default().fg(theme.text_faint),
    });

    let mut kept: Vec<&Segment> = segments.iter().collect();
    while joined_width(&kept) > width && kept.len() > 1 {
        let drop_index = kept
            .iter()
            .enumerate()
            .rev()
            .max_by_key(|(_, seg)| seg.priority)
            .map(|(index, _)| index);
        if let Some(index) = drop_index {
            kept.remove(index);
        } else {
            break;
        }
    }

    let mut spans = Vec::new();
    let mut used = 0usize;
    for (index, segment) in kept.iter().enumerate() {
        if index > 0 {
            if used + 3 > width {
                break;
            }
            spans.push(Span::styled(" · ", Style::default().fg(theme.text_faint)));
            used += 3;
        }
        let remaining = width.saturating_sub(used);
        let text = truncate_to(&segment.text, remaining);
        used += text.width();
        spans.push(Span::styled(text, segment.style));
    }
    Line::from(spans)
}

fn mode_style(mode: &str, theme: &Theme) -> Style {
    let color: Color = match mode {
        "yolo" => theme.error,
        "auto" | "more_auto" => theme.warning,
        "allow_edits" => theme.accent,
        _ => theme.text_muted,
    };
    let style = Style::default().fg(color);
    if mode == "yolo" || mode == "auto" {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

fn joined_width(segments: &[&Segment]) -> usize {
    let text_width: usize = segments.iter().map(|seg| seg.text.width()).sum();
    let separators = segments.len().saturating_sub(1) * 3;
    text_width + separators
}

fn truncate_to(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw > width.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += cw;
    }
    if width > 0 {
        out.push('…');
    }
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
