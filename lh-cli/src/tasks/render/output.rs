use lh_core::api::session::TaskState;
use ratatui::{
    style::{Color, Modifier, Style},
    text::Line,
};
use rust_i18n::t;

use super::status_color;
use crate::{
    tasks::{
        output::TaskOutput,
        strings::{EXIT_CODE, NO_OUTPUT, NO_OUTPUT_YET},
    },
    theme::Theme,
    transcript::wrap_line,
    ui::glyphs::SPINNER_FRAMES,
};

const COMMAND_PROMPT: &str = "$ ";

pub fn output_lines(task: &TaskOutput, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let is_running = task.summary.state.is_active();
    let strong = Style::default()
        .fg(theme.text_strong)
        .add_modifier(Modifier::BOLD);
    let label = task.summary.label.as_str();
    let title = (label != task.command).then_some(label).into_iter();
    let command = format!("{COMMAND_PROMPT}{}", task.command);
    let output = task.output.as_deref().filter(|text| !text.is_empty());
    let mut lines: Vec<Line<'static>> = title
        .flat_map(|title| styled_lines(title, strong, width))
        .chain(styled_lines(
            &command,
            Style::default().fg(theme.accent),
            width,
        ))
        .collect();
    lines.push(Line::default());
    lines.extend(match output {
        Some(text) => styled_lines(text, Style::default().fg(theme.text), width),
        None => {
            let nothing = t!(if is_running { NO_OUTPUT_YET } else { NO_OUTPUT });
            styled_lines(&nothing, Style::default().fg(theme.text_muted), width)
        }
    });
    lines
}

pub fn state_note(task: &TaskOutput, tick: u64, theme: &Theme) -> (String, Color) {
    let state = task.summary.state;
    let spinner = SPINNER_FRAMES
        .get(tick as usize / 2 % SPINNER_FRAMES.len())
        .filter(|_| state == TaskState::Running)
        .map(|spinner| (*spinner).to_owned());
    let exit_code = task
        .summary
        .exit_code
        .filter(|code| *code != 0)
        .map(|code| t!(EXIT_CODE, code = code).to_string());
    let duration = task
        .duration_ms(crate::engine::now_ms())
        .map(format_duration_ms);
    let state_and_exit_code = [Some(state.as_str().to_owned()), exit_code];
    let words: Vec<String> = state_and_exit_code
        .into_iter()
        .flatten()
        .chain(duration)
        .collect();
    let note = words.join(" · ");
    let text = spinner.map_or(note.clone(), |spinner| format!("{spinner} {note}"));
    (text, status_color(state, theme))
}

fn styled_lines(text: &str, style: Style, width: usize) -> Vec<Line<'static>> {
    text.lines()
        .flat_map(|line| wrap_line(line, width))
        .map(|line| Line::styled(line, style))
        .collect()
}

fn format_duration_ms(duration_ms: u64) -> String {
    let seconds = duration_ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    }
}
