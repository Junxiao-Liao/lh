use std::{
    io::{self, Stdout, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crossterm::{
    event::{
        DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
        EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags,
        PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};

pub struct RawMode {
    stdout: Stdout,
    alt_screen: bool,
    mouse_capture: Arc<AtomicBool>,
    keyboard_enhanced: bool,
}

impl RawMode {
    pub fn enter(alt_screen: bool) -> io::Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        let result = if alt_screen {
            execute!(
                stdout,
                EnterAlternateScreen,
                EnableBracketedPaste,
                EnableFocusChange,
                EnableMouseCapture
            )
        } else {
            execute!(stdout, EnableBracketedPaste, EnableFocusChange)
        };
        if let Err(error) = result {
            let _ = disable_raw_mode();
            return Err(error);
        }
        let keyboard_enhanced = execute!(
            stdout,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )
        .is_ok();
        super::crash_log::record_terminal_entered(alt_screen, keyboard_enhanced);
        Ok(Self {
            stdout,
            alt_screen,
            mouse_capture: Arc::new(AtomicBool::new(alt_screen)),
            keyboard_enhanced,
        })
    }

    pub fn mouse_capture_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.mouse_capture)
    }

    pub fn stdout(&mut self) -> &mut Stdout {
        &mut self.stdout
    }
}

pub fn set_mouse_capture(flag: &AtomicBool, enabled: bool) -> io::Result<()> {
    if flag.load(Ordering::Relaxed) == enabled {
        return Ok(());
    }
    let mut stdout = io::stdout();
    if enabled {
        execute!(stdout, EnableMouseCapture)?;
    } else {
        execute!(stdout, DisableMouseCapture)?;
    }
    stdout.flush()?;
    flag.store(enabled, Ordering::Relaxed);
    super::crash_log::record_mouse_capture(enabled);
    Ok(())
}

impl Drop for RawMode {
    fn drop(&mut self) {
        if self.keyboard_enhanced {
            let _ = execute!(self.stdout, PopKeyboardEnhancementFlags);
        }
        if self.mouse_capture.load(Ordering::Relaxed) {
            let _ = execute!(self.stdout, DisableMouseCapture);
        }
        let _ = execute!(self.stdout, DisableFocusChange, DisableBracketedPaste);
        if self.alt_screen {
            let _ = execute!(self.stdout, LeaveAlternateScreen);
        }
        let _ = self.stdout.flush();
        let _ = disable_raw_mode();
        super::crash_log::record_terminal_closed();
    }
}
