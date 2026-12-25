use std::{future::pending, sync::mpsc, thread};

use tokio_util::sync::CancellationToken;

use crate::shutdown_signal::shutdown_requested;

pub fn cancel_on_interrupt() -> CancellationToken {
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
    let report_listening = async {
        let _ = listening.send(());
        pending::<()>().await;
    };
    tokio::select! {
        biased;
        () = shutdown_requested() => cancel.cancel(),
        () = report_listening => {}
    }
}
