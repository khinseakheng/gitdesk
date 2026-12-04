use crate::{activity_storage, internal, require_repository_trust, AppState, Failure, Reply};
use gitdesk_core::{Cancellation, Repository, ResolutionReview, Snapshot};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::State;
pub struct StoredResolution {
    repo_id: String,
    snapshot: Snapshot,
    index: usize,
    review: ResolutionReview,
    created: Instant,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionReply {
    id: String,
    path: String,
    text: String,
    oid: String,
    mode: String,
    kind: String,
    bytes: usize,
}
fn stale() -> Failure {
    Failure {
        kind: "StaleReview".into(),
        message: "Resolution review expired or changed. Refresh and review the file again.".into(),
    }
}
#[tauri::command]
pub async fn conflict_resolution_prepare(
    repo_id: String,
    handle: String,
    gitlink_stage: Option<u8>,
    state: State<'_, Arc<AppState>>,
) -> Reply<ResolutionReply> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let repo = Repository::open(&state.runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let (version, index) = handle.split_once(':').ok_or_else(stale)?;
        let version = version.parse::<u64>().map_err(|_| stale())?;
        let index = index.parse::<usize>().map_err(|_| stale())?;
        let snapshot = repo.snapshot(&state.runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let review = if let Some(stage) = gitlink_stage {
            repo.resolution_gitlink_review(&state.runner, &observed.snapshot, index, stage)?
        } else {
            repo.resolution_review(&state.runner, &observed.snapshot, index)?
        };
        let id = state.operation_id("resolution-review");
        let reply = ResolutionReply {
            id: id.clone(),
            path: String::from_utf8_lossy(&observed.snapshot.files[index].path).into_owned(),
            text: review.text.clone(),
            oid: review.staged_oid.clone(),
            mode: review.mode.clone(),
            kind: review.kind.clone(),
            bytes: review.bytes.len(),
        };
        let mut plans = state.resolution_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, plan| plan.created.elapsed() < Duration::from_secs(300));
        if plans.len() >= 16 {
            return Err(Failure {
                kind: "Busy".into(),
                message: "Too many open resolution reviews. Close an existing review first.".into(),
            });
        }
        plans.insert(
            id,
            StoredResolution {
                repo_id,
                snapshot: observed.snapshot,
                index,
                review,
                created: Instant::now(),
            },
        );
        Ok(reply)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn conflict_resolution_apply(
    repo_id: String,
    review_id: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        if !confirmed {
            return Err(stale());
        }
        let plan = {
            let mut plans = state.resolution_plans.lock().map_err(|_| internal())?;
            if !plans
                .get(&review_id)
                .is_some_and(|plan| plan.repo_id == repo_id)
            {
                return Err(stale());
            }
            plans.remove(&review_id).ok_or_else(stale)?
        };
        if plan.created.elapsed() >= Duration::from_secs(300) {
            return Err(stale());
        }
        let path = state.repo_path(&repo_id)?;
        let repo = Repository::open(&state.runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let id = state.operation_id("stage");
        activity_storage::begin(
            &state,
            &id,
            "stage",
            &path.to_string_lossy(),
            Some(&repo_id),
            plan.snapshot.head.as_deref(),
        )?;
        let result = repo.mark_conflict_resolved(
            &state.runner,
            &plan.snapshot,
            plan.index,
            &plan.review,
            true,
        );
        let after = repo.snapshot(&state.runner);
        if result.is_ok() || after.as_ref().ok() != Some(&plan.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let uncertain = after
            .as_ref()
            .map_or(true, |value| result.is_err() && value != &plan.snapshot);
        activity_storage::finish(
            &state,
            &id,
            if uncertain {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            },
            after.as_ref().ok().and_then(|value| value.head.as_deref()),
            result
                .as_ref()
                .err()
                .map(|error| format!("{:?}", error.kind))
                .as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn conflict_resolution_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.resolution_plans.lock().map_err(|_| internal())?;
    if plans
        .get(&review_id)
        .is_some_and(|plan| plan.repo_id == repo_id)
    {
        plans.remove(&review_id);
    }
    Ok(())
}

pub struct StoredReopen {
    repo_id: String,
    snapshot: Snapshot,
    index: usize,
    review: gitdesk_core::ReopenReview,
    created: Instant,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReopenChoice {
    handle: String,
    path: String,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReopenReply {
    id: String,
    path: String,
    current: Option<(String, String)>,
    stages: Vec<(u8, String, String)>,
    recovery_ref: Option<String>,
}
#[tauri::command]
pub async fn conflict_reopen_list(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<Vec<ReopenChoice>> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let repo = Repository::open(&state.runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let snapshot = repo.snapshot(&state.runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        let inventory = repo.reopen_inventory(&state.runner, &observed.snapshot)?;
        Ok(inventory
            .entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| ReopenChoice {
                handle: format!(
                    "undo:{}:{}:{index}",
                    observed.generation, inventory.fingerprint
                ),
                path: String::from_utf8_lossy(&entry.path).into_owned(),
            })
            .collect())
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn conflict_reopen_prepare(
    repo_id: String,
    handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<ReopenReply> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let repo = Repository::open(&state.runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let parts = handle.split(':').collect::<Vec<_>>();
        if parts.len() != 4 || parts[0] != "undo" {
            return Err(stale());
        }
        let version = parts[1].parse::<u64>().map_err(|_| stale())?;
        let index = parts[3].parse::<usize>().map_err(|_| stale())?;
        let snapshot = repo.snapshot(&state.runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if version != observed.generation {
            return Err(stale());
        }
        let review = repo.reopen_review(&state.runner, &observed.snapshot, parts[2], index)?;
        let id = state.operation_id("conflict-reopen-review");
        let reply = ReopenReply {
            id: id.clone(),
            path: String::from_utf8_lossy(&review.entry.path).into_owned(),
            current: review
                .current
                .as_ref()
                .map(|s| (s.mode.clone(), s.oid.clone())),
            stages: review
                .entry
                .stages
                .iter()
                .map(|s| (s.stage, s.mode.clone(), s.oid.clone()))
                .collect(),
            recovery_ref: review.recovery_ref.clone(),
        };
        let mut plans = state.reopen_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, p| p.created.elapsed() < Duration::from_secs(300));
        if plans.len() >= 16 {
            return Err(Failure {
                kind: "Busy".into(),
                message: "Close an existing conflict review first.".into(),
            });
        }
        plans.insert(
            id,
            StoredReopen {
                repo_id,
                snapshot: observed.snapshot,
                index,
                review,
                created: Instant::now(),
            },
        );
        Ok(reply)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn conflict_reopen_apply(
    repo_id: String,
    review_id: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        if !confirmed {
            return Err(stale());
        }
        let plan = {
            let mut plans = state.reopen_plans.lock().map_err(|_| internal())?;
            if !plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
                return Err(stale());
            }
            plans.remove(&review_id).ok_or_else(stale)?
        };
        if plan.created.elapsed() >= Duration::from_secs(300) {
            return Err(stale());
        }
        let path = state.repo_path(&repo_id)?;
        let repo = Repository::open(&state.runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let id = state.operation_id("conflict_reopen");
        activity_storage::begin(
            &state,
            &id,
            "conflict_reopen",
            &path.to_string_lossy(),
            Some(&repo_id),
            plan.snapshot.head.as_deref(),
        )?;
        let result = repo.reopen_conflict(
            &state.runner,
            &plan.snapshot,
            plan.index,
            &plan.review,
            true,
        );
        let after = repo.snapshot(&state.runner);
        if result.is_ok() || after.as_ref().ok() != Some(&plan.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        // A clean refusal may still have retained a recovery ref. Never silently retry or remove it.
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            result
                .as_ref()
                .err()
                .map(|e| format!("{:?}", e.kind))
                .as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn conflict_reopen_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.reopen_plans.lock().map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}
