//! FIFO, cancellable coordination keyed by Git's shared common directory.
use crate::{Cancellation, ErrorKind, GitError, Repository, Result, Snapshot};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex, Weak,
    },
    time::{Duration, Instant},
};
#[derive(Default)]
struct LaneState {
    active: bool,
    waiting: VecDeque<u64>,
}
#[derive(Default)]
struct Lane {
    state: Mutex<LaneState>,
    changed: Condvar,
}
#[derive(Default)]
pub struct RepositoryQueue {
    lanes: Mutex<HashMap<PathBuf, Weak<Lane>>>,
    next: AtomicU64,
}
pub struct RepositoryGuard {
    lane: Arc<Lane>,
}
fn locked() -> GitError {
    GitError::new(
        ErrorKind::Locked,
        "Repository coordination is unavailable. Restart GitDesk before retrying.",
    )
}
impl RepositoryQueue {
    pub fn acquire(&self, common_dir: &Path, cancel: &Cancellation) -> Result<RepositoryGuard> {
        let key = if common_dir.exists() {
            common_dir.canonicalize().map_err(|_| locked())?
        } else {
            common_dir.to_path_buf()
        };
        let lane = {
            let mut lanes = self.lanes.lock().map_err(|_| locked())?;
            lanes.retain(|_, lane| lane.strong_count() > 0);
            if let Some(lane) = lanes.get(&key).and_then(Weak::upgrade) {
                lane
            } else {
                let lane = Arc::new(Lane::default());
                lanes.insert(key, Arc::downgrade(&lane));
                lane
            }
        };
        let ticket = self.next.fetch_add(1, Ordering::SeqCst);
        let mut state = lane.state.lock().map_err(|_| locked())?;
        state.waiting.push_back(ticket);
        loop {
            if cancel.is_cancelled() {
                state.waiting.retain(|id| *id != ticket);
                lane.changed.notify_all();
                return Err(GitError::new(
                    ErrorKind::Cancelled,
                    "Operation cancelled while waiting for the repository.",
                ));
            }
            if !state.active && state.waiting.front() == Some(&ticket) {
                state.waiting.pop_front();
                state.active = true;
                drop(state);
                return Ok(RepositoryGuard { lane });
            }
            state = lane
                .changed
                .wait_timeout(state, Duration::from_millis(20))
                .map_err(|_| locked())?
                .0;
        }
    }
    pub fn destination(path: &Path) -> Result<PathBuf> {
        let parent = path.parent().ok_or_else(|| {
            GitError::new(
                ErrorKind::InvalidInput,
                "Choose a destination with an existing parent directory.",
            )
        })?;
        let name = path.file_name().ok_or_else(|| {
            GitError::new(
                ErrorKind::InvalidInput,
                "Choose a new destination directory.",
            )
        })?;
        Ok(parent
            .canonicalize()
            .map_err(|_| {
                GitError::new(
                    ErrorKind::Io,
                    "Destination parent directory is unavailable.",
                )
            })?
            .join(name))
    }
}
impl Drop for RepositoryGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.lane.state.lock() {
            state.active = false;
            self.lane.changed.notify_all();
        }
    }
}
#[derive(Clone, Debug)]
pub struct VersionedSnapshot {
    pub generation: u64,
    pub snapshot: Snapshot,
}
struct Cached {
    common_dir: PathBuf,
    value: VersionedSnapshot,
    observed: Instant,
}
pub struct SnapshotCache {
    entries: HashMap<PathBuf, Cached>,
    limit: usize,
    next: u64,
}
impl SnapshotCache {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            limit: limit.max(1),
            next: 1,
        }
    }
    pub fn get(&self, root: &Path, max_age: Duration) -> Option<VersionedSnapshot> {
        self.entries
            .get(root)
            .filter(|entry| entry.observed.elapsed() <= max_age)
            .map(|entry| entry.value.clone())
    }
    pub fn observe(&mut self, repo: &Repository, snapshot: Snapshot) -> (VersionedSnapshot, bool) {
        let changed = self
            .entries
            .get(&repo.root)
            .is_none_or(|entry| entry.value.snapshot != snapshot);
        let generation = if changed {
            let value = self.next;
            self.next += 1;
            value
        } else {
            self.entries[&repo.root].value.generation
        };
        if !self.entries.contains_key(&repo.root) && self.entries.len() >= self.limit {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.observed)
                .map(|(root, _)| root.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        let value = VersionedSnapshot {
            generation,
            snapshot,
        };
        self.entries.insert(
            repo.root.clone(),
            Cached {
                common_dir: repo.common_dir.clone(),
                value: value.clone(),
                observed: Instant::now(),
            },
        );
        (value, changed)
    }
    pub fn invalidate_common(&mut self, common_dir: &Path) {
        self.entries
            .retain(|_, entry| entry.common_dir != common_dir);
    }
    pub fn retain(&mut self, roots: &[PathBuf]) {
        self.entries.retain(|root, _| roots.contains(root));
    }
    pub fn remove(&mut self, root: &Path) {
        self.entries.remove(root);
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waiting_cancel_is_responsive_and_does_not_block_following_operation() {
        let queue = Arc::new(RepositoryQueue::default());
        let path = Path::new("fixture-shared-repo");
        let first = queue.acquire(path, &Cancellation::default()).unwrap();
        let token = Cancellation::default();
        let waiting = token.clone();
        let queue2 = queue.clone();
        let worker = std::thread::spawn(move || {
            queue2
                .acquire(Path::new("fixture-shared-repo"), &waiting)
                .err()
                .unwrap()
                .kind
        });
        token.cancel();
        assert_eq!(worker.join().unwrap(), ErrorKind::Cancelled);
        drop(first);
        assert!(queue.acquire(path, &Cancellation::default()).is_ok());
    }
    #[test]
    fn unrelated_repository_is_not_blocked() {
        let queue = RepositoryQueue::default();
        let _first = queue
            .acquire(Path::new("first"), &Cancellation::default())
            .unwrap();
        assert!(queue
            .acquire(Path::new("second"), &Cancellation::default())
            .is_ok());
    }
    #[test]
    fn simultaneous_mutations_are_serialized() {
        let queue = Arc::new(RepositoryQueue::default());
        let current = Arc::new(AtomicU64::new(0));
        let mut workers = vec![];
        for _ in 0..8 {
            let queue = queue.clone();
            let current = current.clone();
            workers.push(std::thread::spawn(move || {
                let _guard = queue
                    .acquire(Path::new("shared"), &Cancellation::default())
                    .unwrap();
                assert_eq!(current.fetch_add(1, Ordering::SeqCst), 0);
                std::thread::sleep(Duration::from_millis(3));
                assert_eq!(current.fetch_sub(1, Ordering::SeqCst), 1);
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
    }
}
