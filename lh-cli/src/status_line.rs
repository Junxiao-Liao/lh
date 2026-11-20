//! The status line: mode, model, generation rate and queued input, composed
//! with a fixed truncation order. At narrow widths the generation rate drops
//! first, then the model; the mode and queued marker survive.

use ratatui::{
    style::Style,
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use crate::theme::Theme;

#[derive(Clone, Debug)]
pub struct StatusInfo {
    pub mode: String,
    pub model: String,
    pub generation_rate: Option<f64>,
    pub running: bool,
    pub elapsed_ms: u64,
    pub queued: usize,
    pub sandbox: Option<String>,
}

pub fn status_line(info: &StatusInfo, width: usize, theme: &Theme) -> Line<'static> {
    let mut segments: Vec<(u8, String)> = Vec::new();
    segments.push((0, info.mode.clone()));
    if let Some(sandbox) = &info.sandbox {
        segments.push((0, sandbox.clone()));
    }
    if info.running {
        segments.push((1, format!("running · {}", format_elapsed(info.elapsed_ms))));
    }
    if info.queued > 0 {
        segments.push((0, format!("{} queued", info.queued)));
    }
    segments.push((3, info.model.clone()));
    if let Some(rate) = info.generation_rate {
        segments.push((2, format!("{rate:.0} tok/s")));
    }

    let mut kept: Vec<&(u8, String)> = segments.iter().collect();
    while joined_width(&kept) > width && kept.len() > 1 {
        let drop_index = kept
            .iter()
            .enumerate()
            .max_by_key(|(_, (priority, _))| *priority)
            .map(|(index, _)| index);
        if let Some(index) = drop_index {
            kept.remove(index);
        } else {
            break;
        }
    }

    let mut spans = Vec::new();
    for (index, (_, text)) in kept.iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" · ", Style::default().fg(theme.text_faint)));
        }
        spans.push(Span::styled(text.clone(), Style::default().fg(theme.text_muted)));
    }
    Line::from(spans)
}

fn joined_width(segments: &[&(u8, String)]) -> usize {
    let text_width: usize = segments.iter().map(|(_, text)| text.width()).sum();
    let separators = segments.len().saturating_sub(1) * 3;
    text_width + separators
}

fn format_elapsed(elapsed_ms: u64) -> String {
    let seconds = elapsed_ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    }
}