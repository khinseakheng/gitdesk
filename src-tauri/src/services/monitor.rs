use crate::{repository_service, AppState};
use gitdesk_core::{watch::RepositoryWatch, Repository};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::Emitter;
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    repo_id: String,
    worktree_id: String,
    version: u64,
    available: bool,
}
struct Watched {
    watch: RepositoryWatch,
    repo: Repository,
    last_refresh: Instant,
    available: bool,
    last_rebuild: Instant,
    warned: bool,
}
pub fn start(state: Arc<AppState>, app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut watched: HashMap<String, Watched> = HashMap::new();
        let mut unavailable: HashMap<String, Instant> = HashMap::new();
        let mut storage_warned = false;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            if state.ensure_runtime().is_err() {
                continue;
            }
            let paths: Result<Vec<(String, String)>, ()> = (|| {
                let db = state.db.lock().map_err(|_| ())?;
                let mut statement=db.prepare("SELECT CAST(id AS TEXT),path FROM repositories WHERE opened=1 ORDER BY CAST(id AS TEXT)=COALESCE((SELECT value FROM settings WHERE key='active_repo_id'),'') DESC,last_opened DESC,id DESC LIMIT 32").map_err(|_|())?;
                let rows = statement
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(|_| ())?;
                rows.collect::<Result<Vec<_>, _>>().map_err(|_| ())
            })();
            let paths = match paths {
                Ok(paths) => {
                    storage_warned = false;
                    paths
                }
                Err(()) => {
                    if !storage_warned {
                        let _=app.emit("monitor_warning","Repository monitoring is paused because local storage is unavailable. Reload the workspace after checking disk permissions.");
                        storage_warned = true;
                    }
                    continue;
                }
            };
            watched.retain(|id, _| paths.iter().any(|(current, _)| current == id));
            unavailable.retain(|id, _| paths.iter().any(|(current, _)| current == id));
            if let Ok(mut cache) = state.snapshots.lock() {
                cache.retain(
                    &paths
                        .iter()
                        .map(|(_, path)| PathBuf::from(path))
                        .collect::<Vec<_>>(),
                );
            }
            for (id, path) in paths {
                if !watched.contains_key(&id) {
                    if unavailable
                        .get(&id)
                        .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
                    {
                        continue;
                    }
                    if let Ok(repo) = Repository::open(&state.runner, Path::new(&path)) {
                        unavailable.remove(&id);
                        watched.insert(
                            id.clone(),
                            Watched {
                                watch: RepositoryWatch::new(
                                    &repo.root,
                                    &repo.git_dir,
                                    &repo.common_dir,
                                ),
                                repo,
                                last_refresh: Instant::now() - Duration::from_secs(3),
                                available: true,
                                last_rebuild: Instant::now(),
                                warned: false,
                            },
                        );
                    } else {
                        let first_failure =
                            unavailable.insert(id.clone(), Instant::now()).is_none();
                        if first_failure {
                            let _ = app.emit(
                                "repo_changed",
                                Changed {
                                    repo_id: id.clone(),
                                    worktree_id: id.clone(),
                                    version: 0,
                                    available: false,
                                },
                            );
                        }
                        continue;
                    }
                }
                let Some(entry) = watched.get_mut(&id) else {
                    continue;
                };
                let dirty = entry.watch.changed().unwrap_or(true);
                let degraded = entry.watch.backend() == "periodic" || entry.watch.limited();
                if degraded && !entry.warned {
                    let _ = app.emit("monitor_warning", "Native file watching is unavailable or limited. Quiet periodic checks remain active; GitDesk will retry automatically.");
                    entry.warned = true;
                } else if !degraded {
                    entry.warned = false;
                }
                if degraded && entry.last_rebuild.elapsed() >= Duration::from_secs(30) {
                    entry.watch.rebuild();
                    entry.last_rebuild = Instant::now();
                }
                let fallback = if entry.watch.backend() != "periodic" && !entry.watch.limited() {
                    Duration::from_secs(30)
                } else {
                    Duration::from_secs(5)
                };
                if !dirty && entry.last_refresh.elapsed() < fallback {
                    continue;
                }
                entry.last_refresh = Instant::now();
                if dirty && entry.watch.backend() != "periodic" {
                    if let Ok(mut cache) = state.snapshots.lock() {
                        cache.invalidate_common(&entry.repo.common_dir);
                    }
                    entry.watch.rebuild();
                }
                match repository_service::snapshot(&state, Path::new(&path), true) {
                    Ok((snapshot, changed)) => {
                        if changed || !entry.available {
                            let _ = app.emit(
                                "repo_changed",
                                Changed {
                                    repo_id: id.clone(),
                                    worktree_id: id.clone(),
                                    version: snapshot.generation,
                                    available: true,
                                },
                            );
                        }
                        entry.available = true;
                    }
                    Err(_) => {
                        if entry.available {
                            let _ = app.emit(
                                "repo_changed",
                                Changed {
                                    repo_id: id.clone(),
                                    worktree_id: id.clone(),
                                    version: 0,
                                    available: false,
                                },
                            );
                        }
                        entry.available = false;
                    }
                }
            }
        }
    });
}
