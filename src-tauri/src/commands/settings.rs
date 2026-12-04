use crate::{
    internal,
    preference_storage::{self, Change, Scope, Snapshot},
    AppState, Reply,
};
use std::sync::Arc;
use tauri::{Emitter, State};
#[tauri::command]
pub fn settings_list(profile_id: String, state: State<'_, Arc<AppState>>) -> Reply<Snapshot> {
    let db = state.db.lock().map_err(|_| internal())?;
    preference_storage::snapshot(&db, &profile_id)
}
#[tauri::command]
pub async fn settings_batch(
    profile_id: String,
    scope: Scope,
    expected_revision: i64,
    changes: Vec<Change>,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    let state = state.inner().clone();
    let application = scope.kind == "application";
    let result = tauri::async_runtime::spawn_blocking(move || {
        preference_storage::batch(&state, &profile_id, scope, expected_revision, changes)
    })
    .await
    .map_err(|_| internal())??;
    let _=app.emit("settings_changed",serde_json::json!({"profileId":if application {None} else {Some(&result.profile_id)},"revision":result.revision}));
    Ok(result)
}

#[tauri::command]
pub fn settings_get(
    profile_id: String,
    key: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<preference_storage::EffectiveSetting> {
    let mut snapshot = settings_list(profile_id, state)?;
    snapshot
        .settings
        .remove(&key)
        .ok_or_else(|| crate::Failure {
            kind: "Validation".into(),
            message: "Unknown setting key.".into(),
        })
}
#[tauri::command]
pub async fn settings_set(
    profile_id: String,
    scope: Scope,
    expected_revision: i64,
    key: String,
    value: serde_json::Value,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    settings_batch(
        profile_id,
        scope,
        expected_revision,
        vec![Change {
            key,
            value: Some(value),
        }],
        app,
        state,
    )
    .await
}
#[tauri::command]
pub async fn settings_reset(
    profile_id: String,
    scope: Scope,
    expected_revision: i64,
    key: String,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    settings_batch(
        profile_id,
        scope,
        expected_revision,
        vec![Change { key, value: None }],
        app,
        state,
    )
    .await
}
#[tauri::command]
pub fn settings_export(
    profile_id: String,
    scope: Scope,
    state: State<'_, Arc<AppState>>,
) -> Reply<String> {
    let snapshot = settings_list(profile_id, state)?;
    preference_storage::archive(&snapshot, &scope)
}
#[tauri::command]
pub fn settings_import_preview(
    profile_id: String,
    scope: Scope,
    text: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<serde_json::Value> {
    let snapshot = settings_list(profile_id, state)?;
    // Validate the selected scope as strictly in preview as when applying it.
    preference_storage::archive(&snapshot, &scope)?;
    let changes = preference_storage::import_archive(&text, &scope)?;
    Ok(
        serde_json::json!({"revision":snapshot.revision,"keys":changes.into_iter().map(|change|change.key).collect::<Vec<_>>()}),
    )
}
#[tauri::command]
pub async fn settings_import(
    profile_id: String,
    scope: Scope,
    expected_revision: i64,
    text: String,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Snapshot> {
    let changes = preference_storage::import_archive(&text, &scope)?;
    settings_batch(profile_id, scope, expected_revision, changes, app, state).await
}
