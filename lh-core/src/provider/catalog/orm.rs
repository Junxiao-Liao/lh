use toasty::Model;
use toasty::schema::Model as _;

use crate::{provider::ThinkingStyle, store::TimestampMs};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ThinkingStyleRow {
    #[column(variant = "effort")]
    Effort,
    #[column(variant = "budget")]
    Budget,
}

impl From<ThinkingStyle> for ThinkingStyleRow {
    fn from(style: ThinkingStyle) -> Self {
        match style {
            ThinkingStyle::Effort => Self::Effort,
            ThinkingStyle::Budget => Self::Budget,
        }
    }
}

impl From<ThinkingStyleRow> for ThinkingStyle {
    fn from(row: ThinkingStyleRow) -> Self {
        match row {
            ThinkingStyleRow::Effort => Self::Effort,
            ThinkingStyleRow::Budget => Self::Budget,
        }
    }
}

#[derive(Debug, Model)]
#[table = "model_catalog"]
pub(super) struct ModelCatalogRow {
    #[key]
    pub(super) provider_id: String,
    pub(super) fetched_at_ms: TimestampMs,
    pub(super) source_url: String,
}

#[derive(Debug, Model)]
#[table = "model_entry"]
pub(super) struct ModelEntryRow {
    #[key]
    pub(super) provider_id: String,
    #[key]
    pub(super) model_id: String,
    pub(super) display_name: Option<String>,
    pub(super) context_window: Option<i64>,
    pub(super) output_limit: Option<i64>,
    pub(super) thinking_style: Option<ThinkingStyleRow>,
    pub(super) input_image: Option<bool>,
    pub(super) format: Option<String>,
}

#[derive(Debug, Model)]
#[table = "model_thinking_level"]
pub(super) struct ModelThinkingLevelRow {
    #[key]
    pub(super) provider_id: String,
    #[key]
    pub(super) model_id: String,
    #[key]
    pub(super) position: i64,
    pub(super) level: String,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ModelCatalogRow::register(set);
    ModelEntryRow::register(set);
    ModelThinkingLevelRow::register(set);
}
