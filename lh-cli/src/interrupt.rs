use std::{future::pending, sync::mpsc, thread};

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
    let report_listening = async {
        let _ = listening.send(());
        pending::<()>().await;
    };
    tokio::select! {
        biased;
        interrupted = tokio::signal::ctrl_c() => {
            if interrupted.is_ok() {
                cancel.cancel();
            }
        }
        () = report_listening => {}
    }
}
