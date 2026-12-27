use std::{io, time::Duration};

use crossterm::event;

use super::{Input, Key, decode};

const PAUSE_THAT_ENDS_A_KEY: Duration = Duration::from_millis(8);
const PAUSE_THAT_ENDS_A_PASTE: Duration = Duration::from_millis(30);
const KEYS_NOBODY_TYPES_TOGETHER: usize = 3;
const KEYS_THAT_CAN_ACT: [char; 2] = ['\n', '\t'];

pub fn read_inputs(mut deliver: impl FnMut(Input) -> bool) -> io::Result<()> {
    loop {
        let inputs = if cfg!(windows) {
            read_keys_that_arrive_together()?
        } else {
            decode(event::read()?).into_iter().collect()
        };
        if !inputs.into_iter().all(&mut deliver) {
            return Ok(());
        }
    }
}

fn read_keys_that_arrive_together() -> io::Result<Vec<Input>> {
    let mut keys = Vec::new();
    let mut text = String::new();
    loop {
        if let Some(input) = decode(event::read()?) {
            let Some(character) = typed_character(&input) else {
                let mut inputs = join_paste(keys, text);
                inputs.push(input);
                return Ok(inputs);
            };
            keys.push(input);
            text.push(character);
        }
        let pause = if keys.len() < KEYS_NOBODY_TYPES_TOGETHER {
            PAUSE_THAT_ENDS_A_KEY
        } else {
            PAUSE_THAT_ENDS_A_PASTE
        };
        if !event::poll(pause)? {
            return Ok(join_paste(keys, text));
        }
    }
}

fn typed_character(input: &Input) -> Option<char> {
    match input {
        Input::Key(Key::Char(character)) => Some(*character),
        Input::Key(Key::Enter) => Some('\n'),
        Input::Key(Key::Tab) => Some('\t'),
        _ => None,
    }
}

fn join_paste(keys: Vec<Input>, text: String) -> Vec<Input> {
    let several_lines_or_columns = text
        .trim_matches(KEYS_THAT_CAN_ACT)
        .contains(KEYS_THAT_CAN_ACT);
    if several_lines_or_columns {
        vec![Input::Paste(text)]
    } else {
        keys
    }
}
