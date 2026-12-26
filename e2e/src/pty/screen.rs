use std::time::Duration;

use base64::Engine as _;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::harness::Pty;

pub fn strip_ansi(text: &str) -> String {
    strip_ansi_escapes::strip_str(text).replace('\r', "")
}

pub fn visible(text: &str) -> String {
    strip_ansi(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

pub fn compact_screen(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_whitespace() && !('\u{2500}'..='\u{257f}').contains(ch))
        .collect()
}

pub fn status_line(screen: &str) -> &str {
    screen
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
}

pub fn text_position(screen: &str, needle: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        line.find(needle)
            .map(|byte| (columns_of(&line[..byte]) + 1, row + 1))
    })
}

fn columns_of(text: &str) -> usize {
    if cfg!(windows) {
        text.chars()
            .map(|character| UnicodeWidthChar::width(character).unwrap_or(0).max(1))
            .sum()
    } else {
        UnicodeWidthStr::width(text)
    }
}

pub fn system_path(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

pub fn focused_pane_column(screen: &str) -> Option<usize> {
    text_position(screen, "┏").map(|(column, _)| column)
}

pub fn line_containing<'a>(screen: &'a str, needle: &str) -> Option<&'a str> {
    screen.lines().find(|line| line.contains(needle))
}

pub fn thumb_position(screen: &str) -> Option<(usize, usize)> {
    screen.lines().enumerate().find_map(|(row, line)| {
        let positions = line
            .chars()
            .enumerate()
            .filter_map(|(column, character)| (character == '┃' && column > 1).then_some(column))
            .collect::<Vec<_>>();
        let beside_a_frame = positions
            .windows(2)
            .find(|pair| pair[1] == pair[0] + 1)
            .map(|pair| pair[0]);
        let without_a_frame = (!line.starts_with('┃') && line.trim_end().ends_with('┃'))
            .then(|| positions.last().copied())
            .flatten();
        beside_a_frame
            .or(without_a_frame)
            .map(|column| (column + 1, row + 1))
    })
}

pub fn mouse_click(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<0;{x};{y}M"))
        .unwrap_or_else(|error| panic!("mouse press failed: {error}"));
    pty.write(&format!("\x1b[<0;{x};{y}m"))
        .unwrap_or_else(|error| panic!("mouse release failed: {error}"));
}

pub fn mouse_move(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<35;{x};{y}M"))
        .unwrap_or_else(|error| panic!("mouse move failed: {error}"));
}

pub fn mouse_wheel_up(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<64;{x};{y}M"))
        .unwrap_or_else(|error| panic!("mouse wheel up failed: {error}"));
}

pub fn mouse_wheel_down(pty: &mut Pty, x: usize, y: usize) {
    pty.write(&format!("\x1b[<65;{x};{y}M"))
        .unwrap_or_else(|error| panic!("mouse wheel down failed: {error}"));
}

pub fn mouse_drag(pty: &mut Pty, from_x: usize, from_y: usize, to_x: usize, to_y: usize) {
    pty.write(&format!("\x1b[<0;{from_x};{from_y}M"))
        .unwrap_or_else(|error| panic!("mouse drag start failed: {error}"));
    pty.write(&format!("\x1b[<32;{to_x};{to_y}M"))
        .unwrap_or_else(|error| panic!("mouse drag move failed: {error}"));
    pty.write(&format!("\x1b[<0;{to_x};{to_y}m"))
        .unwrap_or_else(|error| panic!("mouse drag end failed: {error}"));
}

pub fn take_copied_text(pty: &mut Pty) -> String {
    let payloads = pty.wait_for_osc52_payloads(Duration::from_secs(3));
    assert!(!payloads.is_empty(), "mouse copy emits an OSC52 payload");
    let encoded = payloads
        .last()
        .unwrap_or_else(|| panic!("OSC52 payload list was empty"));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap_or_else(|error| panic!("invalid OSC52 base64 payload {encoded:?}: {error}"));
    String::from_utf8(bytes)
        .unwrap_or_else(|error| panic!("OSC52 payload is not valid UTF-8: {error}"))
}

pub fn copy_visible_target(pty: &mut Pty, target: &str) -> String {
    let screen = pty.screen_text();
    let (start_x, row) = text_position(&screen, target)
        .unwrap_or_else(|| panic!("target {target:?} visible: {screen:?}"));
    let end_x = start_x + UnicodeWidthStr::width(target);
    let _ = pty.take_osc52_payloads();
    mouse_drag(pty, start_x, row, end_x, row);
    take_copied_text(pty)
}
