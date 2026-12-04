use crate::{activity_storage, internal, require_repository_trust, AppState, Failure, Reply};
use gitdesk_core::{hunks::HunkPlan, Cancellation, Repository};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::State;
pub struct StoredHunk {
    pub repo_id: String,
    pub plan: HunkPlan,
    pub created: Instant,
    pub line_selection: bool,
}
#[derive(serde::Serialize)]
pub struct HunkReview {
    id: String,
    patch: String,
    rename_from: Option<String>,
}
fn stale() -> Failure {
    Failure {
        kind: "StaleReview".into(),
        message: "The hunk review is stale. Refresh the file and review the hunk again.".into(),
    }
}
#[tauri::command]
pub async fn hunk_prepare(
    repo_id: String,
    handle: String,
    staged: bool,
    hunk_index: usize,
    state: State<'_, Arc<AppState>>,
) -> Reply<HunkReview> {
    prepare(repo_id, handle, staged, hunk_index, None, state).await
}
#[tauri::command]
pub async fn lines_prepare(
    repo_id: String,
    handle: String,
    staged: bool,
    hunk_index: usize,
    selected_lines: Vec<usize>,
    state: State<'_, Arc<AppState>>,
) -> Reply<HunkReview> {
    prepare(
        repo_id,
        handle,
        staged,
        hunk_index,
        Some(selected_lines),
        state,
    )
    .await
}
async fn prepare(
    repo_id: String,
    handle: String,
    staged: bool,
    hunk_index: usize,
    selected_lines: Option<Vec<usize>>,
    state: State<'_, Arc<AppState>>,
) -> Reply<HunkReview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let (version, index) = handle.split_once(':').ok_or_else(stale)?;
        let version = version.parse::<u64>().map_err(|_| stale())?;
        let index = index.parse::<usize>().map_err(|_| stale())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, fresh);
        if version != observed.generation {
            return Err(stale());
        }
        let line_selection = selected_lines.is_some();
        let plan = match selected_lines {
            Some(lines) => {
                if lines.len() > 5000 {
                    return Err(stale());
                }
                repo.prepare_lines(
                    &runner,
                    &observed.snapshot,
                    index,
                    staged,
                    hunk_index,
                    &lines,
                )?
            }
            None => repo.prepare_hunk(&runner, &observed.snapshot, index, staged, hunk_index)?,
        };
        let id = state.operation_id(match (line_selection, staged) {
            (true, true) => "unstage_lines",
            (true, false) => "stage_lines",
            (false, true) => "unstage_hunk",
            (false, false) => "stage_hunk",
        });
        let review = HunkReview {
            id: id.clone(),
            patch: plan.patch.clone(),
            rename_from: if staged {
                plan.file
                    .original_path
                    .as_ref()
                    .map(|path| String::from_utf8_lossy(path).into_owned())
            } else {
                None
            },
        };
        let mut plans = state.hunk_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, stored| stored.created.elapsed() < Duration::from_secs(600));
        if plans.len() >= 32 {
            return Err(Failure {
                kind: "Busy".into(),
                message:
                    "Too many pending hunk reviews. Close old reviews before preparing another."
                        .into(),
            });
        }
        plans.insert(
            id,
            StoredHunk {
                repo_id,
                plan,
                created: Instant::now(),
                line_selection,
            },
        );
        Ok(review)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn hunk_apply(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let stored = state.hunk_plans.lock().map_err(|_| internal())?.remove(&review_id).ok_or_else(stale)?;
        if stored.repo_id != repo_id || stored.created.elapsed() >= Duration::from_secs(600) { return Err(stale()); }
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state.repo_queue.acquire(&repo.common_dir, &Cancellation::default())?;
        let before = repo.snapshot(&runner)?;
        activity_storage::begin(&state, &review_id, match (stored.line_selection, stored.plan.staged) { (true, true) => "unstage_lines", (true, false) => "stage_lines", (false, true) => "unstage_hunk", (false, false) => "stage_hunk" }, &path.to_string_lossy(), Some(&repo_id), before.head.as_deref())?;
        let result = repo.apply_hunk(&runner, &stored.plan);
        state.snapshots.lock().map_err(|_| internal())?.invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let needs_review = after.as_ref().is_err() || after.as_ref().is_ok_and(|after| after.head != before.head || (result.is_err() && after != &before));
        let error_kind = result.as_ref().err().map(|error| format!("{:?}", error.kind));
        activity_storage::finish(&state, &review_id, if needs_review { "needs_review" } else if result.is_ok() { "completed" } else { "failed" }, after.as_ref().ok().and_then(|snapshot| snapshot.head.as_deref()), error_kind.as_deref(), Some(&repo_id))?;
        if needs_review { return Err(Failure { kind: "ReconciliationRequired".into(), message: "The hunk operation left unexpected changes or could not be inspected. Review Activity and staged changes before retrying.".into() }); }
        result.map_err(Into::into)
    }).await.map_err(|_| internal())?
}
#[tauri::command]
pub fn hunk_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.hunk_plans.lock().map_err(|_| internal())?;
    if plans
        .get(&review_id)
        .is_some_and(|stored| stored.repo_id == repo_id)
    {
        plans.remove(&review_id);
    }
    Ok(())
}
