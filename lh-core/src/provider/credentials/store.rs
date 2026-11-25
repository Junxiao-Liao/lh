use rust_i18n::t;

use super::{
    orm::{CredentialRow, HostIdentityRow},
    types::{Credential, LoginTokens, Secret},
};
use crate::{
    provider::strings::{
        CREDENTIAL_DELETE, CREDENTIAL_READ, CREDENTIAL_WRITE, HOST_ID_READ, HOST_ID_WRITE,
    },
    store::{DatabaseError, LazyDatabase, TimestampMs, failure},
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
                    "restrict {} to owner-only: {source}",
                    path.display()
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

/// The user credential store over `auth.db`. Rows key by provider id and auth
/// method; the file's owner-only permissions protect the secret columns.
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
        let rows = CredentialRow::filter_by_provider_id(provider_id.to_owned())
            .exec(&mut db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(CREDENTIAL_READ),
            ))?;
        Ok(rows
            .into_iter()
            .find(|row| row.auth_method == auth_method)
            .and_then(credential_from_row))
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
        let row = row_from_credential(provider_id, auth_method, credential, now);
        CredentialRow::upsert_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .api_key(row.api_key)
        .access_token(row.access_token)
        .refresh_token(row.refresh_token)
        .id_token(row.id_token)
        .client_id(row.client_id)
        .expires_at_ms(row.expires_at_ms)
        .scopes(row.scopes)
        .updated_at_ms(now)
        .exec(&mut db)
        .await
        .map_err(failure::<CredentialError>(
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
        CredentialRow::filter_by_provider_id_and_auth_method(
            provider_id.to_owned(),
            auth_method.to_owned(),
        )
        .delete()
        .exec(&mut db)
        .await
        .map_err(failure::<CredentialError>(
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
            .exec(&mut db)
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
            .exec(&mut db)
            .await
            .map_err(failure::<CredentialError>(
                self.database.path(),
                t!(HOST_ID_WRITE),
            ))?;
        super::permissions::restrict_to_owner(self.database.path())?;
        Ok(())
    }
}

fn credential_from_row(row: CredentialRow) -> Option<Credential> {
    if let Some(api_key) = row.api_key {
        return Some(Credential::ApiKey {
            api_key: Secret::new(api_key),
        });
    }
    let access_token = row.access_token?;
    let refresh_token = row.refresh_token?;
    Some(Credential::Login(LoginTokens {
        access_token: Secret::new(access_token),
        refresh_token: Secret::new(refresh_token),
        id_token: row.id_token.unwrap_or_default(),
        client_id: row.client_id.unwrap_or_default(),
        expires_at_ms: row.expires_at_ms.unwrap_or(TimestampMs(0)),
        scopes: row
            .scopes
            .map(|text| text.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
    }))
}

fn row_from_credential(
    provider_id: &str,
    auth_method: &str,
    credential: &Credential,
    now: TimestampMs,
) -> CredentialRow {
    let mut row = CredentialRow {
        provider_id: provider_id.to_owned(),
        auth_method: auth_method.to_owned(),
        api_key: None,
        access_token: None,
        refresh_token: None,
        id_token: None,
        client_id: None,
        expires_at_ms: None,
        scopes: None,
        updated_at_ms: now,
    };
    match credential {
        Credential::None => {}
        Credential::ApiKey { api_key } => row.api_key = Some(api_key.expose().to_owned()),
        Credential::Login(tokens) => {
            row.access_token = Some(tokens.access_token.expose().to_owned());
            row.refresh_token = Some(tokens.refresh_token.expose().to_owned());
            row.id_token = Some(tokens.id_token.clone());
            row.client_id = Some(tokens.client_id.clone());
            row.expires_at_ms = Some(tokens.expires_at_ms);
            row.scopes = Some(tokens.scopes.join(" "));
        }
    }
    row
}
