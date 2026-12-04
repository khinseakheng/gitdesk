use crate::{activity_storage, internal, require_repository_trust, AppState, Reply};
use gitdesk_core::{remotes::RemoteChange, Cancellation, Repository};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    handle: String,
    name: String,
    url: String,
    editable: bool,
}
#[derive(Serialize)]
pub struct Inventory {
    revision: String,
    entries: Vec<Remote>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Add { name: String, url: String },
    Edit { handle: String, url: String },
    Remove { handle: String, confirmed: bool },
}
#[tauri::command]
pub async fn remotes_list(repo_id: String, state: State<'_, Arc<AppState>>) -> Reply<Inventory> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let inventory = repo.remotes(&runner)?;
        Ok(Inventory {
            revision: inventory.revision,
            entries: inventory
                .entries
                .into_iter()
                .map(|r| Remote {
                    handle: r.handle,
                    name: r.name,
                    url: r.url,
                    editable: r.editable,
                })
                .collect(),
        })
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn remote_change(
    repo_id: String,
    revision: String,
    change: Change,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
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
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("remote_config");
        activity_storage::begin(
            &state,
            &id,
            "remote_config",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let request = match &change {
            Change::Add { name, url } => RemoteChange::Add { name, url },
            Change::Edit { handle, url } => RemoteChange::Edit { handle, url },
            Change::Remove { handle, confirmed } => RemoteChange::Remove {
                handle,
                confirmed: *confirmed,
            },
        };
        let result = repo.change_remote(&runner, &revision, request);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[derive(Clone, Serialize)]
pub struct Authentication {
    pub host: String,
}
#[derive(Clone)]
pub struct FetchContext {
    repo_id: String,
    revision: String,
    handle: String,
    url: String,
    created: std::time::Instant,
}
struct SessionCredentials {
    url: String,
    username: String,
    password: String,
}
struct FetchRequest {
    repo_id: String,
    revision: String,
    handle: String,
    allow_system_helpers: bool,
    session: Option<SessionCredentials>,
}
#[tauri::command]
pub fn remote_fetch(
    repo_id: String,
    revision: String,
    handle: String,
    allow_system_helpers: bool,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<crate::Operation> {
    start_fetch(
        FetchRequest {
            repo_id,
            revision,
            handle,
            allow_system_helpers,
            session: None,
        },
        app,
        state,
    )
}
fn start_fetch(
    request: FetchRequest,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<crate::Operation> {
    let FetchRequest {
        repo_id,
        revision,
        handle,
        allow_system_helpers,
        session,
    } = request;
    use std::sync::atomic::Ordering;
    use tauri::Emitter;
    state.ensure_runtime()?;
    require_repository_trust(&state, &repo_id)?;
    let path = state.repo_path(&repo_id)?;
    let state = state.inner().clone();
    let runner = state.runner.frozen()?;
    let runner = if let Some(session) = session {
        runner.with_https_credentials(&session.url, &session.username, &session.password)?
    } else {
        runner
    };
    let id = state.operation_id("fetch");
    let status = crate::Operation {
        authentication: None,
        id: id.clone(),
        version: state.generation.fetch_add(1, Ordering::SeqCst),
        repo_id: Some(repo_id.clone()),
        worktree_id: Some(repo_id.clone()),
        progress: None,
        state: "running".into(),
        message: "Fetching remote branches…".into(),
        repo: None,
    };
    let cancel = Cancellation::default();
    {
        let mut operations = state.operations.lock().map_err(|_| internal())?;
        if operations
            .values()
            .filter(|o| o.status.state == "running")
            .count()
            >= 4
            || operations
                .values()
                .any(|o| o.status.repo_id.as_ref() == Some(&repo_id) && o.status.state == "running")
        {
            return Err(crate::Failure {
                kind: "Busy".into(),
                message: "Wait for active repository operations to finish.".into(),
            });
        }
        if operations.len() >= 64 {
            operations.retain(|_, o| o.status.state == "running");
        }
        operations.insert(
            id.clone(),
            crate::Running {
                fetch_context: None,
                cancel: cancel.clone(),
                status: status.clone(),
            },
        );
    }
    if let Err(error) = activity_storage::begin(
        &state,
        &id,
        "fetch",
        &path.to_string_lossy(),
        Some(&repo_id),
        None,
    ) {
        state.operations.lock().map_err(|_| internal())?.remove(&id);
        return Err(error);
    }
    std::thread::spawn(move || {
        let progress_state = state.clone();
        let progress_id = id.clone();
        let progress_app = app.clone();
        let progress = Arc::new(move |value: gitdesk_core::GitProgress| {
            let update = if let Ok(mut operations) = progress_state.operations.lock() {
                operations.get_mut(&progress_id).map(|running| {
                    running.status.version =
                        progress_state.generation.fetch_add(1, Ordering::SeqCst);
                    running.status.message = format!("{}: {}%", value.phase_name(), value.percent);
                    running.status.progress = Some(value.into());
                    running.status.clone()
                })
            } else {
                None
            };
            if let Some(update) = update {
                let _ = progress_app.emit("operation_progress", update);
            }
        });
        let mut challenge = None;
        let mut needs_review = false;
        let mut post_head = None;
        let result: Reply<()> = (|| {
            require_repository_trust(&state, &repo_id)?;
            let repo = Repository::open(&runner, &path)?;
            let _guard = state.repo_queue.acquire(&repo.common_dir, &cancel)?;
            let before = repo.snapshot(&runner)?;
            let target = repo.fetch_https_target(&runner, &revision, &handle).ok();
            let result = repo.fetch_remote_with_auth(
                &runner,
                &revision,
                &handle,
                &cancel,
                Some(progress),
                allow_system_helpers,
            );
            if result
                .as_ref()
                .err()
                .is_some_and(|e| e.kind == gitdesk_core::ErrorKind::Authentication)
            {
                if let Some(url) = target {
                    challenge = Some(FetchContext {
                        repo_id: repo_id.clone(),
                        revision: revision.clone(),
                        handle: handle.clone(),
                        url,
                        created: std::time::Instant::now(),
                    });
                }
            }
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
            let after = repo.snapshot(&runner);
            needs_review = after.as_ref().map_or(true, |after| {
                before.head != after.head
                    || before.branch != after.branch
                    || before.files != after.files
                    || (result.is_err() && before.references != after.references)
            });
            post_head = after.as_ref().ok().and_then(|s| s.head.clone());
            if needs_review {
                return Err(crate::Failure { kind: "ReconciliationRequired".into(), message: "Fetch returned with repository changes that need review. Inspect Activity before retrying.".into() });
            }
            result.map_err(Into::into)
        })();
        let error_kind = result.as_ref().err().map(|e| e.kind.as_str());
        let journal = activity_storage::finish(
            &state,
            &id,
            if needs_review {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else if cancel.is_cancelled() {
                "cancelled"
            } else {
                "failed"
            },
            post_head.as_deref(),
            error_kind,
            Some(&repo_id),
        );
        let result = journal.and(result);
        if needs_review
            || cancel.is_cancelled()
            || result
                .as_ref()
                .err()
                .is_none_or(|e| e.kind != "Authentication")
        {
            challenge = None;
        }
        let authentication = challenge
            .as_ref()
            .and_then(|context| gitdesk_core::https_auth::endpoint_host(&context.url).ok())
            .map(|host| Authentication { host });
        let status = crate::Operation {
            authentication,
            id: id.clone(),
            version: state.generation.fetch_add(1, Ordering::SeqCst),
            repo_id: Some(repo_id.clone()),
            worktree_id: Some(repo_id.clone()),
            progress: None,
            state: if result.is_ok() {
                "completed"
            } else if cancel.is_cancelled() {
                "cancelled"
            } else {
                "failed"
            }
            .into(),
            message: result
                .err()
                .map(|e| e.message)
                .unwrap_or_else(|| "Fetch completed. Remote branches are up to date.".into()),
            repo: None,
        };
        if let Ok(mut operations) = state.operations.lock() {
            if let Some(running) = operations.get_mut(&id) {
                running.fetch_context = challenge;
                running.status = status.clone();
            }
        }
        let _ = app.emit("operation_completed", status);
    });
    Ok(status)
}

fn retry_context(running: &crate::Running) -> Option<FetchContext> {
    running
        .fetch_context
        .as_ref()
        .filter(|context| {
            running.status.state == "failed"
                && context.created.elapsed() < std::time::Duration::from_secs(600)
        })
        .cloned()
}
#[tauri::command]
pub fn remote_fetch_sign_in(
    operation_id: String,
    username: String,
    password: String,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<crate::Operation> {
    let context = state
        .operations
        .lock()
        .map_err(|_| internal())?
        .get(&operation_id)
        .and_then(retry_context)
        .ok_or_else(|| crate::Failure {
            kind: "StaleAuthentication".into(),
            message: "Sign-in expired or was cancelled. Start Fetch again.".into(),
        })?;
    let result = start_fetch(
        FetchRequest {
            repo_id: context.repo_id,
            revision: context.revision,
            handle: context.handle,
            allow_system_helpers: false,
            session: Some(SessionCredentials {
                url: context.url,
                username,
                password,
            }),
        },
        app,
        state.clone(),
    )?;
    if let Some(running) = state
        .operations
        .lock()
        .map_err(|_| internal())?
        .get_mut(&operation_id)
    {
        running.fetch_context = None;
    }
    Ok(result)
}
#[tauri::command]
pub fn remote_fetch_cancel_sign_in(
    operation_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    if let Some(running) = state
        .operations
        .lock()
        .map_err(|_| internal())?
        .get_mut(&operation_id)
    {
        running.fetch_context = None;
    }
    Ok(())
}

#[cfg(test)]
mod auth_tests {
    use super::*;
    #[test]
    fn retry_requires_a_failed_unexpired_uncancelled_challenge() {
        let context = FetchContext {
            repo_id: "repo".into(),
            revision: "version".into(),
            handle: "remote-handle".into(),
            url: "https://example.invalid/repo".into(),
            created: std::time::Instant::now(),
        };
        let mut running = crate::Running {
            fetch_context: Some(context),
            cancel: Cancellation::default(),
            status: crate::Operation {
                authentication: Some(Authentication {
                    host: "example.invalid".into(),
                }),
                id: "fetch-1".into(),
                version: 1,
                repo_id: Some("repo".into()),
                worktree_id: Some("repo".into()),
                progress: None,
                state: "failed".into(),
                message: "Authentication required".into(),
                repo: None,
            },
        };
        assert_eq!(
            retry_context(&running).unwrap().url,
            "https://example.invalid/repo"
        );
        running.status.state = "running".into();
        assert!(retry_context(&running).is_none());
        running.status.state = "failed".into();
        running.fetch_context.as_mut().unwrap().created =
            std::time::Instant::now() - std::time::Duration::from_secs(601);
        assert!(retry_context(&running).is_none());
        running.fetch_context = None;
        assert!(retry_context(&running).is_none());
    }
}

#[derive(Serialize)]
pub struct PruneCandidate {
    id: String,
    name: String,
    oid: String,
}
pub struct StoredPrune {
    repo_id: String,
    plan: gitdesk_core::remotes::PrunePlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrunePreview {
    review_id: String,
    remote: String,
    candidates: Vec<PruneCandidate>,
}
#[tauri::command]
pub async fn remote_prune_preview(
    repo_id: String,
    revision: String,
    handle: String,
    allow_system_helpers: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<PrunePreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let plan = repo.prepare_prune(&runner, &revision, &handle, allow_system_helpers)?;
        let review_id = state.operation_id("prune_review");
        let response = PrunePreview {
            review_id: review_id.clone(),
            remote: plan.preview.remote.clone(),
            candidates: plan
                .preview
                .candidates
                .iter()
                .cloned()
                .map(|(name, oid)| PruneCandidate {
                    id: name.iter().map(|b| format!("{b:02x}")).collect(),
                    name: match std::str::from_utf8(&name) {
                        Ok(name) => name.to_owned(),
                        Err(_) => name
                            .iter()
                            .map(|b| {
                                if b.is_ascii_graphic() {
                                    (*b as char).to_string()
                                } else {
                                    format!("\\x{b:02x}")
                                }
                            })
                            .collect(),
                    },
                    oid,
                })
                .collect(),
        };
        let mut plans = state.prune_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, value| {
            value.repo_id != repo_id
                && value.created.elapsed() < std::time::Duration::from_secs(600)
        });
        if plans.len() >= 32 {
            return Err(crate::Failure {
                kind: "Busy".into(),
                message: "Too many prune reviews. Close old reviews and try again later.".into(),
            });
        }
        plans.insert(
            review_id,
            StoredPrune {
                repo_id,
                plan,
                created: std::time::Instant::now(),
            },
        );
        Ok(response)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn remote_prune_apply(
    repo_id: String,
    review_id: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<usize> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        if !confirmed {
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm removal of the reviewed local tracking references.".into(),
            });
        }
        let mut plans = state.prune_plans.lock().map_err(|_| internal())?;
        let stored = plans
            .get(&review_id)
            .filter(|p| {
                p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
            })
            .ok_or_else(|| crate::Failure {
                kind: "StaleReview".into(),
                message: "Prune review expired or changed. Preview again.".into(),
            })?;
        let count = stored.plan.preview.candidates.len();
        let stored = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("remote_prune");
        activity_storage::begin(
            &state,
            &id,
            "remote_prune",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.apply_prune(&runner, &stored.plan, confirmed);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let unexpected = after.as_ref().map_or(true, |after| {
            (result.is_err() && after != &before)
                || after.head != before.head
                || after.branch != before.branch
                || after.files != before.files
        });
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        activity_storage::finish(
            &state,
            &id,
            if unexpected {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        if unexpected {
            return Err(crate::Failure {
                kind: "ReconciliationRequired".into(),
                message: "Prune requires review. Inspect Activity before retrying.".into(),
            });
        }
        result.map_err(crate::Failure::from)?;
        Ok(count)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub fn remote_prune_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.prune_plans.lock().map_err(|_| internal())?;
    if plans
        .get(&review_id)
        .is_some_and(|plan| plan.repo_id == repo_id)
    {
        plans.remove(&review_id);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullPreview {
    source_id: String,
    review_id: Option<String>,
    branch: String,
    upstream: String,
    head: String,
    target: String,
    ahead: u64,
    behind: u64,
    dirty: bool,
    filters_disabled: bool,
}
#[tauri::command]
pub async fn remote_pull_preview(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<PullPreview> {
    comparison_preview(repo_id, state, true).await
}
#[tauri::command]
pub async fn remote_push_preview(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<PullPreview> {
    comparison_preview(repo_id, state, false).await
}
async fn comparison_preview(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
    allow_pull_review: bool,
) -> Reply<PullPreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let source_id = repo.pull_fetch_target(&runner)?.source_id;
        let before = repo.snapshot(&runner)?;
        let fail = || crate::Failure {
            kind: "Unavailable".into(),
            message:
                "Select a local branch with an existing fetched upstream before comparing with its upstream."
                    .into(),
        };
        let branch = before
            .references
            .iter()
            .find(|r| r.kind == gitdesk_core::refs::RefKind::Local && r.current)
            .ok_or_else(fail)?;
        let upstream = branch.upstream.as_ref().ok_or_else(fail)?;
        let target = before
            .references
            .iter()
            .find(|r| &r.name == upstream)
            .and_then(|r| r.oid.as_ref())
            .ok_or_else(fail)?;
        let tracking = repo
            .branch_tracking(&runner, &before)?
            .into_iter()
            .find(|r| r.name == branch.name && !r.gone)
            .ok_or_else(fail)?;
        if repo.snapshot(&runner)? != before || repo.pull_fetch_target(&runner)?.source_id != source_id {
            return Err(crate::Failure { kind: "StaleReview".into(), message: "Repository changed during comparison. Try again.".into() });
        }
        let eligible = allow_pull_review
            && tracking.ahead == Some(0)
            && tracking.behind.is_some_and(|n| n > 0)
            && before.files.is_empty()
            && !before.filters_disabled;
        let review_id = eligible.then(|| state.operation_id("pull_review"));
        if let Some(id) = &review_id {
            let mut plans = state.pull_plans.lock().map_err(|_| internal())?;
            plans.retain(|_, p| {
                p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
            });
            if plans.len() >= 32 {
                return Err(internal());
            }
            plans.insert(
                id.clone(),
                StoredPull {
                    repo_id: repo_id.clone(),
                    snapshot: before.clone(),
                    created: std::time::Instant::now(),
                },
            );
        }
        Ok(PullPreview {
            source_id,
            review_id,
            branch: String::from_utf8_lossy(branch.short_name()).into_owned(),
            upstream: String::from_utf8_lossy(upstream).into_owned(),
            head: before.head.clone().ok_or_else(fail)?,
            target: target.clone(),
            ahead: tracking.ahead.ok_or_else(fail)?,
            behind: tracking.behind.ok_or_else(fail)?,
            dirty: !before.files.is_empty(),
            filters_disabled: before.filters_disabled,
        })
    })
    .await
    .map_err(|_| internal())?
}

pub struct StoredPull {
    repo_id: String,
    snapshot: gitdesk_core::Snapshot,
    created: std::time::Instant,
}
#[tauri::command]
pub async fn remote_pull_apply(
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
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm the fast-forward first.".into(),
            });
        }
        let mut plans = state.pull_plans.lock().map_err(|_| internal())?;
        if !plans.get(&review_id).is_some_and(|p| {
            p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        }) {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Pull review expired. Preview again.".into(),
            });
        }
        let plan = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("fast_forward");
        activity_storage::begin(
            &state,
            &id,
            "fast_forward",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.fast_forward_upstream(&runner, &plan.snapshot, confirmed);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let needs_review = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &before);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        activity_storage::finish(
            &state,
            &id,
            if needs_review {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub fn remote_pull_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.pull_plans.lock().map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}

pub struct StoredPush {
    repo_id: String,
    plan: gitdesk_core::remotes::PushPlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushReview {
    creates_branch: bool,
    sets_upstream: bool,
    local_branch: String,
    url: String,
    review_id: String,
    remote: String,
    destination: String,
    source: String,
    expected_remote: String,
}
#[tauri::command]
pub async fn remote_push_review(
    repo_id: String,
    allow_system_helpers: bool,
    publication: Option<PublicationRequest>,
    reference_handle: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Reply<PushReview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        if publication.is_some() && reference_handle.is_some() {
            return Err(crate::Failure {
                kind: "InvalidInput".into(),
                message: "Choose publication or a selected tracked branch.".into(),
            });
        }
        let plan = if let Some(request) = publication {
            repo.prepare_publication(
                &runner,
                gitdesk_core::remotes::Publication {
                    source_id: Some(&request.source_id),
                    revision: &request.revision,
                    handle: &request.handle,
                    branch: &request.branch,
                    set_upstream: request.set_upstream,
                    allow_system_helpers,
                },
            )?
        } else if let Some(handle) = reference_handle {
            let stale = || crate::Failure {
                kind: "StaleSnapshot".into(),
                message: "Branch selection changed. Refresh and choose it again.".into(),
            };
            let (version, index) =
                crate::branch_commands::parse_ref_handle(&handle).ok_or_else(stale)?;
            let snapshot = repo.snapshot(&runner)?;
            let (observed, _) = state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .observe(&repo, snapshot);
            if observed.generation != version {
                return Err(stale());
            }
            repo.prepare_branch_push(&runner, &observed.snapshot, index, allow_system_helpers)?
        } else {
            repo.prepare_push_with_helpers(&runner, allow_system_helpers)?
        };
        let id = state.operation_id("push_review");
        let review = PushReview {
            creates_branch: Repository::publication_details(&plan).is_some(),
            sets_upstream: Repository::publication_details(&plan).is_some_and(|(_, set)| set),
            local_branch: plan.local_branch.clone(),
            url: plan.url.clone(),
            review_id: id.clone(),
            remote: plan.remote.clone(),
            destination: plan.destination.clone(),
            source: plan.source.clone(),
            expected_remote: plan.expected_remote.clone(),
        };
        let mut plans = state.push_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, p| {
            p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        });
        if plans.len() >= 32 {
            return Err(internal());
        }
        plans.insert(
            id,
            StoredPush {
                repo_id,
                plan,
                created: std::time::Instant::now(),
            },
        );
        Ok(review)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn remote_push_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.push_plans.lock().map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}
#[tauri::command]
pub async fn remote_push_apply(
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
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm the push destination first.".into(),
            });
        }
        let mut plans = state.push_plans.lock().map_err(|_| internal())?;
        if !plans.get(&review_id).is_some_and(|p| {
            p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        }) {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Push review expired. Review again.".into(),
            });
        }
        let stored = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("push");
        activity_storage::begin(
            &state,
            &id,
            "push",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.apply_push(&runner, &stored.plan, true);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        // A transport failure may occur after the server accepted an update.
        // Never retry automatically or claim that a remote mutation was rolled back.
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullFetch {
    operation: crate::Operation,
    source_id: String,
}
#[tauri::command]
pub async fn remote_pull_fetch(
    repo_id: String,
    allow_system_helpers: bool,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<PullFetch> {
    state.ensure_runtime()?;
    let shared = state.inner().clone();
    let selected = repo_id.clone();
    let target = tauri::async_runtime::spawn_blocking(move || -> Reply<_> {
        require_repository_trust(&shared, &selected)?;
        let runner = shared.runner.frozen()?;
        let repo = Repository::open(&runner, &shared.repo_path(&selected)?)?;
        let _guard = shared
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&shared, &selected)?;
        Ok(repo.pull_fetch_target(&runner)?)
    })
    .await
    .map_err(|_| internal())??;
    let operation = start_fetch(
        FetchRequest {
            repo_id,
            revision: target.revision,
            handle: target.handle,
            allow_system_helpers,
            session: None,
        },
        app,
        state,
    )?;
    Ok(PullFetch {
        operation,
        source_id: target.source_id,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublicationRequest {
    source_id: String,
    revision: String,
    handle: String,
    branch: String,
    set_upstream: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushContext {
    source_id: String,
    needs_publication: bool,
    branch: String,
}
#[tauri::command]
pub async fn remote_push_context(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<PushContext> {
    let shared = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&shared, &repo_id)?;
        let runner = shared.runner.frozen()?;
        let repo = Repository::open(&runner, &shared.repo_path(&repo_id)?)?;
        let _guard = shared
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let snapshot = repo.snapshot(&runner)?;
        let branch = snapshot
            .references
            .iter()
            .find(|r| r.current && r.kind == gitdesk_core::refs::RefKind::Local)
            .filter(|r| r.oid.is_some() && !repo.bare)
            .ok_or_else(|| crate::Failure {
                kind: "Unavailable".into(),
                message: "Choose a committed local working branch to push.".into(),
            })?;
        let source_id = repo.push_source_id(&runner)?;
        if repo.snapshot(&runner)? != snapshot {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Source changed. Try Push again.".into(),
            });
        }
        Ok(PushContext {
            source_id,
            needs_publication: branch.upstream.is_none(),
            branch: String::from_utf8_lossy(branch.short_name()).into_owned(),
        })
    })
    .await
    .map_err(|_| internal())?
}

pub struct StoredRemoteDelete {
    repo_id: String,
    plan: gitdesk_core::remotes::RemoteDeletePlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDeletePreview {
    review_id: String,
    remote: String,
    destination: String,
    url: String,
    oid: String,
}
#[tauri::command]
pub async fn remote_delete_preview(
    repo_id: String,
    reference_handle: String,
    allow_system_helpers: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<RemoteDeletePreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || crate::Failure {
            kind: "StaleSnapshot".into(),
            message: "Branch selection changed. Refresh and select it again.".into(),
        };
        let (version, index) =
            crate::branch_commands::parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let plan =
            repo.prepare_remote_delete(&runner, &observed.snapshot, index, allow_system_helpers)?;
        let id = state.operation_id("remote_delete_review");
        let response = RemoteDeletePreview {
            review_id: id.clone(),
            remote: plan.remote.clone(),
            destination: plan.destination.clone(),
            url: plan.url.clone(),
            oid: plan.oid.clone(),
        };
        let mut plans = state.remote_delete_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, p| {
            p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        });
        if plans.len() >= 32 {
            return Err(internal());
        }
        plans.insert(
            id,
            StoredRemoteDelete {
                repo_id,
                plan,
                created: std::time::Instant::now(),
            },
        );
        Ok(response)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn remote_delete_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.remote_delete_plans.lock().map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}
#[tauri::command]
pub async fn remote_delete_apply(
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
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm remote deletion first.".into(),
            });
        }
        let mut plans = state.remote_delete_plans.lock().map_err(|_| internal())?;
        if !plans.get(&review_id).is_some_and(|p| {
            p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        }) {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Remote deletion review expired. Review again.".into(),
            });
        }
        let stored = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("remote_branch_delete");
        activity_storage::begin(
            &state,
            &id,
            "remote_branch_delete",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.apply_remote_delete(&runner, &stored.plan, true);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        // A transport failure may occur after the server accepted an update.
        // Never retry automatically or claim that a remote mutation was rolled back.
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

pub struct StoredTagPush {
    repo_id: String,
    plan: gitdesk_core::remotes::TagPushPlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagPushPreview {
    review_id: String,
    remote: String,
    url: String,
    destination: String,
    oid: String,
    object_type: String,
    already_published: bool,
}
#[tauri::command]
pub async fn tag_push_preview(
    repo_id: String,
    reference_handle: String,
    revision: String,
    remote_handle: String,
    allow_system_helpers: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<TagPushPreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || crate::Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and choose it again.".into(),
        };
        let (version, index) =
            crate::branch_commands::parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let plan = repo.prepare_tag_push(
            &runner,
            &observed.snapshot,
            index,
            gitdesk_core::remotes::TagDestination {
                revision: &revision,
                handle: &remote_handle,
                allow_system_helpers,
            },
        )?;
        let id = state.operation_id("tag_push_review");
        let response = TagPushPreview {
            review_id: id.clone(),
            remote: plan.remote.clone(),
            url: plan.url.clone(),
            destination: plan.destination.clone(),
            oid: plan.oid.clone(),
            object_type: plan.object_type.clone(),
            already_published: plan.already_published,
        };
        let mut plans = state.tag_push_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, p| {
            p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        });
        if plans.len() >= 32 {
            return Err(internal());
        }
        plans.insert(
            id,
            StoredTagPush {
                repo_id,
                plan,
                created: std::time::Instant::now(),
            },
        );
        Ok(response)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn tag_push_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.tag_push_plans.lock().map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}
#[tauri::command]
pub async fn tag_push_apply(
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
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm tag publication first.".into(),
            });
        }
        let mut plans = state.tag_push_plans.lock().map_err(|_| internal())?;
        if !plans.get(&review_id).is_some_and(|p| {
            p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        }) {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Tag publication review expired. Review again.".into(),
            });
        }
        let stored = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("tag_push");
        activity_storage::begin(
            &state,
            &id,
            "tag_push",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.apply_tag_push(&runner, &stored.plan, true);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        // A transport failure may occur after the server accepted an update.
        // Never retry automatically or claim that a remote mutation was rolled back.
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

pub struct StoredRemoteTagDelete {
    repo_id: String,
    plan: gitdesk_core::remotes::RemoteTagDeletePlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTagDeletePreview {
    review_id: String,
    remote: String,
    url: String,
    destination: String,
    oid: String,
    local_oid: Option<String>,
}
#[tauri::command]
pub async fn remote_tag_delete_preview(
    repo_id: String,
    reference_handle: String,
    revision: String,
    remote_handle: String,
    allow_system_helpers: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<RemoteTagDeletePreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || crate::Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and choose it again.".into(),
        };
        let (version, index) =
            crate::branch_commands::parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let plan = repo.prepare_remote_tag_delete(
            &runner,
            &observed.snapshot,
            index,
            gitdesk_core::remotes::TagDestination {
                revision: &revision,
                handle: &remote_handle,
                allow_system_helpers,
            },
        )?;
        store_remote_tag_delete(&state, repo_id, plan)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn remote_tag_delete_cancel(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state
        .remote_tag_delete_plans
        .lock()
        .map_err(|_| internal())?;
    if plans.get(&review_id).is_some_and(|p| p.repo_id == repo_id) {
        plans.remove(&review_id);
    }
    Ok(())
}
#[tauri::command]
pub async fn remote_tag_delete_apply(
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
            return Err(crate::Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm remote tag deletion first.".into(),
            });
        }
        let mut plans = state
            .remote_tag_delete_plans
            .lock()
            .map_err(|_| internal())?;
        if !plans.get(&review_id).is_some_and(|p| {
            p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        }) {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Remote tag deletion review expired. Review again.".into(),
            });
        }
        let stored = plans.remove(&review_id).ok_or_else(internal)?;
        drop(plans);
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let id = state.operation_id("remote_tag_delete");
        activity_storage::begin(
            &state,
            &id,
            "remote_tag_delete",
            &path.to_string_lossy(),
            Some(&repo_id),
            before.head.as_deref(),
        )?;
        let result = repo.apply_remote_tag_delete(&runner, &stored.plan, true);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let after = repo.snapshot(&runner);
        let kind = result.as_ref().err().map(|e| format!("{:?}", e.kind));
        // A transport failure may occur after the server accepted an update.
        // Never retry automatically or claim that a remote mutation was rolled back.
        activity_storage::finish(
            &state,
            &id,
            if result.is_ok() {
                "completed"
            } else {
                "needs_review"
            },
            after.as_ref().ok().and_then(|s| s.head.as_deref()),
            kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

fn store_remote_tag_delete(
    state: &AppState,
    repo_id: String,
    plan: gitdesk_core::remotes::RemoteTagDeletePlan,
) -> Reply<RemoteTagDeletePreview> {
    let id = state.operation_id("remote_tag_delete_review");
    let response = RemoteTagDeletePreview {
        review_id: id.clone(),
        remote: plan.remote.clone(),
        url: plan.url.clone(),
        destination: plan.destination.clone(),
        oid: plan.oid.clone(),
        local_oid: plan.local_oid.clone(),
    };
    let mut plans = state
        .remote_tag_delete_plans
        .lock()
        .map_err(|_| internal())?;
    plans.retain(|_, p| {
        p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
    });
    if plans.len() >= 32 {
        return Err(internal());
    }
    plans.insert(
        id,
        StoredRemoteTagDelete {
            repo_id,
            plan,
            created: std::time::Instant::now(),
        },
    );
    Ok(response)
}

pub struct StoredRemoteTags {
    repo_id: String,
    inventory: gitdesk_core::remotes::RemoteTagsInventory,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTagEntry {
    handle: String,
    name: String,
    oid: String,
    local_oid: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTags {
    inventory_id: String,
    remote: String,
    url: String,
    entries: Vec<ServerTagEntry>,
}
#[tauri::command]
pub async fn remote_tags_list(
    repo_id: String,
    revision: String,
    remote_handle: String,
    allow_system_helpers: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<ServerTags> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let snapshot = repo.snapshot(&runner)?;
        let inventory = repo.remote_tags(
            &runner,
            &snapshot,
            gitdesk_core::remotes::TagDestination {
                revision: &revision,
                handle: &remote_handle,
                allow_system_helpers,
            },
        )?;
        let id = state.operation_id("remote_tags_inventory");
        let response = ServerTags {
            inventory_id: id.clone(),
            remote: inventory.remote.clone(),
            url: inventory.url.clone(),
            entries: inventory
                .entries
                .iter()
                .enumerate()
                .map(|(i, tag)| ServerTagEntry {
                    handle: format!("server-tag:{i}"),
                    name: tag
                        .name
                        .strip_prefix("refs/tags/")
                        .unwrap_or(&tag.name)
                        .into(),
                    oid: tag.oid.clone(),
                    local_oid: tag.local_oid.clone(),
                })
                .collect(),
        };
        let mut inventories = state
            .remote_tag_inventories
            .lock()
            .map_err(|_| internal())?;
        inventories.retain(|_, p| {
            p.repo_id != repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
        });
        if inventories.len() >= 32 {
            return Err(internal());
        }
        inventories.insert(
            id,
            StoredRemoteTags {
                repo_id,
                inventory,
                created: std::time::Instant::now(),
            },
        );
        Ok(response)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub fn remote_tags_cancel(
    repo_id: String,
    inventory_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut inventories = state
        .remote_tag_inventories
        .lock()
        .map_err(|_| internal())?;
    if inventories
        .get(&inventory_id)
        .is_some_and(|p| p.repo_id == repo_id)
    {
        inventories.remove(&inventory_id);
    }
    Ok(())
}
#[tauri::command]
pub async fn remote_tag_inventory_preview(
    repo_id: String,
    inventory_id: String,
    tag_handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<RemoteTagDeletePreview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let index = tag_handle
            .strip_prefix("server-tag:")
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(internal)?;
        let inventory = {
            let inventories = state
                .remote_tag_inventories
                .lock()
                .map_err(|_| internal())?;
            inventories
                .get(&inventory_id)
                .filter(|p| {
                    p.repo_id == repo_id
                        && p.created.elapsed() < std::time::Duration::from_secs(600)
                })
                .ok_or_else(|| crate::Failure {
                    kind: "StaleReview".into(),
                    message: "Server tag inventory expired. Reload server tags.".into(),
                })?
                .inventory
                .clone()
        };
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let plan = repo.prepare_inventory_tag_delete(&runner, &inventory, index)?;
        // Cancel/refresh during the transport read must invalidate this response.
        if !state
            .remote_tag_inventories
            .lock()
            .map_err(|_| internal())?
            .get(&inventory_id)
            .is_some_and(|p| {
                p.repo_id == repo_id && p.created.elapsed() < std::time::Duration::from_secs(600)
            })
        {
            return Err(crate::Failure {
                kind: "StaleReview".into(),
                message: "Server tag inventory was replaced. Reload server tags.".into(),
            });
        }
        store_remote_tag_delete(&state, repo_id, plan)
    })
    .await
    .map_err(|_| internal())?
}
