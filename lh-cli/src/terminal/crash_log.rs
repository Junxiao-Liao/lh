use std::{
    backtrace::Backtrace,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use crossterm::{
    cursor::Show,
    event::{
        DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, PopKeyboardEnhancementFlags,
    },
    execute,
    terminal::{LeaveAlternateScreen, disable_raw_mode},
};

const MAX_CRASH_LOG_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct CrashContext {
    in_raw_mode: bool,
    in_alt_screen: bool,
    mouse_captured: bool,
    focus_change: bool,
    bracketed_paste: bool,
    keyboard_enhanced: bool,
    session_directory: Option<PathBuf>,
}

static CRASH_CONTEXT: OnceLock<Arc<Mutex<CrashContext>>> = OnceLock::new();

pub(crate) fn crash_context() -> Arc<Mutex<CrashContext>> {
    CRASH_CONTEXT
        .get_or_init(|| Arc::new(Mutex::new(CrashContext::default())))
        .clone()
}

fn lock_context(context: &Arc<Mutex<CrashContext>>) -> MutexGuard<'_, CrashContext> {
    match context.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn install_panic_hook() {
    let context = crash_context();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal(&context);
        let message = panic_message(info);
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| rust_i18n::t!("cli.crash_unknown_location").to_string());
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let thread = std::thread::current();
        let entry = serde_json::json!({
            "timestamp_ms": timestamp_ms,
            "version": env!("CARGO_PKG_VERSION"),
            "thread": thread.name().unwrap_or("unnamed"),
            "message": message,
            "location": location,
            "backtrace": Backtrace::force_capture().to_string(),
        });
        let paths = write_crash_logs(&context, &entry.to_string());
        eprintln!(
            "{}",
            rust_i18n::t!(
                "cli.crash_panicked",
                message = message.as_str(),
                location = location.as_str()
            )
        );
        if paths.is_empty() {
            eprintln!("{}", rust_i18n::t!("cli.crash_log_write_failed"));
        } else {
            let joined = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!(
                "{}",
                rust_i18n::t!("cli.crash_log_written", paths = joined.as_str())
            );
        }
    }));
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    if let Some(message) = info.payload().downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = info.payload().downcast_ref::<String>() {
        message.clone()
    } else {
        rust_i18n::t!("cli.crash_unknown_panic").to_string()
    }
}

fn restore_terminal(context: &Arc<Mutex<CrashContext>>) {
    let state = {
        let guard = lock_context(context);
        (
            guard.in_raw_mode,
            guard.in_alt_screen,
            guard.mouse_captured,
            guard.focus_change,
            guard.bracketed_paste,
            guard.keyboard_enhanced,
        )
    };
    if !state.0 && !state.1 && !state.2 && !state.3 && !state.4 && !state.5 {
        return;
    }
    let mut stdout = io::stdout();
    if state.5 {
        let _ = execute!(stdout, PopKeyboardEnhancementFlags);
    }
    if state.2 {
        let _ = execute!(stdout, DisableMouseCapture);
    }
    if state.3 || state.4 {
        let _ = execute!(stdout, DisableFocusChange, DisableBracketedPaste);
    }
    if state.1 {
        let _ = execute!(stdout, LeaveAlternateScreen);
    }
    let _ = execute!(stdout, Show);
    if state.0 {
        let _ = disable_raw_mode();
    }
    let _ = stdout.flush();
    let mut guard = lock_context(context);
    guard.in_raw_mode = false;
    guard.in_alt_screen = false;
    guard.mouse_captured = false;
    guard.focus_change = false;
    guard.bracketed_paste = false;
    guard.keyboard_enhanced = false;
}

pub(crate) fn record_terminal_entered(alt_screen: bool, keyboard_enhanced: bool) {
    let context = crash_context();
    let mut guard = lock_context(&context);
    guard.in_raw_mode = true;
    guard.in_alt_screen = alt_screen;
    guard.mouse_captured = alt_screen;
    guard.focus_change = true;
    guard.bracketed_paste = true;
    guard.keyboard_enhanced = keyboard_enhanced;
}

pub(crate) fn record_terminal_closed() {
    let context = crash_context();
    let mut guard = lock_context(&context);
    guard.in_raw_mode = false;
    guard.in_alt_screen = false;
    guard.mouse_captured = false;
    guard.focus_change = false;
    guard.bracketed_paste = false;
    guard.keyboard_enhanced = false;
}

pub(crate) fn set_crash_session_directory(path: Option<PathBuf>) {
    let context = crash_context();
    lock_context(&context).session_directory = path;
}

fn write_crash_logs(context: &Arc<Mutex<CrashContext>>, line: &str) -> Vec<PathBuf> {
    let session_directory = lock_context(context).session_directory.clone();
    let mut written = Vec::new();
    let global = crate::paths::home()
        .join(".local")
        .join("share")
        .join("lh")
        .join("logs")
        .join("crash.log");
    if append_crash_log(&global, line).is_ok() {
        written.push(global);
    }
    if let Some(directory) = session_directory {
        let session_log = directory.join("crash.log");
        if append_crash_log(&session_log, line).is_ok() {
            written.push(session_log);
        }
    }
    written
}

fn append_crash_log(path: &Path, line: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        prepare_log_directory(parent)?;
    }
    rotate_if_needed(path, line.len() as u64 + 1)?;
    let mut file = open_crash_log(path)?;
    writeln!(file, "{line}")
}

fn rotate_if_needed(path: &Path, incoming_bytes: u64) -> io::Result<()> {
    let current = fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if current == 0 || current.saturating_add(incoming_bytes) <= MAX_CRASH_LOG_BYTES {
        return Ok(());
    }
    let Some(file_name) = path.file_name() else {
        return Ok(());
    };
    let backup_name = format!("{}.1", file_name.to_string_lossy());
    let backup = path.with_file_name(backup_name);
    if backup.exists() {
        let _ = fs::remove_file(&backup);
    }
    fs::rename(path, backup)
}

#[cfg(unix)]
fn prepare_log_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn prepare_log_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(unix)]
fn open_crash_log(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(not(unix))]
fn open_crash_log(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}
