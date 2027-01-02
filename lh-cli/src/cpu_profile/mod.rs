mod command;
mod seconds;
mod strings;

pub(crate) use command::{record, show_outcome};
pub use seconds::parse_seconds;

use lh_core::api::cpu_profile::SavedCpuProfile;
use rust_i18n::t;

pub fn describe_saved(profile: &SavedCpuProfile, shown_path: &str) -> String {
    t!(
        strings::SAVED,
        id = profile.id,
        samples = profile.samples,
        path = shown_path
    )
    .to_string()
}
