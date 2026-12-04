//! Restore Git's resolve-undo stages without checking out or overwriting working files.
use super::{ConflictStage, ResolutionIndex};
use crate::{
    ref_transactions::{RefState, RefTransaction},
    Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot,
};
use std::{collections::BTreeMap, ffi::OsString, sync::Arc};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReopenEntry {
    pub path: Vec<u8>,
    pub stages: Vec<ConflictStage>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct ReopenInventory {
    pub fingerprint: String,
    pub entries: Vec<ReopenEntry>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct ReopenReview {
    pub fingerprint: String,
    pub entry: ReopenEntry,
    pub current: Option<ConflictStage>,
    pub recovery_ref: Option<String>,
}
fn stale() -> GitError {
    GitError::new(
        ErrorKind::InvalidInput,
        "Saved conflict stages or operation changed. Refresh and review again.",
    )
}
fn argument(path: &[u8]) -> Result<OsString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(path.to_vec()))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(path)
            .map(Into::into)
            .map_err(|_| stale())
    }
}
fn records(raw: &[u8], undo: bool) -> Result<BTreeMap<Vec<u8>, Vec<ConflictStage>>> {
    if raw.len() > 4 * 1024 * 1024 || (!raw.is_empty() && !raw.ends_with(&[0])) {
        return Err(stale());
    }
    let mut entries = BTreeMap::<Vec<u8>, Vec<ConflictStage>>::new();
    for row in raw.split(|b| *b == 0).filter(|row| !row.is_empty()) {
        let tab = row.iter().position(|b| *b == b'\t').ok_or_else(stale)?;
        let path = &row[tab + 1..];
        if path.is_empty()
            || path.starts_with(b"/")
            || path
                .split(|b| *b == b'/')
                .any(|part| part.is_empty() || part == b"." || part == b"..")
        {
            return Err(stale());
        }
        let parts = row[..tab].split(|b| *b == b' ').collect::<Vec<_>>();
        if parts.len() != 3
            || !matches!(parts[0], b"100644" | b"100755" | b"120000" | b"160000")
            || !matches!(parts[1].len(), 40 | 64)
            || !parts[1].iter().all(u8::is_ascii_hexdigit)
            || parts[1].iter().all(|b| *b == b'0')
        {
            return Err(stale());
        }
        let stage = match parts[2] {
            b"0" if !undo => 0,
            b"1" if undo => 1,
            b"2" if undo => 2,
            b"3" if undo => 3,
            _ => return Err(stale()),
        };
        let stages = entries.entry(path.to_vec()).or_default();
        if stages.iter().any(|s| s.stage == stage) {
            return Err(stale());
        }
        stages.push(ConflictStage {
            stage,
            mode: String::from_utf8_lossy(parts[0]).into_owned(),
            oid: String::from_utf8_lossy(parts[1]).into_owned(),
        });
        if entries.len() > 1000 {
            return Err(stale());
        }
    }
    for stages in entries.values_mut() {
        stages.sort_by_key(|s| s.stage);
    }
    Ok(entries)
}
impl Repository {
    fn reopen_operation_identity(&self) -> Result<Vec<u8>> {
        let mut identity = Vec::new();
        for group in ["", "rebase-merge/", "rebase-apply/", "sequencer/"] {
            if !group.is_empty() {
                match std::fs::symlink_metadata(self.git_dir.join(group)) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                    _ => return Err(stale()),
                }
            }
            let names: &[&str] = match group {
                "" => &[
                    "MERGE_HEAD",
                    "CHERRY_PICK_HEAD",
                    "REVERT_HEAD",
                    "REBASE_HEAD",
                ],
                "rebase-merge/" => &[
                    "head-name",
                    "onto",
                    "orig-head",
                    "stopped-sha",
                    "git-rebase-todo",
                    "done",
                    "msgnum",
                    "end",
                ],
                "rebase-apply/" => &[
                    "head-name",
                    "onto",
                    "orig-head",
                    "original-commit",
                    "next",
                    "last",
                    "rebasing",
                    "applying",
                ],
                _ => &["head", "todo", "abort-safety"],
            };
            for name in names {
                let path = format!("{group}{name}");
                let (bytes, mode) = super::read_resolution_bytes(&self.git_dir, path.as_bytes())?;
                if !matches!(mode.as_str(), "000000" | "100644" | "100755") {
                    return Err(stale());
                }
                identity.extend(path.as_bytes());
                identity.push(0);
                identity.extend(mode.as_bytes());
                identity.push(0);
                identity.extend(bytes.len().to_string().as_bytes());
                identity.push(0);
                identity.extend(bytes);
                identity.push(0);
            }
        }
        Ok(identity)
    }
    pub fn reopen_inventory(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
    ) -> Result<ReopenInventory> {
        let mut runner = runner.for_local_inspection()?;
        if self.bare
            || expected.operations.is_empty()
            || expected.operations.iter().any(|op| {
                !matches!(
                    op.as_str(),
                    "merge" | "cherry_pick" | "revert" | "rebase" | "am" | "sequencer"
                )
            })
            || self.snapshot(&runner)? != *expected
        {
            return Err(stale());
        }
        let operation = self.reopen_operation_identity()?;
        let raw = runner.run(
            Some(&self.root),
            ["ls-files", "--resolve-undo", "-z"],
            &Cancellation::default(),
        )?;
        let parsed = records(&raw, true)?;
        let mut identity = raw;
        identity.extend(&operation);
        runner.blob_input = Some(Arc::new(identity));
        let fingerprint = runner.run(
            Some(&self.root),
            ["hash-object", "--no-filters", "--stdin"],
            &Cancellation::default(),
        )?;
        let fingerprint = String::from_utf8_lossy(&fingerprint).trim().to_owned();
        let entries = parsed
            .into_iter()
            .filter(|(path, _)| {
                !expected
                    .files
                    .iter()
                    .any(|f| f.path == *path && f.conflicted)
            })
            .map(|(path, stages)| ReopenEntry { path, stages })
            .collect();
        if self.snapshot(&runner)? != *expected || self.reopen_operation_identity()? != operation {
            return Err(stale());
        }
        Ok(ReopenInventory {
            fingerprint,
            entries,
        })
    }
    pub fn reopen_review(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        fingerprint: &str,
        index: usize,
    ) -> Result<ReopenReview> {
        let runner = runner.for_local_inspection()?;
        let inventory = self.reopen_inventory(&runner, expected)?;
        if inventory.fingerprint != fingerprint {
            return Err(stale());
        }
        let entry = inventory.entries.get(index).ok_or_else(stale)?.clone();
        let raw = runner.run(
            Some(&self.root),
            [
                OsString::from("--literal-pathspecs"),
                "ls-files".into(),
                "--stage".into(),
                "-z".into(),
                "--".into(),
                argument(&entry.path)?,
            ],
            &Cancellation::default(),
        )?;
        let mut parsed = records(&raw, false)?;
        let current = parsed
            .remove(&entry.path)
            .and_then(|mut stages| stages.pop());
        if !parsed.is_empty() {
            return Err(stale());
        }
        let recovery_ref = if let Some(current) = &current {
            // Refuse missing gitlink objects rather than fetching or losing their only pointer.
            runner.run(
                Some(&self.root),
                ["--no-replace-objects", "cat-file", "-e", &current.oid],
                &Cancellation::default(),
            )?;
            Some(format!("refs/gitdesk/recovery/conflict/{}", current.oid))
        } else {
            None
        };
        if self.reopen_inventory(&runner, expected)?.fingerprint != fingerprint {
            return Err(stale());
        }
        Ok(ReopenReview {
            fingerprint: fingerprint.into(),
            entry,
            current,
            recovery_ref,
        })
    }
    pub fn reopen_conflict(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        review: &ReopenReview,
        confirmed: bool,
    ) -> Result<()> {
        if cfg!(not(unix)) {
            return Err(GitError::new(
                ErrorKind::Unavailable,
                "Reopening conflicts requires a verified native index adapter on this platform.",
            ));
        }
        if !confirmed
            || self.reopen_review(runner, expected, &review.fingerprint, index)? != *review
        {
            return Err(stale());
        }
        let runner = runner.for_local_inspection()?;
        let transaction = ResolutionIndex::begin(self)?;
        if self.reopen_review(&runner, expected, &review.fingerprint, index)? != *review {
            return Err(stale());
        }
        let mut index_runner = runner.frozen()?;
        index_runner.index_file = Some(transaction.path.clone());
        index_runner.run(
            Some(&self.root),
            [
                OsString::from("--literal-pathspecs"),
                "update-index".into(),
                "--unresolve".into(),
                "--".into(),
                argument(&review.entry.path)?,
            ],
            &Cancellation::default(),
        )?;
        // Protect the exact previous staged content before publishing restored stages.
        if let (Some(current), Some(name)) = (&review.current, &review.recovery_ref) {
            let previous = self.ref_state(&runner, name.as_bytes())?;
            let action = match &previous {
                RefState::Missing => "create",
                RefState::Direct(oid) if oid == &current.oid => "verify",
                _ => return Err(stale()),
            };
            let input = format!("start\0{action} {name}\0{}\0prepare\0", current.oid).into_bytes();
            let mut backup = RefTransaction::new(input);
            backup.refs.push((name.as_bytes().to_vec(), previous));
            self.run_ref_transaction(&runner, expected, backup, &Cancellation::default())?;
        }
        // Ref transaction may have taken time; refuse stale source, including resolve-undo.
        if self.reopen_review(&runner, expected, &review.fingerprint, index)? != *review {
            return Err(stale());
        }
        let restored = index_runner.run(
            Some(&self.root),
            [
                OsString::from("--literal-pathspecs"),
                "ls-files".into(),
                "--unmerged".into(),
                "-z".into(),
                "--".into(),
                argument(&review.entry.path)?,
            ],
            &Cancellation::default(),
        )?;
        let mut restored = records(&restored, true)?;
        if restored.remove(&review.entry.path).as_ref() != Some(&review.entry.stages)
            || !restored.is_empty()
        {
            return Err(stale());
        }
        if let (Some(current), Some(name)) = (&review.current, &review.recovery_ref) {
            if self.ref_state(&runner, name.as_bytes())? != RefState::Direct(current.oid.clone()) {
                return Err(stale());
            }
        }
        transaction.publish(self)?;
        let after = self.snapshot(&runner)?;
        let selected = after
            .files
            .iter()
            .position(|f| f.path == review.entry.path && f.conflicted)
            .ok_or_else(stale)?;
        let stages = self.conflict_stages(&runner, &after, selected)?;
        let mut before = expected.clone();
        before.files.retain(|f| f.path != review.entry.path);
        let mut observed = after;
        observed.files.retain(|f| f.path != review.entry.path);
        if stages != review.entry.stages || before != observed {
            return Err(GitError::new(ErrorKind::InvalidInput,"Reopen returned with unexpected changes. Inspect the index and retained recovery reference; no rollback was attempted."));
        }
        Ok(())
    }
}
