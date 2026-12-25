use std::{future::ready, pin::pin, sync::mpsc, thread};

use tokio_util::sync::CancellationToken;

pub fn cancel_on_ctrl_c() -> CancellationToken {
    let cancel = CancellationToken::new();
    let watched = cancel.clone();
    let (listening, wait_until_listening) = mpsc::channel();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(runtime) = runtime {
            runtime.block_on(cancel_when_interrupted(&watched, listening));
        }
    });
    let _ = wait_until_listening.recv();
    cancel
}

async fn cancel_when_interrupted(cancel: &CancellationToken, listening: mpsc::Sender<()>) {
    let mut interrupt = pin!(tokio::signal::ctrl_c());
    let early = tokio::select! {
        biased;
        result = &mut interrupt => Some(result),
        () = ready(()) => None,
    };
    let _ = listening.send(());
    let interrupted = match early {
        Some(result) => result,
        None => interrupt.await,
    };
    if interrupted.is_ok() {
        cancel.cancel();
    }
}
