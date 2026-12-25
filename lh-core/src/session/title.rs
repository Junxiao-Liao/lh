use crate::store::TimestampMs;

use rust_i18n::t;

use super::{error::SessionError, store::Session, strings::COPIED_TITLE};

pub(crate) const TITLE_LIMIT: usize = 100;

pub(super) fn derived_title(text: &str) -> String {
    text.chars().take(TITLE_LIMIT).collect()
}

pub(super) fn copied_title(title: &str) -> String {
    let mark = t!(COPIED_TITLE, title = "");
    if title.starts_with(mark.as_ref()) {
        title.to_owned()
    } else {
        derived_title(&t!(COPIED_TITLE, title = title))
    }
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
