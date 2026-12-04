use crate::{activity_storage, internal, AppState, Reply};
use std::sync::Arc;
use tauri::State;
#[tauri::command]
pub fn activity_list(
    repo_id: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Reply<Vec<activity_storage::Entry>> {
    activity_storage::list(&state, repo_id)
}
#[tauri::command]
pub fn activity_review(operation_id: String, state: State<'_, Arc<AppState>>) -> Reply<()> {
    state
        .db
        .lock()
        .map_err(|_| internal())?
        .execute(
            include_str!("../storage/activity/review.sql"),
            [operation_id],
        )
        .map_err(|_| internal())?;
    Ok(())
}
#[tauri::command]
pub fn diagnostics_export(state: State<'_, Arc<AppState>>) -> Reply<String> {
    use gitdesk_core::diagnostics as safe;
    let operations=activity_storage::list(&state,None)?.into_iter().map(|entry|serde_json::json!({
      "id":safe::operation_id(&entry.id),"repoId":entry.repo_id.as_deref().and_then(safe::repository_id),"worktreeId":entry.worktree_id.as_deref().and_then(safe::repository_id),
      "kind":safe::operation_kind(&entry.kind),"state":safe::operation_state(&entry.state),"preHead":entry.pre_head.as_deref().and_then(safe::object_id),"postHead":entry.post_head.as_deref().and_then(safe::object_id),"startedAt":entry.started_at,"finishedAt":entry.finished_at,"errorKind":entry.error_kind.as_deref().map(safe::error_kind)
    })).collect::<Vec<_>>();
    serde_json::to_string_pretty(&serde_json::json!({"schemaVersion":1,"application":"GitDesk","version":env!("CARGO_PKG_VERSION"),"operations":operations})).map_err(|_|internal())
}

#[tauri::command]
pub fn activity_destination(
    operation_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<String> {
    state
        .db
        .lock()
        .map_err(|_| internal())?
        .query_row(
            "SELECT destination FROM operation_journal WHERE id=?1",
            [operation_id],
            |r| r.get(0),
        )
        .map_err(|_| internal())
}
