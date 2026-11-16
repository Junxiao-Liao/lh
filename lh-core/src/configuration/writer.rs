use super::{
    error::ConfigurationError,
    registration::KeyEntry,
    resolution,
    snapshot::Configuration,
    store::ConfigurationStore,
    types::WriteScope,
};
use crate::store::{LazyDatabase, TimestampMs};

type Validation = fn(&str) -> bool;
type InvalidMessage = fn(&str) -> String;

/// The configuration write capability. Every write takes an explicit scope;
/// the project/global choice and any remembered scope are frontend policy and
/// live in `lh-cli`. The constructor is crate-private so
/// `bootstrap::open_configuration_writer` is the only public way to obtain a
/// writer; the engine receives none.
pub struct ConfigurationWriter {
    project: ConfigurationStore,
    global: ConfigurationStore,
    keys: Vec<KeyEntry>,
    configuration: Configuration,
}

impl ConfigurationWriter {
    pub(crate) async fn open(
        project: LazyDatabase,
        user: LazyDatabase,
        keys: Vec<KeyEntry>,
    ) -> Result<Self, ConfigurationError> {
        let project = ConfigurationStore::new(WriteScope::Project, project);
        let global = ConfigurationStore::new(WriteScope::Global, user);
        let configuration = load(&project, &global, &keys).await?;
        Ok(Self {
            project,
            global,
            keys,
            configuration,
        })
    }

    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    pub async fn set(
        &mut self,
        key: &str,
        text: &str,
        scope: WriteScope,
        now: TimestampMs,
    ) -> Result<(), ConfigurationError> {
        let (validates, invalid_message) = self.entry(key)?;
        if !validates(text) {
            return Err(ConfigurationError::InvalidValue {
                key: key.to_owned(),
                message: invalid_message(text),
            });
        }
        self.store(scope).set(key, text, now).await?;
        self.reload().await
    }

    pub async fn reset(
        &mut self,
        key: &str,
        scope: WriteScope,
    ) -> Result<(), ConfigurationError> {
        self.entry(key)?;
        self.store(scope).reset(key).await?;
        self.reload().await
    }

    fn entry(&self, key: &str) -> Result<(Validation, InvalidMessage), ConfigurationError> {
        match self.keys.iter().find(|entry| entry.name() == key) {
            Some(entry) => Ok((entry.validates, entry.invalid_message)),
            None => Err(ConfigurationError::UnknownKey {
                key: key.to_owned(),
            }),
        }
    }

    fn store(&self, scope: WriteScope) -> &ConfigurationStore {
        match scope {
            WriteScope::Project => &self.project,
            WriteScope::Global => &self.global,
        }
    }

    async fn reload(&mut self) -> Result<(), ConfigurationError> {
        self.configuration = load(&self.project, &self.global, &self.keys).await?;
        Ok(())
    }
}

async fn load(
    project: &ConfigurationStore,
    global: &ConfigurationStore,
    keys: &[KeyEntry],
) -> Result<Configuration, ConfigurationError> {
    let project_rows = project.rows().await?;
    validate(&project_rows, project.scope(), keys)?;
    let global_rows = global.rows().await?;
    validate(&global_rows, global.scope(), keys)?;
    Ok(resolution::resolve(&project_rows, &global_rows, keys))
}

fn validate(
    rows: &[(String, String)],
    scope: WriteScope,
    keys: &[KeyEntry],
) -> Result<(), ConfigurationError> {
    for (key, value) in rows {
        match keys.iter().find(|entry| entry.name() == key) {
            None => {
                return Err(ConfigurationError::UnknownStoredKey {
                    scope,
                    key: key.clone(),
                });
            }
            Some(entry) => {
                if !(entry.validates)(value) {
                    return Err(ConfigurationError::InvalidStoredValue {
                        scope,
                        key: key.clone(),
                    });
                }
            }
        }
    }
    Ok(())
}