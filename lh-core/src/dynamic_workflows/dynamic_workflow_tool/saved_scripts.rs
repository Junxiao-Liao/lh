use std::{path::PathBuf, sync::Arc};

use rust_i18n::t;
use serde_json::Value as Json;

use crate::{
    dynamic_workflows::{
        discovery::{DynamicWorkflowFile, discover, read_description, read_source},
        script::DynamicWorkflowOrigin,
        strings::{NO_SAVED_SCRIPTS, NOT_TRUSTED, SAVED_SCRIPT_NOT_FOUND},
        trust::ensure_trusted,
    },
    extensions::{TrustDecider, manifest::TrustStore},
    prompts::{prompt_text, render_template},
    store::TimestampMs,
};

const DESCRIBED_SCRIPTS: &str =
    include_str!("../../../prompts/dynamic_workflow/described_scripts.md");

pub(crate) struct SavedScripts {
    pub(crate) workspace_root: PathBuf,
    pub(crate) home: Option<PathBuf>,
    pub(crate) trust_store: Option<TrustStore>,
    pub(crate) trust_decider: Arc<dyn TrustDecider>,
}

pub(super) struct SavedScript {
    pub(super) name: String,
    pub(super) origin: DynamicWorkflowOrigin,
    pub(super) source: String,
}

impl SavedScripts {
    pub(super) async fn listing(&self) -> String {
        let files = self.files().await;
        if files.is_empty() {
            return t!(NO_SAVED_SCRIPTS).to_string();
        }
        tokio::task::spawn_blocking(move || listed(&files))
            .await
            .unwrap_or_default()
    }

    pub(super) async fn trusted_script(
        &self,
        name: &str,
        arguments: &Json,
        now: TimestampMs,
    ) -> Result<SavedScript, String> {
        let file = self
            .files()
            .await
            .into_iter()
            .find(|file| file.name == name)
            .ok_or_else(|| t!(SAVED_SCRIPT_NOT_FOUND, name = name).to_string())?;
        let origin = file.origin;
        let source = tokio::task::spawn_blocking(move || read_source(&file))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        if origin == DynamicWorkflowOrigin::Project
            && !self.is_trusted(name, &source, arguments, now).await?
        {
            return Err(t!(NOT_TRUSTED, name = name).to_string());
        }
        Ok(SavedScript {
            name: name.to_owned(),
            origin,
            source,
        })
    }

    async fn is_trusted(
        &self,
        name: &str,
        source: &str,
        arguments: &Json,
        now: TimestampMs,
    ) -> Result<bool, String> {
        let Some(store) = &self.trust_store else {
            return Ok(false);
        };
        let decider = self.trust_decider.as_ref();
        ensure_trusted(store, decider, name, source, &arguments.to_string(), now)
            .await
            .map_err(|error| error.to_string())
    }

    async fn files(&self) -> Vec<DynamicWorkflowFile> {
        let Some(home) = self.home.clone() else {
            return Vec::new();
        };
        let workspace_root = self.workspace_root.clone();
        tokio::task::spawn_blocking(move || discover(&home, &workspace_root))
            .await
            .unwrap_or_default()
    }
}

fn listed(files: &[DynamicWorkflowFile]) -> String {
    let descriptions: Vec<Option<String>> = files.iter().map(read_description).collect();
    let scripts = files
        .iter()
        .zip(&descriptions)
        .map(|(file, description)| {
            let description = description
                .as_ref()
                .map(|text| format!(" {}", Json::from(text.as_str())))
                .unwrap_or_default();
            format!(
                "- {} ({}): {}{description}",
                file.name,
                file.origin.as_str(),
                file.path.display()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    if descriptions.iter().all(Option::is_none) {
        return scripts;
    }
    render_template(prompt_text(DESCRIBED_SCRIPTS), &[("scripts", &scripts)])
}
