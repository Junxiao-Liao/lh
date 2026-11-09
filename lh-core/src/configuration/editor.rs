use super::{
    error::ConfigurationError,
    key::ConfigurationKey,
    resolution,
    snapshot::Configuration,
    store::ConfigurationStore,
    types::{ScopeChoice, WriteScope},
};
use crate::store::{LazyDatabase, TimestampMs};

/// The interactive frontend's configuration authority. The constructor is
/// crate-private so `bootstrap::open_interactive_configuration` is the only
/// public way to obtain a writer; the engine receives no editor.
pub struct ConfigurationEditor {
    project: ConfigurationStore,
    global: ConfigurationStore,
    scope: Option<WriteScope>,
    configuration: Configuration,
}

impl ConfigurationEditor {
    pub(crate) async fn open(
        project: LazyDatabase,
        user: LazyDatabase,
    ) -> Result<Self, ConfigurationError> {
        let project = ConfigurationStore::new(WriteScope::Project, project);
        let global = ConfigurationStore::new(WriteScope::Global, user);
        let configuration = load(&project, &global).await?;
        Ok(Self {
            project,
            global,
            scope: None,
            configuration,
        })
    }

    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    pub fn scope(&self) -> Option<WriteScope> {
        self.scope
    }

    pub async fn set(
        &mut self,
        key: ConfigurationKey,
        text: &str,
        choice: ScopeChoice,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        let value = key.parse_value(text)?;
        let scope = self.choose_scope(choice)?;
        self.store(scope).set(key, &value, now).await?;
        self.reload().await
    }

    pub async fn reset(
        &mut self,
        key: ConfigurationKey,
        choice: ScopeChoice,
    ) -> Result<(), ConfigurationError> {
        let scope = self.choose_scope(choice)?;
        self.store(scope).reset(key).await?;
        self.reload().await
    }

    fn choose_scope(&mut self, choice: ScopeChoice) -> Result<WriteScope, ConfigurationError> {
        let scope = match choice.scope() {
            Some(scope) => scope,
            None => self.scope.ok_or(ConfigurationError::ScopeRequired)?,
        };
        self.scope = Some(scope);
        Ok(scope)
    }

    fn store(&self, scope: WriteScope) -> &ConfigurationStore {
        match scope {
            WriteScope::Project => &self.project,
            WriteScope::Global => &self.global,
        }
    }

    async fn reload(&mut self) -> Result<(), ConfigurationError> {
        self.configuration = load(&self.project, &self.global).await?;
        Ok(())
    }
}

async fn load(
    project: &ConfigurationStore,
    global: &ConfigurationStore,
) -> Result<Configuration, ConfigurationError> {
    let project_rows = project.rows().await?;
    let global_rows = global.rows().await?;
    Ok(resolution::resolve(&project_rows, &global_rows))
}
