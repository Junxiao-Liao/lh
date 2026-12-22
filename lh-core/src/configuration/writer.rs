use super::{
    error::ConfigurationError,
    registration::{InvalidMessage, KeyEntry, KeyFamily, Validation, opaque_extension_entry},
    resolution,
    snapshot::Configuration,
    store::ConfigurationStore,
    types::WriteScope,
};
use crate::store::{LazyDatabase, TimestampMs};

pub struct ConfigurationWriter {
    project: ConfigurationStore,
    global: ConfigurationStore,
    keys: Vec<KeyEntry>,
    families: Vec<KeyFamily>,
    configuration: Configuration,
}

impl ConfigurationWriter {
    pub(crate) async fn open(
        project: LazyDatabase,
        user: LazyDatabase,
        keys: Vec<KeyEntry>,
        families: Vec<KeyFamily>,
    ) -> Result<Self, ConfigurationError> {
        let project = ConfigurationStore::new(WriteScope::Project, project);
        let global = ConfigurationStore::new(WriteScope::Global, user);
        let configuration = load(&project, &global, &keys, &families).await?;
        Ok(Self {
            project,
            global,
            keys,
            families,
            configuration,
        })
    }

    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    pub fn families(&self) -> &[KeyFamily] {
        &self.families
    }

    pub async fn register_keys(
        &mut self,
        extra_keys: Vec<KeyEntry>,
    ) -> Result<(), ConfigurationError> {
        for key in extra_keys {
            if !self
                .keys
                .iter()
                .any(|existing| existing.name() == key.name())
            {
                self.keys.push(key);
            }
        }
        self.reload().await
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

    pub async fn reset(&mut self, key: &str, scope: WriteScope) -> Result<(), ConfigurationError> {
        self.entry(key)?;
        self.store(scope).reset(key).await?;
        self.reload().await
    }

    fn entry(&self, key: &str) -> Result<(Validation, InvalidMessage), ConfigurationError> {
        if let Some(entry) = self.keys.iter().find(|entry| entry.name() == key) {
            return Ok((entry.validates, entry.invalid_message));
        }
        for family in &self.families {
            if let Some((_, field)) = family.match_key(key) {
                return Ok((field.validates, field.invalid_message));
            }
        }
        if let Some((validates, invalid_message)) = opaque_extension_entry(key) {
            return Ok((validates, invalid_message));
        }
        Err(ConfigurationError::UnknownKey {
            key: key.to_owned(),
        })
    }

    fn store(&self, scope: WriteScope) -> &ConfigurationStore {
        match scope {
            WriteScope::Project => &self.project,
            WriteScope::Global => &self.global,
        }
    }

    async fn reload(&mut self) -> Result<(), ConfigurationError> {
        self.configuration = load(&self.project, &self.global, &self.keys, &self.families).await?;
        Ok(())
    }
}

async fn load(
    project: &ConfigurationStore,
    global: &ConfigurationStore,
    keys: &[KeyEntry],
    families: &[KeyFamily],
) -> Result<Configuration, ConfigurationError> {
    let project_rows = project.rows().await?;
    validate(&project_rows, project.scope(), keys, families)?;
    let global_rows = global.rows().await?;
    validate(&global_rows, global.scope(), keys, families)?;
    Ok(resolution::resolve(
        &project_rows,
        &global_rows,
        keys,
        families,
    ))
}

fn validate(
    rows: &[(String, String)],
    scope: WriteScope,
    keys: &[KeyEntry],
    families: &[KeyFamily],
) -> Result<(), ConfigurationError> {
    for (key, value) in rows {
        let field = keys
            .iter()
            .find(|entry| entry.name() == key)
            .map(|entry| (entry.validates, entry.invalid_message))
            .or_else(|| {
                families
                    .iter()
                    .find_map(|family| family.match_key(key))
                    .map(|(_, field)| (field.validates, field.invalid_message))
            })
            .or_else(|| opaque_extension_entry(key));
        match field {
            None => {
                return Err(ConfigurationError::UnknownStoredKey {
                    scope,
                    key: key.clone(),
                });
            }
            Some((validates, _)) => {
                if !validates(value) {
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
