use crate::store::TimestampMs;

use super::{error::SessionError, store::Session};

pub(crate) const TITLE_LIMIT: usize = 100;

pub(super) fn derived_title(text: &str) -> String {
    text.chars().take(TITLE_LIMIT).collect()
}

pub(crate) async fn ensure_title(
    session: &Session,
    first_user_text: Option<&str>,
    now: TimestampMs,
) -> Result<(), SessionError> {
    if session.metadata().await?.title.is_some() {
        return Ok(());
    }
    if let Some(text) = first_user_text {
        session.set_title(&derived_title(text), now).await?;
    }
    Ok(())
}
