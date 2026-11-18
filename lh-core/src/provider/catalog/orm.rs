use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

/// The cached catalog for one provider: when it was fetched and from where.
/// Regenerable — a schema mismatch drops and refetches rather than migrating.
#[derive(Debug, Model)]
#[table = "model_catalog"]
pub(super) struct ModelCatalogRow {
    #[key]
    pub(super) provider_id: String,
    pub(super) fetched_at_ms: TimestampMs,
    pub(super) source_url: String,
}

/// One cached model entry. Thinking levels are an ordered opaque list stored as
/// JSON; the style names how a format applies them.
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
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ModelCatalogRow::register(set);
    ModelEntryRow::register(set);
}
