use crate::{internal, AppState, Failure, Reply};
use gitdesk_core::{Cancellation, Repository};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    id: String,
    ahead: Option<u64>,
    behind: Option<u64>,
    gone: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracking {
    repo_id: String,
    version: u64,
    entries: Vec<Entry>,
}
#[tauri::command]
pub async fn branch_tracking(
    repo_id: String,
    version: u64,
    state: State<'_, Arc<AppState>>,
) -> Reply<Tracking> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Branch references changed. Refresh tracking counts.".into(),
        };
        let observed = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .get(&repo.root, std::time::Duration::from_secs(3600))
            .ok_or_else(stale)?;
        if observed.generation != version || observed.snapshot != repo.snapshot(&runner)? {
            return Err(stale());
        }
        let entries = repo
            .branch_tracking(&runner, &observed.snapshot)?
            .into_iter()
            .map(|r| Entry {
                id: r.name.iter().map(|b| format!("{b:02x}")).collect(),
                ahead: r.ahead,
                behind: r.behind,
                gone: r.gone,
            })
            .collect();
        Ok(Tracking {
            repo_id,
            version,
            entries,
        })
    })
    .await
    .map_err(|_| internal())?
}
