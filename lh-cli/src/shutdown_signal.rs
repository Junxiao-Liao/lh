use std::io;

pub(crate) async fn shutdown_requested() {
    if receive_shutdown_signal().await.is_err() {
        std::future::pending::<()>().await;
    }
}

#[cfg(unix)]
async fn receive_shutdown_signal() -> io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
        result = receive_terminal_hangup() => result?,
    }
    Ok(())
}

#[cfg(unix)]
async fn receive_terminal_hangup() -> io::Result<()> {
    use tokio::signal::unix::{SignalKind, signal};

    if attached_to_terminal() {
        signal(SignalKind::hangup())?.recv().await;
        return Ok(());
    }
    std::future::pending().await
}

#[cfg(unix)]
fn attached_to_terminal() -> bool {
    use std::io::IsTerminal;

    io::stdin().is_terminal() || io::stdout().is_terminal() || io::stderr().is_terminal()
}

#[cfg(windows)]
async fn receive_shutdown_signal() -> io::Result<()> {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_shutdown};

    let mut interrupt = ctrl_c()?;
    let mut interrupt_group = ctrl_break()?;
    let mut console_closed = ctrl_close()?;
    let mut system_shutdown = ctrl_shutdown()?;
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = interrupt_group.recv() => {}
        _ = console_closed.recv() => {}
        _ = system_shutdown.recv() => {}
    }
    Ok(())
}
