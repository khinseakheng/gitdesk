use crate::{activity_storage, internal, require_repository_trust, AppState, Failure, Reply};
use gitdesk_core::{Cancellation, Repository};
use std::sync::Arc;
use tauri::State;
pub(crate) fn parse_ref_handle(handle: &str) -> Option<(u64, usize)> {
    let raw = handle.strip_prefix("ref:")?;
    let (version, index) = raw.split_once(':')?;
    Some((version.parse().ok()?, index.parse().ok()?))
}
enum Request {
    CreateFromTag {
        handle: String,
        commit: String,
        name: String,
        switch: bool,
    },
    DetachTag {
        handle: String,
        commit: String,
        confirmed: bool,
    },
    Detach {
        version: u64,
        oid: String,
        confirmed: bool,
    },
    Delete {
        handle: String,
        confirmed: bool,
    },
    Rename {
        handle: String,
        name: String,
    },
    Create {
        version: u64,
        name: String,
        start: String,
        switch: bool,
    },
    Switch {
        handle: String,
    },
    SetUpstream {
        handle: String,
        remote_handle: String,
    },
    UnsetUpstream {
        handle: String,
    },
}
async fn perform(repo_id: String, request: Request, state: State<'_, Arc<AppState>>) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state.repo_queue.acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let before = repo.snapshot(&runner)?;
        let (observed, _) = state.snapshots.lock().map_err(|_| internal())?.observe(&repo, before);
        let stale = || Failure { kind: "StaleSnapshot".into(), message: "Repository references changed. Refresh and choose the branch again.".into() };
        let (version, reference_index) = match &request {
            Request::Create { version, .. } | Request::Detach { version, .. } => (*version, None),
            Request::CreateFromTag { handle, .. } | Request::DetachTag { handle, .. } | Request::Switch { handle } | Request::Rename { handle, .. } | Request::Delete { handle, .. } | Request::UnsetUpstream { handle } => {
                let (version, index) = parse_ref_handle(handle).ok_or_else(stale)?;
                (version, Some(index))
            }
            Request::SetUpstream { handle, remote_handle } => {
                let (version, index) = parse_ref_handle(handle).ok_or_else(stale)?;
                let (remote_version, _) = parse_ref_handle(remote_handle).ok_or_else(stale)?;
                if remote_version != version { return Err(stale()); }
                (version, Some(index))
            }
        };
        if version != observed.generation { return Err(stale()); }
        let tag_target = match &request {
            Request::CreateFromTag { commit, .. } | Request::DetachTag { commit, .. } => {
                let target = repo.tag_commit_target(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?)?;
                if commit != &target.commit_oid { return Err(stale()); }
                Some(target)
            }
            _ => None,
        };
        let mut expected_after = None;
        let (kind, target, switching) = match &request {
            Request::CreateFromTag { name, switch, .. } => ("branch_create", Some((format!("refs/heads/{name}").into_bytes(), tag_target.as_ref().ok_or_else(stale)?.commit_oid.clone())), *switch),
            Request::DetachTag { .. } => ("branch_switch", Some((Vec::new(), tag_target.as_ref().ok_or_else(stale)?.commit_oid.clone())), true),
            Request::Detach { oid, .. } => ("branch_switch", Some((Vec::new(), oid.to_lowercase())), true),
            Request::Create { name, start, switch, .. } => ("branch_create", Some((format!("refs/heads/{name}").into_bytes(), start.to_lowercase())), *switch),
            Request::Rename { name, .. } => {
                let old = observed.snapshot.references.get(reference_index.ok_or_else(stale)?).ok_or_else(stale)?;
                ("branch_rename", old.oid.clone().map(|oid| (format!("refs/heads/{name}").into_bytes(), oid)), old.current)
            }
            Request::Delete { .. } => {
                let old = observed.snapshot.references.get(reference_index.ok_or_else(stale)?).ok_or_else(stale)?;
                ("branch_delete", old.oid.clone().map(|oid| (old.name.clone(), oid)), false)
            }
            Request::Switch { .. } => {
                let target = observed.snapshot.references.get(reference_index.ok_or_else(stale)?).ok_or_else(stale)?;
                ("branch_switch", target.oid.clone().map(|oid| (target.name.clone(), oid)), true)
            }
            Request::SetUpstream { remote_handle, .. } => {
                let local_index = reference_index.ok_or_else(stale)?;
                let (_, remote_index) = parse_ref_handle(remote_handle).ok_or_else(stale)?;
                let local = observed.snapshot.references.get(local_index).ok_or_else(stale)?;
                let remote = observed.snapshot.references.get(remote_index).ok_or_else(stale)?;
                let mut expected = observed.snapshot.clone();
                expected.references[local_index].upstream = Some(remote.name.clone());
                expected_after = Some(expected);
                ("branch_upstream", Some((local.name.clone(), local.oid.clone().unwrap_or_default())), false)
            }
            Request::UnsetUpstream { .. } => {
                let local_index = reference_index.ok_or_else(stale)?;
                let local = observed.snapshot.references.get(local_index).ok_or_else(stale)?;
                let mut expected = observed.snapshot.clone();
                expected.references[local_index].upstream = None;
                expected_after = Some(expected);
                ("branch_upstream", Some((local.name.clone(), local.oid.clone().unwrap_or_default())), false)
            }
        };
        let id = state.operation_id(kind);
        activity_storage::begin(&state, &id, kind, &path.to_string_lossy(), Some(&repo_id), observed.snapshot.head.as_deref())?;
        let result = match &request {
            Request::CreateFromTag { name, switch, .. } => repo.create_branch_from_tag(&runner, tag_target.as_ref().ok_or_else(stale)?, name, *switch),
            Request::DetachTag { confirmed, .. } => repo.checkout_tag(&runner, tag_target.as_ref().ok_or_else(stale)?, *confirmed),
            Request::Detach { oid, confirmed, .. } => repo.checkout_commit(&runner, &observed.snapshot, oid, *confirmed),
            Request::Create { name, start, switch, .. } => repo.create_branch(&runner, &observed.snapshot, name, start, *switch),
            Request::Rename { name, .. } => repo.rename_branch(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?, name),
            Request::Delete { confirmed, .. } => repo.delete_branch(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?, *confirmed),
            Request::Switch { .. } => repo.switch_branch(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?),
            Request::SetUpstream { remote_handle, .. } => {
                let (_, index) = parse_ref_handle(remote_handle).ok_or_else(stale)?;
                repo.set_branch_upstream(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?, index)
            }
            Request::UnsetUpstream { .. } => repo.unset_branch_upstream(&runner, &observed.snapshot, reference_index.ok_or_else(stale)?),
        };
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state.snapshots.lock().map_err(|_| internal())?.invalidate_common(&repo.common_dir);
        }
        let unexpected = match &after {
            Err(_) => true,
            Ok(after) if result.is_err() => after != &observed.snapshot,
            Ok(after) if expected_after.as_ref().is_some_and(|expected| after != expected) => true,
            Ok(_) if expected_after.is_some() => false,
            Ok(after) if matches!(request, Request::Delete { .. }) => {
                after.head != observed.snapshot.head || after.branch != observed.snapshot.branch || after.files != observed.snapshot.files
                || target.as_ref().is_none_or(|(name, _)| after.references.iter().any(|reference| &reference.name == name))
            }
            Ok(after) if matches!(request, Request::Rename { .. }) => {
                let old = &observed.snapshot.references[reference_index.ok_or_else(stale)?];
                after.head != observed.snapshot.head || after.files != observed.snapshot.files
                || after.references.iter().any(|reference| reference.name == old.name)
                || !target.as_ref().is_some_and(|(name, oid)| after.references.iter().any(|reference| &reference.name == name && reference.oid.as_ref() == Some(oid) && reference.current == old.current))
            }
            Ok(after) if matches!(request, Request::Detach { .. } | Request::DetachTag { .. }) => after.branch != "(detached)" || after.head.as_ref() != target.as_ref().map(|(_, oid)| oid),
            Ok(after) if switching => !target.as_ref().is_some_and(|(name, oid)| after.references.iter().any(|reference| reference.current && &reference.name == name && reference.oid.as_ref() == Some(oid))),
            Ok(after) => after.head != observed.snapshot.head || after.branch != observed.snapshot.branch || !target.as_ref().is_some_and(|(name, oid)| after.references.iter().any(|reference| &reference.name == name && reference.oid.as_ref() == Some(oid))),
        };
        let error_kind = result.as_ref().err().map(|error| format!("{:?}", error.kind));
        activity_storage::finish(&state, &id, if unexpected { "needs_review" } else if result.is_ok() { "completed" } else { "failed" }, after.as_ref().ok().and_then(|snapshot| snapshot.head.as_deref()), error_kind.as_deref(), Some(&repo_id))?;
        if unexpected { return Err(Failure { kind: "ReconciliationRequired".into(), message: "Branch operation finished with unexpected repository changes or could not be inspected. Review Activity and repository state before retrying.".into() }); }
        result.map_err(Into::into)
    }).await.map_err(|_| internal())?
}
#[tauri::command]
pub async fn branch_create(
    repo_id: String,
    version: u64,
    name: String,
    start_oid: String,
    switch: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(
        repo_id,
        Request::Create {
            version,
            name,
            start: start_oid,
            switch,
        },
        state,
    )
    .await
}
#[tauri::command]
pub async fn branch_switch(
    repo_id: String,
    handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(repo_id, Request::Switch { handle }, state).await
}

#[tauri::command]
pub async fn branch_rename(
    repo_id: String,
    handle: String,
    name: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(repo_id, Request::Rename { handle, name }, state).await
}

#[tauri::command]
pub async fn branch_delete(
    repo_id: String,
    handle: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(repo_id, Request::Delete { handle, confirmed }, state).await
}

#[tauri::command]
pub async fn branch_set_upstream(
    repo_id: String,
    handle: String,
    remote_handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(
        repo_id,
        Request::SetUpstream {
            handle,
            remote_handle,
        },
        state,
    )
    .await
}

#[tauri::command]
pub async fn branch_unset_upstream(
    repo_id: String,
    handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(repo_id, Request::UnsetUpstream { handle }, state).await
}

#[cfg(test)]
mod tests {
    use super::parse_ref_handle;

    #[test]
    fn reference_handles_keep_generation_and_index_opaque() {
        assert_eq!(parse_ref_handle("ref:42:7"), Some((42, 7)));
        assert_eq!(parse_ref_handle("ref:0:0"), Some((0, 0)));
        for invalid in ["42:7", "ref:x:7", "ref:42:-1", "ref:42:7:extra"] {
            assert_eq!(parse_ref_handle(invalid), None);
        }
    }
}

#[tauri::command]
pub async fn commit_checkout(
    repo_id: String,
    version: u64,
    oid: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(
        repo_id,
        Request::Detach {
            version,
            oid,
            confirmed,
        },
        state,
    )
    .await
}

#[tauri::command]
pub async fn tag_create_lightweight(
    repo_id: String,
    version: u64,
    name: String,
    oid: String,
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
        require_repository_trust(&state, &repo_id)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(Failure {
                kind: "StaleSnapshot".into(),
                message: "Repository changed. Reopen tag creation at the selected commit.".into(),
            });
        }
        let id = state.operation_id("tag_create");
        activity_storage::begin(
            &state,
            &id,
            "tag_create",
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result = repo.create_lightweight_tag(&runner, &observed.snapshot, &name, &oid);
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let unexpected = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &observed.snapshot);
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
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_create_annotated(
    repo_id: String,
    version: u64,
    name: String,
    oid: String,
    message: String,
    identity: String,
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
        require_repository_trust(&state, &repo_id)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(Failure {
                kind: "StaleSnapshot".into(),
                message: "Repository changed. Reopen tag creation at the selected commit.".into(),
            });
        }
        let id = state.operation_id("tag_create");
        activity_storage::begin(
            &state,
            &id,
            "tag_create",
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result = repo.create_annotated_tag(
            &runner,
            &observed.snapshot,
            &name,
            &oid,
            gitdesk_core::TagAnnotation {
                message: &message,
                identity: &identity,
            },
        );
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let unexpected = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &observed.snapshot);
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
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_identity(repo_id: String, state: State<'_, Arc<AppState>>) -> Reply<String> {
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
        repo.tagger_identity(&runner).map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_delete_local(
    repo_id: String,
    reference_handle: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        if !confirmed {
            return Err(Failure {
                kind: "ConfirmationRequired".into(),
                message: "Confirm local tag deletion first.".into(),
            });
        }
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and select it again.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let id = state.operation_id("tag_delete");
        activity_storage::begin(
            &state,
            &id,
            "tag_delete",
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result = repo.delete_local_tag(&runner, &observed.snapshot, index, true);
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let unexpected = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &observed.snapshot);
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
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagTargetPreview {
    name: String,
    tag_oid: String,
    commit_oid: String,
}
#[tauri::command]
pub async fn tag_target_preview(
    repo_id: String,
    reference_handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<TagTargetPreview> {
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
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and choose the tag again.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if version != observed.generation {
            return Err(stale());
        }
        let target = repo.tag_commit_target(&runner, &observed.snapshot, index)?;
        let display = String::from_utf8_lossy(&target.name);
        Ok(TagTargetPreview {
            name: display
                .strip_prefix("refs/tags/")
                .unwrap_or(&display)
                .into(),
            tag_oid: target.tag_oid,
            commit_oid: target.commit_oid,
        })
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
pub async fn tag_branch_create(
    repo_id: String,
    reference_handle: String,
    commit_oid: String,
    name: String,
    switch: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(
        repo_id,
        Request::CreateFromTag {
            handle: reference_handle,
            commit: commit_oid,
            name,
            switch,
        },
        state,
    )
    .await
}
#[tauri::command]
pub async fn tag_checkout(
    repo_id: String,
    reference_handle: String,
    commit_oid: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    perform(
        repo_id,
        Request::DetachTag {
            handle: reference_handle,
            commit: commit_oid,
            confirmed,
        },
        state,
    )
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDetailsReply {
    repo_id: String,
    reference_handle: String,
    name: String,
    oid: String,
    object_type: String,
    target_oid: String,
    target_type: String,
    annotation: Option<TagAnnotationReply>,
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagAnnotationReply {
    name: String,
    object_oid: String,
    object_type: String,
    tagger: Option<TaggerReply>,
    message: String,
    lossy: bool,
    signature_present: bool,
}
#[derive(serde::Serialize)]
pub struct TaggerReply {
    identity: String,
    timestamp: Option<i64>,
    timezone: Option<String>,
}
#[tauri::command]
pub async fn tag_details(
    repo_id: String,
    reference_handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<TagDetailsReply> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and choose the tag again.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if version != observed.generation {
            return Err(stale());
        }
        let details = repo.tag_details(&runner, &observed.snapshot, index)?;
        let display = String::from_utf8_lossy(&details.name);
        Ok(TagDetailsReply {
            repo_id,
            reference_handle,
            name: display
                .strip_prefix("refs/tags/")
                .unwrap_or(&display)
                .into(),
            oid: details.oid,
            object_type: details.object_type,
            target_oid: details.target_oid,
            target_type: details.target_type,
            annotation: details.annotation.map(|a| TagAnnotationReply {
                name: a.name,
                object_oid: a.object_oid,
                object_type: a.object_type,
                tagger: a.tagger.map(|t| TaggerReply {
                    identity: t.identity,
                    timestamp: t.timestamp,
                    timezone: t.timezone,
                }),
                message: a.message,
                lossy: a.lossy,
                signature_present: a.signature_present,
            }),
        })
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_annotate_lightweight(
    repo_id: String,
    reference_handle: String,
    message: String,
    identity: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Reopen annotation from the selected tag.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let id = state.operation_id("tag_annotate");
        activity_storage::begin(
            &state,
            &id,
            "tag_annotate",
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result = repo.annotate_lightweight_tag(
            &runner,
            &observed.snapshot,
            index,
            gitdesk_core::TagAnnotation {
                message: &message,
                identity: &identity,
            },
            confirmed,
        );
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let unexpected = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &observed.snapshot);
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
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_move_lightweight(
    repo_id: String,
    reference_handle: String,
    commit_oid: String,
    confirmed: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Reopen movement from the selected tag.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if observed.generation != version {
            return Err(stale());
        }
        let id = state.operation_id("tag_move");
        activity_storage::begin(
            &state,
            &id,
            "tag_move",
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result =
            repo.move_lightweight_tag(&runner, &observed.snapshot, index, &commit_oid, confirmed);
        let after = repo.snapshot(&runner);
        if result.is_ok() || after.as_ref().ok() != Some(&observed.snapshot) {
            state
                .snapshots
                .lock()
                .map_err(|_| internal())?
                .invalidate_common(&repo.common_dir);
        }
        let unexpected = after
            .as_ref()
            .map_or(true, |after| result.is_err() && after != &observed.snapshot);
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
        result.map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
pub async fn tag_move_target_preview(
    repo_id: String,
    reference_handle: String,
    commit_oid: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<(String, String, String)> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &state.repo_path(&repo_id)?)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        require_repository_trust(&state, &repo_id)?;
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Tag selection changed. Refresh and choose the tag again.".into(),
        };
        let (version, index) = parse_ref_handle(&reference_handle).ok_or_else(stale)?;
        let snapshot = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, snapshot);
        if version != observed.generation {
            return Err(stale());
        }
        let source = observed
            .snapshot
            .references
            .get(index)
            .filter(|r| {
                r.kind == gitdesk_core::refs::RefKind::Tag
                    && r.object_type == "commit"
                    && r.symbolic_target.is_none()
            })
            .ok_or_else(stale)?;
        let _ = source;
        let preview = repo.commit_target_preview(&runner, &commit_oid)?;
        if repo.snapshot(&runner)? != observed.snapshot {
            return Err(stale());
        }
        Ok(preview)
    })
    .await
    .map_err(|_| internal())?
}
