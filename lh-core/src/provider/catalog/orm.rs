use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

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
    pub(super) thinking_style: Option<String>,
    pub(super) thinking_levels: String,
    pub(super) input_image: Option<bool>,
    pub(super) format: Option<String>,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ModelCatalogRow::register(set);
    ModelEntryRow::register(set);
}
