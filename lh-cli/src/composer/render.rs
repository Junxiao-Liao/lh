//! Composer rendering: the prompt glyph, the editable buffer with a visible
//! cursor, and a queued-input marker. The cursor is reverse video so focus is
//! visible without relying on color alone.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::editor::Editor;
use crate::theme::Theme;

pub fn render_editor(editor: &Editor, _width: usize, theme: &Theme, focused: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let (cursor_line, cursor_offset) = editor.cursor();
    for (index, text) in editor.lines().iter().enumerate() {
        let prefix = if index == 0 { "> " } else { "  " };
        let mut spans = vec![Span::styled(
            prefix,
            Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
        )];
        let characters: Vec<char> = text.chars().collect();
        if focused && index == cursor_line {
            let before: String = characters[..cursor_offset.min(characters.len())].iter().collect();
            spans.push(Span::styled(before, Style::default().fg(theme.text)));
            let cursor_char = characters.get(cursor_offset).copied().unwrap_or(' ');
            spans.push(Span::styled(
                cursor_char.to_string(),
                Style::default().fg(theme.surface).bg(theme.text).add_modifier(Modifier::REVERSED),
            ));
            let after: String = characters[(cursor_offset + 1).min(characters.len())..].iter().collect();
            spans.push(Span::styled(after, Style::default().fg(theme.text)));
        } else {
            let body: String = characters.iter().collect();
            spans.push(Span::styled(body, Style::default().fg(theme.text)));
        }
        lines.push(Line::from(spans));
    }
    lines
}