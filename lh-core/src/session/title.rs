use crate::{entry_tree::title_of_prompt, store::TimestampMs};

use rust_i18n::t;

use super::{error::SessionError, store::Session, strings::COPIED_TITLE};

pub(super) fn copied_title(title: &str) -> String {
    let mark = t!(COPIED_TITLE, title = "");
    if title.starts_with(mark.as_ref()) {
        title.to_owned()
    } else {
        t!(COPIED_TITLE, title = title).to_string()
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
        session.set_title(&title_of_prompt(text), now).await?;
    }
    Ok(())
}
