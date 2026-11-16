//! The terminal mode boundary: raw mode, the alternate screen, bracketed
//! paste and focus reporting. The guard restores every mode on drop, including
//! on panic, so a crash never leaves the user's shell in raw mode.

use std::io::{self, Stdout, Write};

use crossterm::{
    event::{DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};

pub struct RawMode {
    stdout: Stdout,
}

impl RawMode {
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(
            stdout,
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableFocusChange
        ) {
            let _ = disable_raw_mode();
            return Err(error);
        }
        Ok(Self { stdout })
    }

    pub fn stdout(&mut self) -> &mut Stdout {
        &mut self.stdout
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = execute!(
            self.stdout,
            DisableFocusChange,
            DisableBracketedPaste,
            LeaveAlternateScreen
        );
        let _ = self.stdout.flush();
        let _ = disable_raw_mode();
    }
}