use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use agent_client_protocol::{Error, Result};
use lh_core::api::{session::SessionListing, tools::ApprovalMode};

use crate::acp::{
    capabilities::{CONFIG_MODE_ID, CONFIG_MODEL_ID, CONFIG_THOUGHT_LEVEL_ID},
    runtime::{AcpHost, AcpSession, OpenedSession, SettingChanges},
    strings,
};

pub(crate) async fn list_sessions_with_cwd(
    host: &AcpHost,
    has_cursor: bool,
    cwd: Option<&Path>,
) -> Result<(PathBuf, Vec<SessionListing>)> {
    if has_cursor {
        return Err(
            Error::invalid_params().data(rust_i18n::t!(strings::ERROR_LIST_CURSOR).to_string())
        );
    }
    let listings = host.list_sessions(cwd).await?;
    let resolved_cwd = cwd.map_or_else(
        || std::env::current_dir().unwrap_or_default(),
        Path::to_path_buf,
    );
    Ok((resolved_cwd, listings))
}

pub(crate) fn listing_title(listing: &SessionListing) -> Option<String> {
    listing
        .problem
        .map(crate::sessions::unreadable_title)
        .or_else(|| listing.title.clone())
}

pub(crate) async fn apply_config_option(
    session: &Arc<AcpSession>,
    config_id: &str,
    value: &str,
) -> Result<Option<ApprovalMode>> {
    match config_id {
        CONFIG_MODE_ID => session.set_mode_id(value).await.map(Some),
        CONFIG_MODEL_ID => session.set_model_id(value).await.map(|()| None),
        CONFIG_THOUGHT_LEVEL_ID => session.set_thought_level_id(value).await.map(|()| None),
        other => Err(Error::invalid_params()
            .data(rust_i18n::t!(strings::ERROR_UNKNOWN_CONFIG_OPTION, option = other).to_string())),
    }
}

pub(crate) async fn open_new_session(
    host: &AcpHost,
    cwd: &Path,
    elicitation_supported: bool,
    changes: SettingChanges,
) -> Result<OpenedSession> {
    Box::pin(host.create_session(cwd, elicitation_supported, changes)).await
}

pub(crate) async fn open_existing_session(
    host: &AcpHost,
    session_id: &str,
    cwd: &Path,
    elicitation_supported: bool,
    changes: SettingChanges,
) -> Result<OpenedSession> {
    Box::pin(host.attach_existing_session(session_id, cwd, elicitation_supported, changes)).await
}

pub(crate) async fn open_forked_session(
    host: &AcpHost,
    session_id: &str,
    cwd: &Path,
    elicitation_supported: bool,
    changes: SettingChanges,
) -> Result<OpenedSession> {
    Box::pin(host.fork_session(session_id, cwd, elicitation_supported, changes)).await
}
