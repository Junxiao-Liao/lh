use std::time::Duration;

use lh_core::api::cpu_profile::{CpuProfileOutcome, cpu_profile_outcome, start_cpu_profile};
use rust_i18n::t;
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    app::{AppState, EngineMessage, ToastKind},
    paths::short_path,
};

use super::{describe_saved, strings};

pub(crate) fn record(
    duration: Duration,
    state: &mut AppState,
    engine_tx: &UnboundedSender<EngineMessage>,
) {
    if let Err(error) = start_cpu_profile(duration) {
        state.set_toast(error.to_string(), ToastKind::Warning);
        return;
    }
    state.set_toast(
        t!(strings::RECORDING, seconds = duration.as_secs()),
        ToastKind::Info,
    );
    let engine_tx = engine_tx.clone();
    tokio::spawn(async move {
        if let Some(outcome) = cpu_profile_outcome().await {
            let _ = engine_tx.send(EngineMessage::CpuProfileFinished(outcome));
        }
    });
}

pub(crate) fn show_outcome(state: &mut AppState, outcome: CpuProfileOutcome) {
    match outcome {
        Ok(profile) => {
            let path = short_path(&profile.database, &state.workspace_root, &state.home);
            state.set_toast(describe_saved(&profile, &path), ToastKind::Success);
        }
        Err(error) => state.set_toast(error.to_string(), ToastKind::Error),
    }
}
