use lh_core::api::{
    extensions::InstalledExtension,
    models::{CredentialStore, OpenAiLogin},
};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::{
    app::{effect::Effect, state::EngineMessage},
    engine::now_ms,
    login,
    paths::short_path,
    startup::Handles,
};

pub(super) async fn execute(effect: Effect, handles: &mut Handles) {
    match effect {
        Effect::CreateCustomProvider(spec) => create_custom_provider(spec, handles),
        Effect::CreateStarterExtension { spec, scope } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let home = handles.home().to_path_buf();
            let tx = handles.engine_tx.clone();
            let name = spec.name.clone();
            tokio::task::spawn_blocking(move || {
                let result = lh_core::bootstrap::scaffold_starter_extension(
                    &workspace_root,
                    &home,
                    scope,
                    &spec,
                )
                .map(|plan| plan.directory.display().to_string())
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::StarterExtensionCreated { name, result });
            });
        }
        Effect::InstallExtension { source, scope } => install_extension(source, scope, handles),
        Effect::BeginSubscription { provider, method } => {
            begin_subscription(provider, method, handles);
        }
        Effect::EndSubscription => handles.open_sign_in = None,
        _ => {}
    }
}

fn create_custom_provider(spec: login::CustomProviderSpec, handles: &Handles) {
    let home = handles.home().to_path_buf();
    let workspace_root = handles.workspace_root().to_path_buf();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    let provider = spec.id.clone();
    tokio::spawn(async move {
        let result = match login::plan_custom_provider(&home, &spec) {
            Ok(plan) => match login::write_custom_provider(&plan) {
                Ok(saved_dir) => {
                    let saved_path = short_path(&saved_dir, &workspace_root, &home);
                    let cred_result = match &plan.api_key {
                        Some(key) => {
                            login::store_api_key(&credentials, &plan.id, key, now_ms()).await
                        }
                        None => Ok(()),
                    };
                    (saved_path, cred_result)
                }
                Err(error) => (String::new(), Err(error)),
            },
            Err(error) => (String::new(), Err(error)),
        };
        let _ = tx.send(EngineMessage::CustomProviderCreated {
            provider,
            saved_path: result.0,
            result: result.1,
        });
    });
}

fn install_extension(
    source: String,
    scope: lh_core::api::extensions::InstallScope,
    handles: &Handles,
) {
    let workspace_root = handles.workspace_root().to_path_buf();
    let current_dir = handles.current_dir.clone();
    let home = handles.home().to_path_buf();
    let user = handles.user().clone();
    let project = handles.project().clone();
    let tx = handles.engine_tx.clone();
    let name = source.clone();
    tokio::spawn(async move {
        let result =
            lh_core::bootstrap::install_extension(lh_core::bootstrap::InstallExtensionRequest {
                workspace_root: &workspace_root,
                home: &home,
                cwd: &current_dir,
                scope,
                raw_source: &source,
                user: &user,
                project: &project,
                now: now_ms(),
                git_may_ask: false,
                cancel: &CancellationToken::new(),
            })
            .await
            .map(|installed| installed_summary(&installed))
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::ExtensionInstalled { name, result });
    });
}

fn installed_summary(installed: &InstalledExtension) -> String {
    let place = format!(
        "{} at {}",
        installed.record.extension_name, installed.record.source_spec
    );
    crate::ext::left_out_links_text(&installed.left_out_links)
        .into_iter()
        .fold(place, |text, left_out| format!("{text}\n{left_out}"))
}

fn begin_subscription(provider: String, method: String, handles: &mut Handles) {
    let ended = CancellationToken::new();
    handles.open_sign_in = Some(ended.clone().drop_guard());
    let sign_in = sign_in_with_browser(
        provider,
        method,
        handles.credentials().clone(),
        handles.login().clone(),
        handles.engine_tx.clone(),
    );
    tokio::spawn(ended.run_until_cancelled_owned(sign_in));
}

async fn sign_in_with_browser(
    provider: String,
    method: String,
    credentials: CredentialStore,
    login: OpenAiLogin,
    engine_tx: UnboundedSender<EngineMessage>,
) {
    let saved = login::saved_tokens(&credentials, &provider, &method).await;
    match login::begin_subscription(&login, saved.as_ref()).await {
        Ok(attempt) => {
            let _ = engine_tx.send(EngineMessage::SubscriptionUrl {
                provider: provider.clone(),
                url: Ok(attempt.authorize_url.clone()),
            });
            let result = login::complete_subscription(&login, attempt, &provider).await;
            let _ = engine_tx.send(EngineMessage::SubscriptionDone { provider, result });
        }
        Err(error) => {
            let _ = engine_tx.send(EngineMessage::SubscriptionUrl {
                provider,
                url: Err(error),
            });
        }
    }
}
