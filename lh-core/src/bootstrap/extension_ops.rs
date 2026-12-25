use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

use crate::{deep_research, extensions, skills, store::TimestampMs};

use super::workspace_runtime::{
    ProjectDatabase, UserDatabase, open_project_install_store, open_trust_store,
    open_user_install_store,
};

#[derive(Clone)]
pub struct ExtensionInstaller {
    workspace_root: PathBuf,
    home: PathBuf,
    user: UserDatabase,
    project: ProjectDatabase,
}

impl ExtensionInstaller {
    pub fn new(
        workspace_root: PathBuf,
        home: PathBuf,
        user: UserDatabase,
        project: ProjectDatabase,
    ) -> Self {
        Self {
            workspace_root,
            home,
            user,
            project,
        }
    }

    pub fn scaffold_starter(
        &self,
        scope: extensions::InstallScope,
        spec: &extensions::StarterExtensionSpec,
    ) -> Result<extensions::ScaffoldPlan, extensions::InstallError> {
        scaffold_starter_extension(&self.workspace_root, &self.home, scope, spec)
    }

    pub async fn install(
        &self,
        cwd: &Path,
        scope: extensions::InstallScope,
        raw_source: &str,
        now: TimestampMs,
    ) -> Result<extensions::InstallRecord, extensions::InstallError> {
        install_extension(InstallExtensionRequest {
            workspace_root: &self.workspace_root,
            home: &self.home,
            cwd,
            scope,
            raw_source,
            user: &self.user,
            project: &self.project,
            now,
            cancel: &CancellationToken::new(),
        })
        .await
    }

    pub async fn list(&self) -> Result<Vec<extensions::ListedExtension>, extensions::InstallError> {
        list_extensions(&self.workspace_root, &self.home, &self.user, &self.project).await
    }

    pub async fn remove(
        &self,
        scope: extensions::InstallScope,
        target: &str,
    ) -> Result<String, extensions::InstallError> {
        remove_extension(
            &self.workspace_root,
            &self.home,
            scope,
            target,
            &self.user,
            &self.project,
        )
        .await
    }

    pub fn copy(
        &self,
        scope: extensions::InstallScope,
        source_name: &str,
        as_name: Option<&str>,
    ) -> Result<extensions::CopyResult, extensions::InstallError> {
        copy_extension(
            &self.workspace_root,
            &self.home,
            scope,
            source_name,
            as_name,
        )
    }

    pub async fn sync(
        &self,
        scope: extensions::InstallScope,
        target_name: Option<&str>,
        now: TimestampMs,
    ) -> Result<Vec<extensions::SyncEntry>, extensions::InstallError> {
        sync_extensions(SyncExtensionsRequest {
            workspace_root: &self.workspace_root,
            home: &self.home,
            scope,
            target_name,
            user: &self.user,
            project: &self.project,
            now,
            cancel: &CancellationToken::new(),
        })
        .await
    }

    pub fn diff(
        &self,
        scope: extensions::InstallScope,
        name: &str,
    ) -> Result<String, extensions::InstallError> {
        diff_extension(&self.workspace_root, &self.home, scope, name)
    }

    pub async fn revert(
        &self,
        scope: extensions::InstallScope,
        name: &str,
    ) -> Result<String, extensions::InstallError> {
        revert_extension(&self.workspace_root, &self.home, scope, name, &self.project).await
    }
}

pub fn scaffold_extension(
    directory: &Path,
    explicit_name: Option<&str>,
) -> Result<extensions::ScaffoldPlan, extensions::InstallError> {
    let plan = extensions::install::plan_scaffold(directory, explicit_name)?;
    extensions::install::write_scaffold(&plan)?;
    Ok(plan)
}

pub fn scaffold_starter_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    spec: &extensions::StarterExtensionSpec,
) -> Result<extensions::ScaffoldPlan, extensions::InstallError> {
    let directory =
        extensions::install::scope_directory(workspace_root, home, scope).join(&spec.name);
    let plan = extensions::install::plan_starter_scaffold(&directory, spec)?;
    extensions::install::write_scaffold(&plan)?;
    Ok(plan)
}

pub struct InstallExtensionRequest<'a> {
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub cwd: &'a Path,
    pub scope: extensions::InstallScope,
    pub raw_source: &'a str,
    pub user: &'a UserDatabase,
    pub project: &'a ProjectDatabase,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
}

pub async fn install_extension(
    request: InstallExtensionRequest<'_>,
) -> Result<extensions::InstallRecord, extensions::InstallError> {
    let store = match request.scope {
        extensions::InstallScope::User => open_user_install_store(request.user),
        extensions::InstallScope::Project => open_project_install_store(request.project),
    };
    extensions::install::install_extension(extensions::install::InstallExtensionParams {
        workspace_root: request.workspace_root,
        home: request.home,
        cwd: request.cwd,
        scope: request.scope,
        raw_source: request.raw_source,
        store: &store,
        now: request.now,
        cancel: request.cancel,
    })
    .await
}

pub async fn list_extensions(
    workspace_root: &Path,
    home: &Path,
    user: &UserDatabase,
    project: &ProjectDatabase,
) -> Result<Vec<extensions::ListedExtension>, extensions::InstallError> {
    let user_store = open_user_install_store(user);
    let project_store = open_project_install_store(project);
    let trust_store = open_trust_store(project.clone());
    extensions::install::list_extensions(
        workspace_root,
        home,
        &user_store,
        &project_store,
        &trust_store,
    )
    .await
}

pub async fn remove_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    target: &str,
    user: &UserDatabase,
    project: &ProjectDatabase,
) -> Result<String, extensions::InstallError> {
    let store = match scope {
        extensions::InstallScope::User => open_user_install_store(user),
        extensions::InstallScope::Project => open_project_install_store(project),
    };
    let trust_store = open_trust_store(project.clone());
    extensions::install::remove_extension(workspace_root, home, scope, target, &store, &trust_store)
        .await
}

pub fn copy_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    source_name: &str,
    as_name: Option<&str>,
) -> Result<extensions::CopyResult, extensions::InstallError> {
    extensions::install::copy_extension(workspace_root, home, scope, source_name, as_name)
}

pub struct SyncExtensionsRequest<'a> {
    pub workspace_root: &'a Path,
    pub home: &'a Path,
    pub scope: extensions::InstallScope,
    pub target_name: Option<&'a str>,
    pub user: &'a UserDatabase,
    pub project: &'a ProjectDatabase,
    pub now: TimestampMs,
    pub cancel: &'a CancellationToken,
}

pub async fn sync_extensions(
    request: SyncExtensionsRequest<'_>,
) -> Result<Vec<extensions::SyncEntry>, extensions::InstallError> {
    let store = match request.scope {
        extensions::InstallScope::User => open_user_install_store(request.user),
        extensions::InstallScope::Project => open_project_install_store(request.project),
    };
    extensions::install::sync_extensions(extensions::install::SyncExtensionsParams {
        workspace_root: request.workspace_root,
        home: request.home,
        scope: request.scope,
        target_name: request.target_name,
        store: &store,
        now: request.now,
        cancel: request.cancel,
    })
    .await
}

pub fn diff_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    name: &str,
) -> Result<String, extensions::InstallError> {
    extensions::install::diff_extension(workspace_root, home, scope, name)
}

pub async fn revert_extension(
    workspace_root: &Path,
    home: &Path,
    scope: extensions::InstallScope,
    name: &str,
    project: &ProjectDatabase,
) -> Result<String, extensions::InstallError> {
    let trust_store = open_trust_store(project.clone());
    extensions::install::revert_extension(workspace_root, home, scope, name, &trust_store).await
}

pub async fn verify_extension_directory(
    directory: &Path,
    is_project: bool,
) -> Result<extensions::VerifyReport, extensions::InstallError> {
    extensions::install::verify_extension_directory(directory, is_project).await
}

pub fn locate_extension(
    workspace_root: &Path,
    home: &Path,
    name: &str,
    scope: Option<extensions::InstallScope>,
) -> Option<(std::path::PathBuf, extensions::InstallScope, bool)> {
    extensions::install::locate_extension(workspace_root, home, name, scope)
}

pub fn discover_skills(
    workspace_root: &Path,
    current_dir: Option<&Path>,
    home: Option<&Path>,
) -> skills::SkillCatalog {
    skills::discover(workspace_root, current_dir, home)
}

pub fn load_skill(
    workspace_root: &Path,
    current_dir: Option<&Path>,
    home: Option<&Path>,
    name: &str,
) -> Option<skills::SkillDocument> {
    skills::load_skill(workspace_root, current_dir, home, name)
}

pub async fn list_deep_research_runs(
    workspace_root: &Path,
) -> Vec<deep_research::DeepResearchListing> {
    Box::pin(deep_research::list_deep_research_runs(workspace_root)).await
}

pub async fn read_deep_research_passage(
    workspace_root: &Path,
    run_id: &deep_research::DeepResearchRunId,
    passage_id: &deep_research::PassageId,
) -> Result<deep_research::RetainedPassage, deep_research::DeepResearchError> {
    deep_research::read_retained_passage(workspace_root, run_id, passage_id).await
}
