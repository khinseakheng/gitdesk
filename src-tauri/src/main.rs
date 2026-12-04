#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[path = "commands/activity.rs"]
mod activity_commands;
#[path = "storage/activity.rs"]
mod activity_storage;
#[path = "commands/branches.rs"]
mod branch_commands;
#[path = "commands/conflicts.rs"]
mod conflict_commands;
#[path = "commands/folder.rs"]
mod folder_commands;
#[path = "commands/hunks.rs"]
mod hunk_commands;
#[path = "commands/layout.rs"]
mod layout_commands;
#[path = "commands/settings.rs"]
mod preference_commands;
#[path = "storage/settings.rs"]
mod preference_storage;
#[path = "commands/remotes.rs"]
mod remote_commands;
#[path = "services/monitor.rs"]
mod repository_monitor;
#[path = "services/repositories.rs"]
mod repository_service;
#[path = "storage/schema.rs"]
mod schema_storage;
#[path = "commands/tracking.rs"]
mod tracking_commands;
use gitdesk_core::{Cancellation, GitError, GitProgress, GitRunner, Repository};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};

type Reply<T> = Result<T, Failure>;
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Failure {
    kind: String,
    message: String,
}
impl From<GitError> for Failure {
    fn from(e: GitError) -> Self {
        Self {
            kind: format!("{:?}", e.kind),
            message: e.message,
        }
    }
}
fn internal() -> Failure {
    Failure {
        kind: "Storage".into(),
        message:
            "Local application storage is unavailable. Check disk permissions and restart GitDesk."
                .into(),
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoInfo {
    id: String,
    worktree_id: String,
    path: String,
    name: String,
    trusted: bool,
    favorite: bool,
    missing: bool,
    opened: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RepoSession {
    repositories: Vec<RepoInfo>,
    active_repo_id: Option<String>,
    version: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    handle: String,
    path_id: String,
    display_path: String,
    index: char,
    worktree: char,
    conflicted: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    repo_id: String,
    worktree_id: String,
    version: u64,
    branch: String,
    head: Option<String>,
    files: Vec<FileInfo>,
    bare: bool,
    filters_disabled: bool,
    operations: Vec<String>,
    references: Vec<RefInfo>,
    refs_error: Option<Failure>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefInfo {
    id: String,
    handle: String,
    name: String,
    display_name: String,
    kind: &'static str,
    oid: Option<String>,
    object_type: String,
    target_oid: Option<String>,
    symbolic_target: Option<String>,
    current: bool,
    checked_out: bool,
    lossy_name: bool,
    upstream: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefSnapshot {
    repo_id: String,
    worktree_id: String,
    version: u64,
    references: Vec<RefInfo>,
    refs_error: Option<Failure>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    phase: String,
    percent: u8,
    completed: u64,
    total: u64,
}
impl From<GitProgress> for Progress {
    fn from(p: GitProgress) -> Self {
        Self {
            phase: p.phase_name().into(),
            percent: p.percent,
            completed: p.completed,
            total: p.total,
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Installation {
    version: String,
    executable: String,
    supported: bool,
    minimum_version: &'static str,
    sha256: Option<bool>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Operation {
    authentication: Option<remote_commands::Authentication>,
    id: String,
    version: u64,
    repo_id: Option<String>,
    worktree_id: Option<String>,
    progress: Option<Progress>,
    state: String,
    message: String,
    repo: Option<RepoInfo>,
}
struct Running {
    fetch_context: Option<remote_commands::FetchContext>,
    cancel: Cancellation,
    status: Operation,
}
struct StoredCommit {
    repo_id: String,
    plan: gitdesk_core::commits::CommitPlan,
    created: std::time::Instant,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommitReview {
    id: String,
    amend: bool,
    parents: Vec<String>,
    author_date: Option<String>,
    branch: String,
    tree: String,
    parent: Option<String>,
    author: String,
    committer: String,
    message: String,
    files: Vec<String>,
}
struct AppState {
    resolution_plans: Mutex<HashMap<String, conflict_commands::StoredResolution>>,
    reopen_plans: Mutex<HashMap<String, conflict_commands::StoredReopen>>,
    remote_tag_inventories: Mutex<HashMap<String, remote_commands::StoredRemoteTags>>,
    remote_tag_delete_plans: Mutex<HashMap<String, remote_commands::StoredRemoteTagDelete>>,
    tag_push_plans: Mutex<HashMap<String, remote_commands::StoredTagPush>>,
    remote_delete_plans: Mutex<HashMap<String, remote_commands::StoredRemoteDelete>>,
    push_plans: Mutex<HashMap<String, remote_commands::StoredPush>>,
    pull_plans: Mutex<HashMap<String, remote_commands::StoredPull>>,
    prune_plans: Mutex<HashMap<String, remote_commands::StoredPrune>>,
    hunk_plans: Mutex<HashMap<String, hunk_commands::StoredHunk>>,
    commit_plans: Mutex<HashMap<String, StoredCommit>>,
    db: Mutex<Connection>,
    runner: GitRunner,
    operations: Mutex<HashMap<String, Running>>,
    generation: AtomicU64,
    repo_queue: gitdesk_core::coordination::RepositoryQueue,
    snapshots: Mutex<gitdesk_core::coordination::SnapshotCache>,
    runtime_error: Mutex<Option<String>>,
}
impl AppState {
    fn ensure_runtime(&self) -> Reply<()> {
        if let Some(message) = self.runtime_error.lock().map_err(|_| internal())?.as_ref() {
            return Err(Failure {
                kind: "RuntimeConfiguration".into(),
                message: message.clone(),
            });
        }
        Ok(())
    }

    fn operation_id(&self, kind: &str) -> String {
        format!(
            "{kind}-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            self.generation.fetch_add(1, Ordering::SeqCst)
        )
    }
    fn repo_path(&self, id: &str) -> Reply<PathBuf> {
        let db = self.db.lock().map_err(|_| internal())?;
        db.query_row(
            "SELECT path FROM repositories WHERE id=?1 AND opened=1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .map(PathBuf::from)
        .map_err(|_| Failure {
            kind: "RepositoryClosed".into(),
            message: "Repository is closed or unavailable. Open it again.".into(),
        })
    }
    fn register(&self, repo: &Repository) -> Reply<RepoInfo> {
        // Paths that cannot roundtrip through IPC/SQLite are explicitly refused; file paths remain opaque bytes in the core.
        let path = repo.root.to_str().ok_or_else(|| Failure {
            kind: "PathEncoding".into(),
            message: "This repository root cannot be represented in the desktop registry yet."
                .into(),
        })?;
        let db = self.db.lock().map_err(|_| internal())?;
        db.execute(include_str!("storage/queries/open.sql"), [path])
            .map_err(|_| internal())?;
        db.query_row(
            "SELECT id,path,trusted,favorite,opened FROM repositories WHERE path=?1",
            [path],
            info_row,
        )
        .map_err(|_| internal())
    }
}
fn info_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RepoInfo> {
    let id: i64 = row.get(0)?;
    let path: String = row.get(1)?;
    Ok(RepoInfo {
        id: id.to_string(),
        worktree_id: id.to_string(),
        name: Path::new(&path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
        missing: !Path::new(&path).is_dir(),
        opened: row.get(4)?,
        path,
        trusted: row.get(2)?,
        favorite: row.get(3)?,
    })
}
#[tauri::command]
async fn git_version(state: State<'_, Arc<AppState>>) -> Reply<String> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.runner.version().map_err(Into::into))
        .await
        .map_err(|_| internal())?
}
#[tauri::command]
async fn git_capabilities(state: State<'_, Arc<AppState>>) -> Reply<Installation> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runner = state.runner.frozen()?;
        let capabilities = runner.capabilities()?;
        let version = capabilities.version;
        let detected = gitdesk_core::GitVersion::parse(&version)?;
        Ok(Installation {
            version,
            executable: runner.resolved_executable()?.to_string_lossy().into(),
            supported: detected.supported(),
            minimum_version: "2.31.0",
            sha256: capabilities.sha256,
        })
    })
    .await
    .map_err(|_| internal())?
}
fn session_snapshot(state: &AppState, db: &Connection) -> Reply<RepoSession> {
    let mut stmt = db
        .prepare(include_str!("storage/queries/list.sql"))
        .map_err(|_| internal())?;
    let repositories = stmt
        .query_map([], info_row)
        .map_err(|_| internal())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| internal())?;
    let active_repo_id = db
        .query_row(include_str!("storage/queries/active.sql"), [], |r| r.get(0))
        .optional()
        .map_err(|_| internal())?;
    Ok(RepoSession {
        repositories,
        active_repo_id,
        version: state.generation.fetch_add(1, Ordering::SeqCst),
    })
}
#[tauri::command]
fn repo_list(state: State<'_, Arc<AppState>>) -> Reply<Vec<RepoInfo>> {
    let db = state.db.lock().map_err(|_| internal())?;
    Ok(session_snapshot(&state, &db)?.repositories)
}
#[tauri::command]
fn repo_session(state: State<'_, Arc<AppState>>) -> Reply<RepoSession> {
    let db = state.db.lock().map_err(|_| internal())?;
    session_snapshot(&state, &db)
}
#[tauri::command]
fn repo_select(repo_id: Option<String>, state: State<'_, Arc<AppState>>) -> Reply<RepoSession> {
    let db = state.db.lock().map_err(|_| internal())?;
    if let Some(id) = repo_id {
        let updated = db
            .execute(include_str!("storage/queries/select.sql"), [id])
            .map_err(|_| internal())?;
        if updated == 0 {
            return Err(Failure {
                kind: "RepositoryClosed".into(),
                message: "This repository tab is closed. Open it from Recents first.".into(),
            });
        }
    } else {
        db.execute(include_str!("storage/queries/home.sql"), [])
            .map_err(|_| internal())?;
    }
    session_snapshot(&state, &db)
}
#[tauri::command]
async fn repo_open(path: String, state: State<'_, Arc<AppState>>) -> Reply<RepoInfo> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let repo = Repository::open(&state.runner, Path::new(&path))?;
        state.register(&repo)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
async fn repo_init(
    path: String,
    branch: String,
    readme: bool,
    gitignore: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<RepoInfo> {
    let state = state.inner().clone();
    state.ensure_runtime()?;
    tauri::async_runtime::spawn_blocking(move || {
        let destination =
            gitdesk_core::coordination::RepositoryQueue::destination(Path::new(&path))?;
        let _guard = state
            .repo_queue
            .acquire(&destination, &Cancellation::default())?;
        let id = state.operation_id("init");
        let recorded_path = destination.to_str().ok_or_else(|| Failure {
            kind: "UnsupportedPath".into(),
            message: "The destination cannot be represented by the current path input.".into(),
        })?;
        activity_storage::begin(&state, &id, "init", recorded_path, None, None)?;
        let result =
            gitdesk_core::init(&state.runner, Path::new(&path), &branch, readme, gitignore)
                .map_err(Failure::from)
                .and_then(|repo| state.register(&repo));
        match &result {
            Ok(info) => {
                activity_storage::finish(&state, &id, "completed", None, None, Some(&info.id))?
            }
            Err(error) => {
                activity_storage::finish(&state, &id, "failed", None, Some(&error.kind), None)?
            }
        }
        result
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
fn repo_close(repo_id: String, state: State<'_, Arc<AppState>>) -> Reply<RepoSession> {
    let mut db = state.db.lock().map_err(|_| internal())?;
    let transaction = db.transaction().map_err(|_| internal())?;
    transaction
        .execute(include_str!("storage/queries/close.sql"), [&repo_id])
        .map_err(|_| internal())?;
    transaction
        .execute(
            include_str!("storage/queries/clear_closed_active.sql"),
            [&repo_id],
        )
        .map_err(|_| internal())?;
    transaction.commit().map_err(|_| internal())?;
    session_snapshot(&state, &db)
}
#[tauri::command]
fn repo_favorite(repo_id: String, favorite: bool, state: State<'_, Arc<AppState>>) -> Reply<()> {
    state
        .db
        .lock()
        .map_err(|_| internal())?
        .execute(
            "UPDATE repositories SET favorite=?1 WHERE id=?2",
            params![favorite, repo_id],
        )
        .map_err(|_| internal())?;
    Ok(())
}
#[tauri::command]
fn repo_trust(repo_id: String, trusted: bool, state: State<'_, Arc<AppState>>) -> Reply<()> {
    // Records consent only; no hooks, filters, credentials or other code execute on trust.
    state
        .db
        .lock()
        .map_err(|_| internal())?
        .execute(
            "UPDATE repositories SET trusted=?1 WHERE id=?2",
            params![trusted, repo_id],
        )
        .map_err(|_| internal())?;
    Ok(())
}
#[tauri::command]
async fn repo_snapshot(repo_id: String, state: State<'_, Arc<AppState>>) -> Reply<Snapshot> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = state.repo_path(&repo_id)?;
        let (observed, _) = repository_service::snapshot(&state, &path, false)?;
        let snapshot = observed.snapshot;
        let version = observed.generation;
        Ok(Snapshot {
            worktree_id: repo_id.clone(),
            repo_id,
            version,
            branch: snapshot.branch,
            head: snapshot.head,
            bare: snapshot.bare,
            filters_disabled: snapshot.filters_disabled,
            operations: snapshot.operations,
            refs_error: snapshot.refs_error.map(Failure::from),
            references: snapshot
                .references
                .into_iter()
                .enumerate()
                .map(|(index, reference)| {
                    let display_name = String::from_utf8_lossy(reference.short_name()).into_owned();
                    let lossy_name = std::str::from_utf8(&reference.name).is_err();
                    RefInfo {
                        id: reference
                            .name
                            .iter()
                            .map(|byte| format!("{byte:02x}"))
                            .collect(),
                        handle: format!("ref:{version}:{index}"),
                        name: String::from_utf8_lossy(&reference.name).into_owned(),
                        display_name,
                        kind: match reference.kind {
                            gitdesk_core::refs::RefKind::Local => "local",
                            gitdesk_core::refs::RefKind::Remote => "remote",
                            gitdesk_core::refs::RefKind::Tag => "tag",
                            gitdesk_core::refs::RefKind::Stash => "stash",
                        },
                        oid: reference.oid,
                        object_type: reference.object_type,
                        target_oid: reference.target_oid,
                        symbolic_target: reference
                            .symbolic_target
                            .map(|name| String::from_utf8_lossy(&name).into_owned()),
                        current: reference.current,
                        checked_out: reference.checked_out,
                        lossy_name,
                        upstream: reference.upstream.map(|name| {
                            let short = name.strip_prefix(b"refs/remotes/").unwrap_or(&name);
                            String::from_utf8_lossy(short).into_owned()
                        }),
                    }
                })
                .collect(),
            files: snapshot
                .files
                .into_iter()
                .enumerate()
                .map(|(i, f)| FileInfo {
                    path_id: f.path.iter().map(|byte| format!("{byte:02x}")).collect(),
                    handle: format!("{version}:{i}"),
                    display_path: String::from_utf8_lossy(&f.path).into(),
                    index: f.index,
                    worktree: f.worktree,
                    conflicted: f.conflicted,
                })
                .collect(),
        })
    })
    .await
    .map_err(|_| internal())?
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommitInfo {
    oid: String,
    parents: Vec<String>,
    author: String,
    authored_at: i64,
    committer: String,
    committed_at: i64,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommitHistory {
    commits: Vec<CommitInfo>,
    truncated: bool,
    next_oid: Option<String>,
    view_limit: usize,
}

#[tauri::command]
async fn graph_page(
    repo_id: String,
    offset: Option<usize>,
    expected_oid: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Reply<CommitHistory> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let history = repo.history_page(&runner, offset.unwrap_or(0), expected_oid.as_deref())?;
        Ok(CommitHistory {
            truncated: history.truncated,
            next_oid: history.next_oid,
            view_limit: gitdesk_core::history::HISTORY_VIEW_LIMIT,
            commits: history
                .commits
                .into_iter()
                .map(|commit| CommitInfo {
                    oid: commit.oid,
                    parents: commit.parents,
                    author: commit.author,
                    authored_at: commit.authored_at,
                    committer: commit.committer,
                    committed_at: commit.committed_at,
                    message: commit.message,
                })
                .collect(),
        })
    })
    .await
    .map_err(|_| internal())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangedPathInfo {
    status: char,
    display_path: String,
}

#[tauri::command]
async fn commit_changed_paths(
    repo_id: String,
    target: String,
    base: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Reply<Vec<ChangedPathInfo>> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        Ok(repo
            .changed_paths(&runner, &target, base.as_deref())?
            .into_iter()
            .map(|file| ChangedPathInfo {
                status: file.status,
                display_path: String::from_utf8_lossy(&file.path).into_owned(),
            })
            .collect())
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
async fn commit_file_diff(
    repo_id: String,
    target: String,
    base: Option<String>,
    file_index: usize,
    ignore_whitespace: Option<bool>,
    state: State<'_, Arc<AppState>>,
) -> Reply<String> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        repo.commit_patch_with_whitespace(
            &runner,
            &target,
            base.as_deref(),
            file_index,
            ignore_whitespace.unwrap_or(false),
        )
        .map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
async fn conflict_stage_content(
    repo_id: String,
    handle: String,
    stage: u8,
    oid: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<(String, Option<usize>, Option<String>)> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Working directory changed. Refresh and select the file again.".into(),
        };
        let (version, index) = handle.split_once(':').ok_or_else(stale)?;
        let version = version.parse::<u64>().map_err(|_| stale())?;
        let index = index.parse::<usize>().map_err(|_| stale())?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, fresh);
        if observed.generation != version {
            return Err(stale());
        }
        repo.conflict_stage_content(&runner, &observed.snapshot, index, stage, &oid)
            .map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
async fn conflict_stage_metadata(
    repo_id: String,
    handle: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<Vec<(u8, String, String)>> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Working directory changed. Refresh and select the file again.".into(),
        };
        let (version, index) = handle.split_once(':').ok_or_else(stale)?;
        let version = version.parse::<u64>().map_err(|_| stale())?;
        let index = index.parse::<usize>().map_err(|_| stale())?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.for_local_inspection()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, fresh);
        if observed.generation != version {
            return Err(stale());
        }
        Ok(repo
            .conflict_stages(&runner, &observed.snapshot, index)?
            .into_iter()
            .map(|stage| (stage.stage, stage.mode, stage.oid))
            .collect())
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
async fn working_file_diff(
    repo_id: String,
    handle: String,
    staged: bool,
    ignore_whitespace: Option<bool>,
    state: State<'_, Arc<AppState>>,
) -> Reply<String> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Working directory changed. Refresh and select the file again.".into(),
        };
        let (version, index) = handle.split_once(':').ok_or_else(stale)?;
        let version = version.parse::<u64>().map_err(|_| stale())?;
        let index = index.parse::<usize>().map_err(|_| stale())?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, fresh);
        if observed.generation != version {
            return Err(stale());
        }
        let file = observed.snapshot.files.get(index).ok_or_else(stale)?;
        repo.working_patch_with_whitespace(
            &runner,
            file,
            staged,
            ignore_whitespace.unwrap_or(false),
        )
        .map_err(Into::into)
    })
    .await
    .map_err(|_| internal())?
}

fn require_repository_trust(state: &AppState, repo_id: &str) -> Reply<()> {
    let trusted: bool = state
        .db
        .lock()
        .map_err(|_| internal())?
        .query_row(
            "SELECT trusted FROM repositories WHERE id=?1 AND opened=1",
            [repo_id],
            |row| row.get(0),
        )
        .map_err(|_| internal())?;
    if !trusted {
        return Err(Failure {
            kind: "UntrustedRepository".into(),
            message: "Review repository trust before this operation.".into(),
        });
    }
    Ok(())
}
#[derive(serde::Deserialize)]
struct CoAuthorInput {
    name: String,
    email: String,
}
#[derive(Serialize)]
struct TemplateReply {
    text: String,
    scope: String,
}
#[tauri::command]
async fn commit_template(
    repo_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<Option<TemplateReply>> {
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
        Ok(repo.commit_template(&runner)?.map(|value| TemplateReply {
            text: value.text,
            scope: value.scope,
        }))
    })
    .await
    .map_err(|_| internal())?
}
#[derive(Serialize)]
struct AmendReply {
    oid: String,
    message: String,
}
#[tauri::command]
async fn commit_amend_source(
    repo_id: String,
    expected_head: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<AmendReply> {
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
        let source = repo.amend_source(&runner)?;
        if source.oid != expected_head {
            return Err(Failure {
                kind: "StaleSnapshot".into(),
                message: "The latest commit changed. Refresh before starting amend.".into(),
            });
        }
        Ok(AmendReply {
            oid: source.oid,
            message: source.message,
        })
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
async fn commit_prepare(
    repo_id: String,
    version: u64,
    summary: String,
    body: String,
    coauthors: Option<Vec<CoAuthorInput>>,
    amend_head: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Reply<CommitReview> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state.repo_queue.acquire(&repo.common_dir, &Cancellation::default())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state.snapshots.lock().map_err(|_| internal())?.observe(&repo, fresh);
        if observed.generation != version { return Err(Failure { kind: "StaleSnapshot".into(), message: "Repository changed. Refresh before reviewing the commit.".into() }); }
        let authors = coauthors.unwrap_or_default().into_iter().map(|author| gitdesk_core::commits::CoAuthor { name: author.name, email: author.email }).collect::<Vec<_>>();
        let plan = if let Some(head) = &amend_head {
            if observed.snapshot.head.as_ref() != Some(head) { return Err(Failure { kind: "StaleReview".into(), message: "The commit to amend changed. Cancel amend and load the latest commit again.".into() }); }
            let body = gitdesk_core::commits::coauthored_body(&body, &authors)?;
            repo.prepare_amend(&runner, &summary, &body)?
        } else { repo.prepare_coauthored_commit(&runner, &summary, &body, &authors)? };
        let id = state.operation_id(if plan.amend { "amend" } else { "commit" });
        let review = CommitReview { id: id.clone(), amend: plan.amend, parents: plan.parents.clone(), author_date: plan.author_date.clone(), branch: plan.branch_ref.strip_prefix("refs/heads/").unwrap_or(&plan.branch_ref).to_owned(), tree: plan.tree.clone(), parent: plan.parent.clone(), author: plan.author.clone(), committer: plan.committer.clone(), message: plan.message.clone(), files: plan.files.iter().map(|path| String::from_utf8_lossy(path).into_owned()).collect() };
        let mut plans = state.commit_plans.lock().map_err(|_| internal())?;
        plans.retain(|_, stored| stored.created.elapsed() < std::time::Duration::from_secs(900));
        if plans.len() >= 32 { return Err(Failure { kind: "Busy".into(), message: "Too many pending commit reviews. Wait for old reviews to expire or restart GitDesk.".into() }); }
        plans.insert(id, StoredCommit { repo_id, plan, created: std::time::Instant::now() });
        Ok(review)
    }).await.map_err(|_| internal())?
}
#[tauri::command]
async fn commit_create(
    repo_id: String,
    review_id: String,
    amend_confirmed: Option<bool>,
    state: State<'_, Arc<AppState>>,
) -> Reply<String> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_repository_trust(&state, &repo_id)?;
        let stored = state
            .commit_plans
            .lock()
            .map_err(|_| internal())?
            .remove(&review_id)
            .ok_or_else(|| Failure {
                kind: "StaleReview".into(),
                message: "Review the commit again before creating it.".into(),
            })?;
        if stored.repo_id != repo_id
            || stored.created.elapsed() >= std::time::Duration::from_secs(900)
        {
            return Err(Failure {
                kind: "StaleReview".into(),
                message: "Commit review expired. Review the changes again.".into(),
            });
        }
        if stored.plan.amend && amend_confirmed != Some(true) { return Err(Failure { kind: "ConfirmationRequired".into(), message: "Confirm replacement of the latest commit in the review dialog.".into() }); }
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        activity_storage::begin(
            &state,
            &review_id,
            if stored.plan.amend { "amend" } else { "commit" },
            &path.to_string_lossy(),
            Some(&repo_id),
            stored.plan.parent.as_deref(),
        )?;
        let result = repo.create_reviewed_commit(&runner, &stored.plan);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let reconciled = repo.snapshot(&runner);
        let post_head = reconciled
            .as_ref()
            .ok()
            .and_then(|snapshot| snapshot.head.as_deref());
        let error_kind = result
            .as_ref()
            .err()
            .map(|error| format!("{:?}", error.kind));
        let needs_review = reconciled.is_err()
            || result.as_ref().is_ok_and(|oid| post_head != Some(oid.as_str()))
            || (result.is_err() && post_head != stored.plan.parent.as_deref());
        activity_storage::finish(
            &state,
            &review_id,
            if needs_review {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            },
            post_head,
            error_kind.as_deref(),
            Some(&repo_id),
        )?;
        if needs_review {
            return Err(Failure { kind: "ReconciliationRequired".into(), message: "The commit may have finished, but repository state changed or could not be inspected. Review Activity and Git history before retrying.".into() });
        }
        let oid = result.map_err(Failure::from)?;
        reconciled.map_err(Failure::from)?;
        Ok(oid)
    })
    .await
    .map_err(|_| internal())?
}
#[tauri::command]
fn commit_cancel_review(
    repo_id: String,
    review_id: String,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    let mut plans = state.commit_plans.lock().map_err(|_| internal())?;
    if plans
        .get(&review_id)
        .is_some_and(|stored| stored.repo_id == repo_id)
    {
        plans.remove(&review_id);
    }
    Ok(())
}

#[tauri::command]
async fn index_change(
    repo_id: String,
    handles: Vec<String>,
    stage: bool,
    state: State<'_, Arc<AppState>>,
) -> Reply<()> {
    state.ensure_runtime()?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trusted: bool = state
            .db
            .lock()
            .map_err(|_| internal())?
            .query_row(
                "SELECT trusted FROM repositories WHERE id=?1 AND opened=1",
                [&repo_id],
                |row| row.get(0),
            )
            .map_err(|_| internal())?;
        if !trusted {
            return Err(Failure {
                kind: "UntrustedRepository".into(),
                message: "Review repository trust before changing the index.".into(),
            });
        }
        let stale = || Failure {
            kind: "StaleSnapshot".into(),
            message: "Repository changed. Refresh and select the files again.".into(),
        };
        if handles.is_empty() || handles.len() > 10_000 {
            return Err(stale());
        }
        let path = state.repo_path(&repo_id)?;
        let runner = state.runner.frozen()?;
        let repo = Repository::open(&runner, &path)?;
        let _guard = state
            .repo_queue
            .acquire(&repo.common_dir, &Cancellation::default())?;
        let fresh = repo.snapshot(&runner)?;
        let (observed, _) = state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .observe(&repo, fresh);
        let mut selected = Vec::new();
        for handle in handles {
            let (version, index) = handle.split_once(':').ok_or_else(stale)?;
            if version.parse::<u64>().map_err(|_| stale())? != observed.generation {
                return Err(stale());
            }
            selected.push(index.parse::<usize>().map_err(|_| stale())?);
        }
        let kind = if stage { "stage" } else { "unstage" };
        let id = state.operation_id(kind);
        activity_storage::begin(
            &state,
            &id,
            kind,
            &path.to_string_lossy(),
            Some(&repo_id),
            observed.snapshot.head.as_deref(),
        )?;
        let result = repo.change_index(&runner, &observed.snapshot, &selected, stage);
        state
            .snapshots
            .lock()
            .map_err(|_| internal())?
            .invalidate_common(&repo.common_dir);
        let reconciled = repo.snapshot(&runner);
        let post_head = reconciled
            .as_ref()
            .ok()
            .and_then(|snapshot| snapshot.head.as_deref());
        let error_kind = result
            .as_ref()
            .err()
            .map(|error| format!("{:?}", error.kind));
        activity_storage::finish(
            &state,
            &id,
            if reconciled.is_err() {
                "needs_review"
            } else if result.is_ok() {
                "completed"
            } else {
                "failed"
            },
            post_head,
            error_kind.as_deref(),
            Some(&repo_id),
        )?;
        result.map_err(Failure::from)?;
        reconciled.map_err(Failure::from)?;
        Ok(())
    })
    .await
    .map_err(|_| internal())?
}

#[tauri::command]
async fn refs_list(repo_id: String, state: State<'_, Arc<AppState>>) -> Reply<RefSnapshot> {
    let snapshot = repo_snapshot(repo_id, state).await?;
    Ok(RefSnapshot {
        repo_id: snapshot.repo_id,
        worktree_id: snapshot.worktree_id,
        version: snapshot.version,
        references: snapshot.references,
        refs_error: snapshot.refs_error,
    })
}
#[tauri::command]
fn repo_clone(
    source: String,
    path: String,
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Reply<Operation> {
    state.ensure_runtime()?;
    gitdesk_core::validate_clone_source(&source)?;
    let destination = gitdesk_core::coordination::RepositoryQueue::destination(Path::new(&path))?;
    let recorded_path = destination
        .to_str()
        .ok_or_else(|| Failure {
            kind: "UnsupportedPath".into(),
            message: "The destination cannot be represented by the current path input.".into(),
        })?
        .to_owned();
    let state = state.inner().clone();
    let id = state.operation_id("clone");
    let status = Operation {
        authentication: None,
        id: id.clone(),
        version: state.generation.fetch_add(1, Ordering::SeqCst),
        repo_id: None,
        worktree_id: None,
        progress: None,
        state: "running".into(),
        message: "Cloning objects without checkout…".into(),
        repo: None,
    };
    let cancel = Cancellation::default();
    {
        let mut operations = state.operations.lock().map_err(|_| internal())?;
        if operations.len() >= 64 {
            operations.retain(|_, op| op.status.state == "running");
        }
        if operations
            .values()
            .filter(|op| op.status.state == "running")
            .count()
            >= 4
        {
            return Err(Failure {
                kind: "Busy".into(),
                message: "Wait for active clone operations to finish before starting another."
                    .into(),
            });
        }
        operations.insert(
            id.clone(),
            Running {
                fetch_context: None,
                cancel: cancel.clone(),
                status: status.clone(),
            },
        );
    }
    if let Err(error) = activity_storage::begin(&state, &id, "clone", &recorded_path, None, None) {
        state.operations.lock().map_err(|_| internal())?.remove(&id);
        return Err(error);
    }
    std::thread::spawn(move || {
        let progress_state = state.clone();
        let progress_id = id.clone();
        let progress_app = app.clone();
        let progress_cancel = cancel.clone();
        let progress = Arc::new(move |value: GitProgress| {
            if progress_cancel.is_cancelled() {
                return;
            }
            let update = if let Ok(mut operations) = progress_state.operations.lock() {
                if let Some(running) = operations.get_mut(&progress_id) {
                    if running.status.state != "running" {
                        return;
                    }
                    running.status.version =
                        progress_state.generation.fetch_add(1, Ordering::SeqCst);
                    running.status.message = format!("{}: {}%", value.phase_name(), value.percent);
                    running.status.progress = Some(value.into());
                    Some(running.status.clone())
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(update) = update {
                let _ = progress_app.emit("operation_progress", update);
            }
        });
        let destination =
            gitdesk_core::coordination::RepositoryQueue::destination(Path::new(&path))
                .map_err(Failure::from);
        let result = destination.and_then(|destination| {
            let _guard = state.repo_queue.acquire(&destination, &cancel)?;
            gitdesk_core::clone_repository_with_progress(
                &state.runner,
                &source,
                Path::new(&path),
                &cancel,
                Some(progress),
            )
            .map_err(Failure::from)
            .and_then(|repo| state.register(&repo))
        });
        // Record completion only after inspecting the repository Git actually left behind.
        // A failed final inspection is recoverable evidence, never an assumed success.
        let result = match result {
            Ok(info) => {
                match Repository::open(&state.runner, Path::new(&info.path))
                    .and_then(|repo| repo.snapshot(&state.runner))
                {
                    Ok(snapshot) => activity_storage::finish(
                        &state, &id, "completed", snapshot.head.as_deref(), None, Some(&info.id),
                    ).map(|()| info),
                    Err(_) => {
                        activity_storage::finish(
                            &state, &id, "needs_review", None,
                            Some("ReconciliationRequired"), Some(&info.id),
                        ).and_then(|()| Err(Failure {
                            kind: "ReconciliationRequired".into(),
                            message: "Clone returned, but the destination could not be inspected. Review it in Activity before retrying; existing files were retained.".into(),
                        }))
                    }
                }
            }
            Err(error) => {
                let status = if cancel.is_cancelled() {
                    "cancelled"
                } else {
                    "failed"
                };
                match activity_storage::finish(&state, &id, status, None, Some(&error.kind), None) {
                    Ok(()) => Err(error),
                    Err(record_error) => Err(record_error),
                }
            }
        };
        let version = state.generation.fetch_add(1, Ordering::SeqCst);
        let status = match result {
            Ok(repo) => Operation { authentication: None, id: id.clone(), version, repo_id:Some(repo.id.clone()), worktree_id:Some(repo.worktree_id.clone()), progress:None, state: "completed".into(), message: "Objects cloned. Checkout is deferred until the trusted checkout workflow is implemented.".into(), repo: Some(repo) },
            Err(error) => Operation { authentication: None, id: id.clone(), version, repo_id:None, worktree_id:None, progress:None, state: if cancel.is_cancelled() { "cancelled" } else { "failed" }.into(), message: error.message, repo: None }
        };
        if let Ok(mut operations) = state.operations.lock() {
            if let Some(running) = operations.get_mut(&id) {
                running.status = status.clone();
            }
        }
        let _ = app.emit("operation_completed", status);
    });
    Ok(status)
}
#[tauri::command]
fn operation_status(operation_id: String, state: State<'_, Arc<AppState>>) -> Reply<Operation> {
    state
        .operations
        .lock()
        .map_err(|_| internal())?
        .get(&operation_id)
        .map(|r| r.status.clone())
        .ok_or_else(|| Failure {
            kind: "NotFound".into(),
            message: "Operation no longer exists. Refresh repositories.".into(),
        })
}
#[tauri::command]
fn operation_cancel(operation_id: String, state: State<'_, Arc<AppState>>) -> Reply<()> {
    let operations = state.operations.lock().map_err(|_| internal())?;
    let running = operations.get(&operation_id).ok_or_else(internal)?;
    running.cancel.cancel();
    Ok(())
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            use tauri::menu::{MenuBuilder, MenuItem, PredefinedMenuItem, SubmenuBuilder};
            let preferences_item = MenuItem::with_id(
                app,
                "preferences.open",
                "Preferences…",
                true,
                Some("CmdOrCtrl+,"),
            )?;
            let application_menu = SubmenuBuilder::new(app, "GitDesk")
                .item(&preferences_item)
                .item(&PredefinedMenuItem::quit(app, None)?)
                .build()?;
            let edit_menu = SubmenuBuilder::new(app, "Edit")
                .item(&PredefinedMenuItem::undo(app, None)?)
                .item(&PredefinedMenuItem::redo(app, None)?)
                .item(&PredefinedMenuItem::cut(app, None)?)
                .item(&PredefinedMenuItem::copy(app, None)?)
                .item(&PredefinedMenuItem::paste(app, None)?)
                .item(&PredefinedMenuItem::select_all(app, None)?)
                .build()?;
            let menu = MenuBuilder::new(app)
                .item(&application_menu)
                .item(&edit_menu)
                .build()?;
            app.set_menu(menu)?;
            app.on_menu_event(|handle, event| {
                if event.id().0 == "preferences.open" {
                    let _ = handle.emit("open_preferences", ());
                }
            });
            #[cfg(target_os = "linux")]
            {
                use gtk::prelude::GtkSettingsExt;
                // Process-local GTK setting: do not alter the user's desktop preferences.
                if let Some(settings) = gtk::Settings::default() {
                    settings.set_gtk_decoration_layout(Some("menu:minimize,maximize,close"));
                }
            }
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Connection::open(dir.join("gitdesk.sqlite3"))?;
            db.pragma_update(None, "foreign_keys", true)?;
            schema_storage::migrate(&db)?;
            let state = Arc::new(AppState {
                db: Mutex::new(db),
                commit_plans: Mutex::new(HashMap::new()),
                hunk_plans: Mutex::new(HashMap::new()),
                resolution_plans: Mutex::new(HashMap::new()),
                reopen_plans: Mutex::new(HashMap::new()),
                prune_plans: Mutex::new(HashMap::new()),
                remote_tag_inventories: Mutex::new(HashMap::new()),
                remote_tag_delete_plans: Mutex::new(HashMap::new()),
                tag_push_plans: Mutex::new(HashMap::new()),
                remote_delete_plans: Mutex::new(HashMap::new()),
                push_plans: Mutex::new(HashMap::new()),
                pull_plans: Mutex::new(HashMap::new()),
                runner: GitRunner::default(),
                operations: Mutex::new(HashMap::new()),
                generation: AtomicU64::new(1),
                repo_queue: gitdesk_core::coordination::RepositoryQueue::default(),
                snapshots: Mutex::new(gitdesk_core::coordination::SnapshotCache::new(32)),
                runtime_error:Mutex::new(None),
            });
            let restored=(||->Reply<()>{let configuration={let db=state.db.lock().map_err(|_|internal())?;preference_storage::runtime_configuration(&preference_storage::snapshot(&db,"default")?)?};state.runner.reconfigure(configuration,||Ok(()))})();
            if let Err(error)=restored{*state.runtime_error.lock().map_err(|_|"Runtime state unavailable")?=Some(format!("Saved Git/network settings could not be applied: {} Open Preferences > General to correct them. Git operations are paused.",error.message));}
            app.manage(state.clone());
            repository_monitor::start(state, app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            folder_commands::repo_pick_folder,
            folder_commands::git_pick_executable,
            layout_commands::layout_get,
            layout_commands::layout_set,
            activity_commands::activity_list,
            activity_commands::activity_destination,
            activity_commands::activity_review,
            activity_commands::diagnostics_export,
            preference_commands::settings_get,
            preference_commands::settings_set,
            preference_commands::settings_reset,
            preference_commands::settings_export,
            preference_commands::settings_import_preview,
            preference_commands::settings_import,
            preference_commands::settings_list,
            preference_commands::settings_batch,
            git_version,
            git_capabilities,
            repo_list,
            repo_session,
            repo_select,
            repo_open,
            repo_init,
            repo_clone,
            repo_close,
            repo_favorite,
            repo_trust,
            repo_snapshot,
            refs_list,
            graph_page,
            commit_changed_paths,
            commit_file_diff,
            working_file_diff,
            conflict_stage_metadata,
            conflict_commands::conflict_reopen_list,
            conflict_commands::conflict_reopen_prepare,
            conflict_commands::conflict_reopen_apply,
            conflict_commands::conflict_reopen_cancel,
            conflict_commands::conflict_resolution_prepare,
            conflict_commands::conflict_resolution_apply,
            conflict_commands::conflict_resolution_cancel,
            conflict_stage_content,
            index_change,
            hunk_commands::hunk_prepare,
            hunk_commands::lines_prepare,
            hunk_commands::hunk_apply,
            hunk_commands::hunk_cancel,
            branch_commands::tag_details,
            branch_commands::tag_target_preview,
            branch_commands::tag_branch_create,
            branch_commands::tag_checkout,
            branch_commands::branch_create,
            branch_commands::tag_create_lightweight,
            branch_commands::tag_delete_local,
            branch_commands::tag_create_annotated,
            branch_commands::tag_annotate_lightweight,
            branch_commands::tag_move_lightweight,
            branch_commands::tag_move_target_preview,
            branch_commands::tag_identity,
            branch_commands::branch_switch,
            branch_commands::commit_checkout,
            remote_commands::remotes_list,
            remote_commands::remote_change,
            remote_commands::remote_fetch,
            remote_commands::remote_prune_preview,
            remote_commands::remote_prune_apply,
            remote_commands::remote_pull_preview,
            remote_commands::remote_pull_fetch,
            remote_commands::remote_push_preview,
            remote_commands::remote_tags_list,
            remote_commands::remote_tags_cancel,
            remote_commands::remote_tag_inventory_preview,
            remote_commands::remote_tag_delete_preview,
            remote_commands::remote_tag_delete_apply,
            remote_commands::remote_tag_delete_cancel,
            remote_commands::tag_push_preview,
            remote_commands::tag_push_apply,
            remote_commands::tag_push_cancel,
            remote_commands::remote_delete_preview,
            remote_commands::remote_delete_apply,
            remote_commands::remote_delete_cancel,
            remote_commands::remote_push_context,
            remote_commands::remote_push_review,
            remote_commands::remote_push_apply,
            remote_commands::remote_push_cancel,
            remote_commands::remote_pull_apply,
            remote_commands::remote_pull_cancel,
            remote_commands::remote_prune_cancel,
            remote_commands::remote_fetch_sign_in,
            remote_commands::remote_fetch_cancel_sign_in,
            tracking_commands::branch_tracking,
            branch_commands::branch_rename,
            branch_commands::branch_delete,
            branch_commands::branch_set_upstream,
            branch_commands::branch_unset_upstream,
            commit_template,
            commit_amend_source,
            commit_prepare,
            commit_create,
            commit_cancel_review,
            operation_status,
            operation_cancel
        ])
        .run(tauri::generate_context!())
        .expect("GitDesk failed to start");
}
