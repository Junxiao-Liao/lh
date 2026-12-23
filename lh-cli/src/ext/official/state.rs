use std::{collections::BTreeMap, fs, path::Path};

use serde::{Deserialize, Serialize};

use crate::ext::official_catalog::LEGACY_SEEDED_EXTENSIONS;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct OfficialState {
    #[serde(default)]
    pub(super) synced_version: Option<String>,
    pub(super) extensions: BTreeMap<String, OfficialExtensionRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct OfficialExtensionRecord {
    pub(super) version: String,
    pub(super) content_hash: Option<String>,
}

pub(super) fn set_record(
    state: &mut OfficialState,
    name: &str,
    version: &str,
    content_hash: Option<String>,
    dirty: &mut bool,
) {
    let desired = OfficialExtensionRecord {
        version: version.to_owned(),
        content_hash,
    };
    if state.extensions.get(name) != Some(&desired) {
        state.extensions.insert(name.to_owned(), desired);
        *dirty = true;
    }
}

pub(super) fn read_official_state(sentinel: &Path) -> (OfficialState, bool, bool) {
    let Ok(content) = fs::read_to_string(sentinel) else {
        return (OfficialState::default(), false, false);
    };
    let trimmed = content.trim();
    if trimmed.starts_with('{') {
        if let Ok(state) = serde_json::from_str::<OfficialState>(trimmed) {
            return (state, false, true);
        }
        return (OfficialState::default(), true, true);
    }
    let mut state = OfficialState::default();
    for line in content.lines() {
        let line_trimmed = line.trim();
        if line_trimmed.is_empty() {
            continue;
        }
        if line_trimmed == "1" {
            for name in LEGACY_SEEDED_EXTENSIONS {
                state.extensions.insert(
                    (*name).to_owned(),
                    OfficialExtensionRecord {
                        version: String::new(),
                        content_hash: None,
                    },
                );
            }
        } else {
            state.extensions.insert(
                line_trimmed.to_owned(),
                OfficialExtensionRecord {
                    version: String::new(),
                    content_hash: None,
                },
            );
        }
    }
    (state, true, true)
}

pub(super) fn write_official_state(
    data_dir: &Path,
    sentinel: &Path,
    state: &OfficialState,
) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let mut json = serde_json::to_string_pretty(state).map_err(|error| error.to_string())?;
    json.push('\n');
    let temp = data_dir.join(format!(".official-extensions.{}.tmp", std::process::id()));
    fs::write(&temp, json).map_err(|error| error.to_string())?;
    if let Err(first_error) = fs::rename(&temp, sentinel) {
        if sentinel.exists()
            && fs::remove_file(sentinel).is_ok()
            && fs::rename(&temp, sentinel).is_ok()
        {
            return Ok(());
        }
        let _ = fs::remove_file(&temp);
        return Err(first_error.to_string());
    }
    Ok(())
}
