use rust_i18n::t;

use super::{
    orm::{CredentialKindRow, CredentialRow, CredentialScopeRow, HostIdentityRow},
    types::{Credential, LoginTokens, Secret},
};
use crate::{
    provider::strings::{
        CREDENTIAL_DELETE, CREDENTIAL_READ, CREDENTIAL_WRITE, HOST_ID_READ, HOST_ID_WRITE,
    },
    store::{DatabaseError, LazyDatabase, TimestampMs, begin_write_tx, failure},
};

const HOST_ROW_KEY: &str = "host";

#[derive(Debug)]
pub enum CredentialError {
    Database(DatabaseError),
    Permissions {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

impl From<DatabaseError> for CredentialError {
    fn from(source: DatabaseError) -> Self {
        Self::Database(source)
    }
}

impl std::fmt::Display for CredentialError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(source) => write!(formatter, "{source}"),
            Self::Permissions { path, source } => {
                write!(
                    formatter,
                    "{}",
                    t!(
                        crate::provider::strings::RESTRICT_OWNER_ONLY,
                        path = path.display().to_string(),
                        source = source.to_string()
                    )
                )
            }
        }
    }
}

impl std::error::Error for CredentialError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(source) => Some(source),
            Self::Permissions { source, .. } => Some(source),
        }
    }
}

#[derive(Clone)]
pub struct CredentialStore {
    database: LazyDatabase,
}

impl CredentialStore {
    pub(crate) fn new(database: LazyDatabase) -> Self {
        Self { database }
    }

    pub async fn get(
        &self,
        provider_id: &str,
        auth_method: &str,
    ) -> Result<Option<Credential>, CredentialError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CredentialError::Database)?
        else {
            return Ok(None);
        };
        let rows = CredentialRow::filter_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .exec(&mut *db)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_READ),
        ))?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        let scopes = if row.kind == CredentialKindRow::Login {
            let mut scope_rows = CredentialScopeRow::filter_by_provider_id_and_auth_method(
                provider_id.to_owned(),
                auth_method.to_owned(),
            )
            .exec(&mut *db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_READ),
            ))?;
            scope_rows.sort_by_key(|scope| scope.position);
            scope_rows.into_iter().map(|scope| scope.scope).collect()
        } else {
            Vec::new()
        };
        Ok(credential_from_row(row, scopes))
    }

    pub async fn auth_methods(&self, provider_id: &str) -> Result<Vec<String>, CredentialError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CredentialError::Database)?
        else {
            return Ok(Vec::new());
        };
        let rows = CredentialRow::filter(
            CredentialRow::fields()
                .provider_id()
                .eq(provider_id.to_owned()),
        )
        .exec(&mut *db)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_READ),
        ))?;
        Ok(rows.into_iter().map(|row| row.auth_method).collect())
    }

    pub async fn put(
        &self,
        provider_id: &str,
        auth_method: &str,
        credential: &Credential,
        now: TimestampMs,
    ) -> Result<(), CredentialError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(CredentialError::Database)?;
        let (row, scopes) = row_from_credential(provider_id, auth_method, credential, now);
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_WRITE),
            ))?;
        CredentialRow::upsert_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .kind(row.kind)
        .api_key(row.api_key)
        .access_token(row.access_token)
        .refresh_token(row.refresh_token)
        .id_token(row.id_token)
        .client_id(row.client_id)
        .expires_at_ms(row.expires_at_ms)
        .updated_at_ms(now)
        .exec(&mut tx)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_WRITE),
        ))?;
        CredentialScopeRow::filter_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .delete()
        .exec(&mut tx)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_WRITE),
        ))?;
        for (position, scope) in scopes.into_iter().enumerate() {
            toasty::create!(CredentialScopeRow {
                provider_id: provider_id.to_owned(),
                auth_method: auth_method.to_owned(),
                position: position as i64,
                scope,
            })
            .exec(&mut tx)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_WRITE),
            ))?;
        }
        tx.commit().await.map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_WRITE),
        ))?;
        super::permissions::restrict_to_owner(self.database.path())?;
        Ok(())
    }

    pub async fn delete(
        &self,
        provider_id: &str,
        auth_method: &str,
    ) -> Result<(), CredentialError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CredentialError::Database)?
        else {
            return Ok(());
        };
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_DELETE),
            ))?;
        CredentialScopeRow::filter_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .delete()
        .exec(&mut tx)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_DELETE),
        ))?;
        CredentialRow::filter_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .delete()
        .exec(&mut tx)
        .await
        .map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_DELETE),
        ))?;
        tx.commit().await.map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_DELETE),
        ))?;
        Ok(())
    }

    pub async fn clear_all(&self) -> Result<(), CredentialError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CredentialError::Database)?
        else {
            return Ok(());
        };
        let mut tx = begin_write_tx(&mut db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_DELETE),
            ))?;
        CredentialScopeRow::all()
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_DELETE),
            ))?;
        CredentialRow::all()
            .delete()
            .exec(&mut tx)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_DELETE),
            ))?;
        tx.commit().await.map_err(failure::<CredentialError>(
            self.database.path(),
            t!(CREDENTIAL_DELETE),
        ))?;
        Ok(())
    }

    pub async fn read_host_id(&self) -> Result<Option<String>, CredentialError> {
        let Some(mut db) = self
            .database
            .existing()
            .await
            .map_err(CredentialError::Database)?
        else {
            return Ok(None);
        };
        let rows = HostIdentityRow::filter_by_id(HOST_ROW_KEY.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(HOST_ID_READ),
            ))?;
        Ok(rows.into_iter().next().map(|row| row.host_id))
    }

    pub async fn write_host_id(&self, host_id: &str) -> Result<(), CredentialError> {
        let mut db = self
            .database
            .writable()
            .await
            .map_err(CredentialError::Database)?;
        HostIdentityRow::upsert_by_id(HOST_ROW_KEY.to_owned())
            .host_id(host_id.to_owned())
            .exec(&mut *db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(HOST_ID_WRITE),
            ))?;
        super::permissions::restrict_to_owner(self.database.path())?;
        Ok(())
    }
}

fn credential_from_row(row: CredentialRow, scopes: Vec<String>) -> Option<Credential> {
    match row.kind {
        CredentialKindRow::None => Some(Credential::None),
        CredentialKindRow::ApiKey => row.api_key.map(|api_key| Credential::ApiKey {
            api_key: Secret::new(api_key),
        }),
        CredentialKindRow::Login => Some(Credential::Login(LoginTokens {
            access_token: Secret::new(row.access_token?),
            refresh_token: Secret::new(row.refresh_token?),
            id_token: row.id_token.unwrap_or_default(),
            client_id: row.client_id.unwrap_or_default(),
            expires_at_ms: row.expires_at_ms.unwrap_or(TimestampMs(0)),
            scopes,
        })),
    }
}

fn row_from_credential(
    provider_id: &str,
    auth_method: &str,
    credential: &Credential,
    now: TimestampMs,
) -> (CredentialRow, Vec<String>) {
    let mut row = CredentialRow {
        provider_id: provider_id.to_owned(),
        auth_method: auth_method.to_owned(),
        kind: CredentialKindRow::None,
        api_key: None,
        access_token: None,
        refresh_token: None,
        id_token: None,
        client_id: None,
        expires_at_ms: None,
        updated_at_ms: now,
    };
    let mut scopes = Vec::new();
    match credential {
        Credential::None => {}
        Credential::ApiKey { api_key } => {
            row.kind = CredentialKindRow::ApiKey;
            row.api_key = Some(api_key.expose().to_owned());
        }
        Credential::Login(tokens) => {
            row.kind = CredentialKindRow::Login;
            row.access_token = Some(tokens.access_token.expose().to_owned());
            row.refresh_token = Some(tokens.refresh_token.expose().to_owned());
            row.id_token = Some(tokens.id_token.clone());
            row.client_id = Some(tokens.client_id.clone());
            row.expires_at_ms = Some(tokens.expires_at_ms);
            scopes = tokens.scopes.clone();
        }
    }
    (row, scopes)
}
