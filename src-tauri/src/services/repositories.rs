use crate::{internal, AppState, Reply};
use gitdesk_core::{coordination::VersionedSnapshot, Cancellation, Repository};
use std::{path::Path, time::Duration};
pub fn snapshot(state: &AppState, path: &Path, force: bool) -> Reply<(VersionedSnapshot, bool)> {
    state.ensure_runtime()?;
    if !force {
        if let Some(value) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .get(path, Duration::from_millis(250))
        {
            return Ok((value, false));
        }
    }
    let repo = Repository::open(&state.runner, path)?;
    let _guard = state
        .repo_queue
        .acquire(&repo.common_dir, &Cancellation::default())?;
    if !force {
        if let Some(value) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .get(&repo.root, Duration::from_millis(250))
        {
            return Ok((value, false));
        }
    }
    let snapshot = repo.snapshot(&state.runner)?;
    Ok(state
        .snapshots
        .lock()
        .map_err(|_| internal())?
        .observe(&repo, snapshot))
}
