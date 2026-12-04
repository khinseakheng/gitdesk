//! Local branch creation and non-forced switching. Callers hold the common-dir queue.
use crate::ref_transactions::{RefState, RefTransaction};
use crate::{
    refs::{RefKind, MAX_REFERENCES},
    Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot,
};
use std::ffi::OsString;
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
fn argument(bytes: &[u8]) -> Result<OsString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(bytes.to_vec()))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(bytes.to_vec())
            .map(OsString::from)
            .map_err(|_| invalid("This reference name cannot be represented on this platform."))
    }
}
impl Repository {
    pub(crate) fn branch_snapshot(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
    ) -> Result<Snapshot> {
        if self.bare {
            return Err(invalid("Open a working repository to manage branches."));
        }
        let fresh = self.snapshot(runner)?;
        if &fresh != expected {
            return Err(invalid(
                "Repository changed. Refresh before managing branches.",
            ));
        }
        if let Some(error) = &fresh.refs_error {
            return Err(error.clone());
        }
        for marker in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
        ] {
            match std::fs::symlink_metadata(self.git_dir.join(marker)) {
                Ok(_) => {
                    return Err(invalid(
                        "Finish or abort the active Git operation before changing branches.",
                    ))
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(crate::io_error(error)),
            }
        }
        if fresh.files.iter().any(|file| file.conflicted) {
            return Err(invalid("Resolve conflicts before changing branches."));
        }
        Ok(fresh)
    }
    fn safe_switch(&self, runner: &GitRunner) -> Result<()> {
        if !self.disabled_filter_args(runner)?.is_empty() {
            return Err(GitError::new(ErrorKind::UntrustedConfiguration, "Branch switching with configured content filters is not supported yet. Use trusted system Git to preserve filter behavior."));
        }
        Ok(())
    }
    pub fn create_branch(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        name: &str,
        start: &str,
        switch: bool,
    ) -> Result<()> {
        if name.len() > 255 || !crate::preferences::valid_branch(name) {
            return Err(invalid(
                "Enter a valid branch name up to 255 bytes, without spaces or Git revision syntax.",
            ));
        }
        if !matches!(start.len(), 40 | 64) || !start.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid(
                "Select a full commit object ID as the branch starting point.",
            ));
        }
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        if fresh.references.len() >= MAX_REFERENCES {
            return Err(crate::refs::limit());
        }
        let full_name = format!("refs/heads/{name}");
        if fresh
            .references
            .iter()
            .any(|reference| reference.name == full_name.as_bytes())
        {
            return Err(invalid(
                "A branch with this name already exists. Choose another name.",
            ));
        }
        runner
            .run(
                Some(&self.root),
                ["check-ref-format", "--branch", name],
                &Cancellation::default(),
            )
            .map_err(|error| {
                if error.kind == ErrorKind::Git {
                    invalid("Git rejected this branch name. Choose another name.")
                } else {
                    error
                }
            })?;
        let oid = runner.run(
            Some(&self.root),
            ["rev-parse", "--verify", &format!("{start}^{{commit}}")],
            &Cancellation::default(),
        )?;
        if !String::from_utf8_lossy(&oid)
            .trim()
            .eq_ignore_ascii_case(start)
        {
            return Err(invalid("The starting point must be a commit object."));
        }
        if switch {
            self.safe_switch(&runner)?;
            self.branch_snapshot(&runner, expected)?;
            if self.ref_state(&runner, full_name.as_bytes())? != RefState::Missing {
                return Err(invalid(
                    "Branch destination changed. Refresh before creating it.",
                ));
            }
            let result = runner.run(
                Some(&self.root),
                [
                    "switch",
                    "--no-guess",
                    "--no-track",
                    "--create",
                    name,
                    start,
                ],
                &Cancellation::default(),
            );
            let observed = self.snapshot(&runner)?;
            if result.is_err() {
                if observed != *expected {
                    return Err(invalid("Create and switch failed with external changes. Inspect references and working files before retrying; no rollback was attempted."));
                }
                return result.map(|_| ());
            }
            let target = observed
                .references
                .iter()
                .find(|r| r.name == full_name.as_bytes());
            let mut original_refs = expected.references.clone();
            let mut remaining = observed
                .references
                .iter()
                .filter(|r| r.name != full_name.as_bytes())
                .cloned()
                .collect::<Vec<_>>();
            for r in original_refs.iter_mut().chain(remaining.iter_mut()) {
                r.current = false;
                r.checked_out = false;
            }
            if observed.head.as_deref() != Some(start.to_ascii_lowercase().as_str())
                || observed.branch != name
                || self.ref_state(&runner, b"HEAD")?
                    != RefState::Symbolic(full_name.as_bytes().to_vec())
                || !target.is_some_and(|r| {
                    r.kind == RefKind::Local
                        && r.symbolic_target.is_none()
                        && r.oid.as_deref() == observed.head.as_deref()
                        && r.upstream.is_none()
                        && r.current
                })
                || remaining != original_refs
            {
                return Err(invalid("Create and switch returned with unexpected reference changes. Inspect references and working files before retrying; no rollback was attempted."));
            }
        } else {
            let mut input = b"start\0create ".to_vec();
            input.extend(full_name.as_bytes());
            input.push(0);
            input.extend(start.to_ascii_lowercase().as_bytes());
            input.push(0);
            input.extend(b"prepare\0");
            let mut transaction = RefTransaction::new(input);
            transaction
                .refs
                .push((full_name.into_bytes(), RefState::Missing));
            let reviewed = expected.clone();
            transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
                repo.branch_snapshot(runner, &reviewed).map(|_| ())
            }));
            transaction.reflog = Some("GitDesk: create branch".into());
            self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default())?;
        }
        Ok(())
    }
    pub fn delete_branch(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        reference_index: usize,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid("Confirm the selected local branch deletion."));
        }
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let target = fresh
            .references
            .get(reference_index)
            .ok_or_else(|| invalid("Select a current local branch."))?;
        if target.kind != RefKind::Local || target.symbolic_target.is_some() || target.oid.is_none()
        {
            return Err(invalid("Only existing local branches can be deleted."));
        }
        if target.current || target.checked_out {
            return Err(invalid(
                "Switch away from this branch in every worktree before deleting it.",
            ));
        }
        if target.short_name().starts_with(b"-") || matches!(target.short_name(), b"HEAD" | b"@") {
            return Err(invalid("Manage this ambiguous branch using system Git."));
        }
        let head = fresh
            .head
            .as_deref()
            .ok_or_else(|| invalid("A current HEAD commit is required."))?;
        let oid = target.oid.as_deref().unwrap();
        let unmerged = runner.run(
            Some(&self.root),
            ["rev-list", "--max-count=1", oid, "--not", head, "--"],
            &Cancellation::default(),
        )?;
        if !unmerged.is_empty() {
            return Err(invalid("This branch has commits not merged into the current HEAD. Merge or preserve them before deletion."));
        }
        let mut input = b"start\0delete ".to_vec();
        input.extend(&target.name);
        input.push(0);
        input.extend(oid.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        let reviewed = expected.clone();
        transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
            repo.branch_snapshot(runner, &reviewed).map(|_| ())
        }));
        self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default())?;
        // Keep branch configuration: deleting it separately could erase an external writer's settings.
        let mut wanted = expected.clone();
        wanted.references.remove(reference_index);
        if self.snapshot(&runner)? != wanted {
            return Err(invalid("Branch deletion completed with external changes. Inspect references before retrying."));
        }
        Ok(())
    }
    pub fn rename_branch(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        reference_index: usize,
        name: &str,
    ) -> Result<()> {
        if name.len() > 255 || !crate::preferences::valid_branch(name) {
            return Err(invalid("Enter a valid branch name up to 255 bytes."));
        }
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let target = fresh
            .references
            .get(reference_index)
            .ok_or_else(|| invalid("Select a current local branch."))?;
        if target.kind != RefKind::Local || target.oid.is_none() || target.symbolic_target.is_some()
        {
            return Err(invalid("Only existing local branches can be renamed."));
        }
        if target.short_name().starts_with(b"-") || matches!(target.short_name(), b"HEAD" | b"@") {
            return Err(invalid("Rename this ambiguous branch using system Git."));
        }
        if target.checked_out && !target.current {
            return Err(invalid("This branch is checked out in another worktree."));
        }
        let full = format!("refs/heads/{name}");
        if fresh
            .references
            .iter()
            .any(|reference| reference.name == full.as_bytes())
        {
            return Err(invalid("A branch with this name already exists."));
        }
        runner.run(
            Some(&self.root),
            ["check-ref-format", "--branch", name],
            &Cancellation::default(),
        )?;
        let mut args: Vec<OsString> = ["branch", "--move", "--"].map(Into::into).into();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            args.push(std::ffi::OsStr::from_bytes(target.short_name()).into());
        }
        #[cfg(not(unix))]
        args.push(
            std::str::from_utf8(target.short_name())
                .map_err(|_| invalid("Unsupported branch encoding."))?
                .into(),
        );
        args.push(name.into());
        // Preserve Git's rename semantics (configuration, reflog and current HEAD).
        // This is a preflight/postcondition guard, not an atomic external-writer lease.
        self.branch_snapshot(&runner, expected)?;
        if self.ref_state(&runner, &target.name)? != RefState::Direct(target.oid.clone().unwrap())
            || self.ref_state(&runner, full.as_bytes())? != RefState::Missing
        {
            return Err(invalid(
                "Branch source or destination changed. Refresh before renaming.",
            ));
        }
        let result = runner.run(Some(&self.root), args, &Cancellation::default());
        let observed = self.snapshot(&runner)?;
        let mut wanted = expected.clone();
        wanted.references[reference_index].name = full.into_bytes();
        wanted.references.sort_by(|a, b| a.name.cmp(&b.name));
        if target.current {
            wanted.branch = name.to_owned();
        }
        if (result.is_ok() && observed != wanted) || (result.is_err() && observed != *expected) {
            return Err(invalid("Branch rename returned with external or unexpected changes. Inspect references and branch configuration before retrying; no automatic rollback was attempted."));
        }
        result.map(|_| ())
    }
    pub fn set_branch_upstream(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        local_index: usize,
        remote_index: usize,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let local = fresh
            .references
            .get(local_index)
            .ok_or_else(|| invalid("Select a current local branch."))?;
        let remote = fresh
            .references
            .get(remote_index)
            .ok_or_else(|| invalid("Select a current remote-tracking branch."))?;
        if local.kind != RefKind::Local || local.symbolic_target.is_some() {
            return Err(invalid("An upstream can only be set for a local branch."));
        }
        if remote.kind != RefKind::Remote
            || remote.symbolic_target.is_some()
            || remote.oid.is_none()
            || remote.object_type != "commit"
            || !remote.name.starts_with(b"refs/remotes/")
        {
            return Err(invalid("Select an existing remote-tracking branch."));
        }
        let mut upstream_arg = b"--set-upstream-to=".to_vec();
        upstream_arg.extend_from_slice(&remote.name);
        runner.run(
            Some(&self.root),
            [
                OsString::from("branch"),
                argument(&upstream_arg)?,
                OsString::from("--"),
                argument(local.short_name())?,
            ],
            &Cancellation::default(),
        )?;
        let after = self.snapshot(&runner)?;
        if after
            .references
            .iter()
            .find(|reference| reference.name == local.name)
            .and_then(|reference| reference.upstream.as_deref())
            != Some(remote.name.as_slice())
        {
            return Err(invalid(
                "Git did not record the requested upstream. Refresh and inspect branch configuration.",
            ));
        }
        Ok(())
    }
    pub fn unset_branch_upstream(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        local_index: usize,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let local = fresh
            .references
            .get(local_index)
            .ok_or_else(|| invalid("Select a current local branch."))?;
        if local.kind != RefKind::Local || local.symbolic_target.is_some() {
            return Err(invalid(
                "Only a local branch can have its upstream removed.",
            ));
        }
        if local.upstream.is_none() {
            return Err(invalid("This branch does not have an upstream configured."));
        }
        let mut args: Vec<OsString> = ["branch", "--unset-upstream", "--"].map(Into::into).into();
        args.push(argument(local.short_name())?);
        runner.run(Some(&self.root), args, &Cancellation::default())?;
        let after = self.snapshot(&runner)?;
        if after
            .references
            .iter()
            .find(|reference| reference.name == local.name)
            .is_none_or(|reference| reference.upstream.is_some())
        {
            return Err(invalid(
                "Git did not remove the branch upstream. Refresh and inspect branch configuration.",
            ));
        }
        Ok(())
    }
    fn reconcile_checkout(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        result: Result<Vec<u8>>,
        head: RefState,
        oid: &str,
    ) -> Result<()> {
        let observed = self.snapshot(runner)?;
        if result.is_err() {
            if observed != *expected {
                return Err(invalid("Checkout failed with external changes. Inspect HEAD, references and working files before retrying; no rollback was attempted."));
            }
            return result.map(|_| ());
        }
        let mut before_refs = expected.references.clone();
        let mut after_refs = observed.references.clone();
        for r in before_refs.iter_mut().chain(after_refs.iter_mut()) {
            r.current = false;
            r.checked_out = false;
        }
        if before_refs != after_refs
            || observed.head.as_deref() != Some(oid)
            || self.ref_state(runner, b"HEAD")? != head
        {
            return Err(invalid("Checkout returned with unexpected HEAD or reference changes. Inspect references and working files before retrying; no rollback was attempted."));
        }
        Ok(())
    }
    pub fn checkout_commit(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        oid: &str,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed
            || !matches!(oid.len(), 40 | 64)
            || !oid.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(invalid(
                "Confirm detached checkout of a full commit object ID.",
            ));
        }
        let runner = runner.frozen()?;
        self.branch_snapshot(&runner, expected)?;
        self.safe_switch(&runner)?;
        let kind = runner.run(
            Some(&self.root),
            ["cat-file", "-t", oid],
            &Cancellation::default(),
        )?;
        if kind != b"commit\n" {
            return Err(invalid("Select a commit object."));
        }
        self.branch_snapshot(&runner, expected)?;
        let result = runner.run(
            Some(&self.root),
            ["switch", "--detach", "--no-guess", oid],
            &Cancellation::default(),
        );
        let oid = oid.to_ascii_lowercase();
        self.reconcile_checkout(
            &runner,
            expected,
            result,
            RefState::Direct(oid.clone()),
            &oid,
        )
    }
    pub fn switch_branch(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        reference_index: usize,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let target = fresh
            .references
            .get(reference_index)
            .ok_or_else(|| invalid("Select a current local branch."))?;
        if target.kind != RefKind::Local || target.oid.is_none() || target.symbolic_target.is_some()
        {
            return Err(invalid(
                "Only existing local branches can be switched in this workflow.",
            ));
        }
        if target.short_name().starts_with(b"-") || matches!(target.short_name(), b"HEAD" | b"@") {
            return Err(invalid("This branch name is ambiguous with Git revision syntax. Use system Git to rename it before switching."));
        }
        if target.current {
            return Ok(());
        }
        if target.checked_out {
            return Err(invalid(
                "This branch is checked out in another worktree. Open that worktree instead.",
            ));
        }
        self.safe_switch(&runner)?;
        let mut args: Vec<OsString> = ["switch", "--no-guess", "--"].map(Into::into).into();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            args.push(std::ffi::OsStr::from_bytes(target.short_name()).into());
        }
        #[cfg(not(unix))]
        args.push(
            std::str::from_utf8(target.short_name())
                .map_err(|_| invalid("This branch name has unsupported encoding."))?
                .into(),
        );
        self.branch_snapshot(&runner, expected)?;
        if self.ref_state(&runner, &target.name)? != RefState::Direct(target.oid.clone().unwrap()) {
            return Err(invalid("Branch target changed. Refresh before switching."));
        }
        let result = runner.run(Some(&self.root), args, &Cancellation::default());
        self.reconcile_checkout(
            &runner,
            expected,
            result,
            RefState::Symbolic(target.name.clone()),
            target.oid.as_deref().unwrap(),
        )
    }
}

impl Repository {
    pub fn fast_forward_upstream(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid("Confirm the reviewed fast-forward update."));
        }
        let runner = runner.frozen()?;
        let before = self.branch_snapshot(&runner, expected)?;
        if !before.files.is_empty() {
            return Err(invalid("A clean working directory and index are required."));
        }
        self.safe_switch(&runner)?;
        let branch = before
            .references
            .iter()
            .find(|r| r.kind == RefKind::Local && r.current)
            .ok_or_else(|| invalid("Select an existing local branch."))?;
        let upstream = branch
            .upstream
            .as_ref()
            .ok_or_else(|| invalid("Configure an upstream first."))?;
        let target = before
            .references
            .iter()
            .find(|r| &r.name == upstream)
            .and_then(|r| r.oid.as_ref())
            .ok_or_else(|| invalid("Fetch the upstream first."))?;
        let tracking = self
            .branch_tracking(&runner, &before)?
            .into_iter()
            .find(|r| r.name == branch.name)
            .ok_or_else(|| invalid("Tracking history is unavailable."))?;
        if tracking.ahead != Some(0) || tracking.behind.is_none_or(|n| n == 0) || tracking.gone {
            return Err(invalid("The reviewed branch cannot be fast-forwarded."));
        }
        if self.snapshot(&runner)? != before {
            return Err(invalid("Repository changed. Review again."));
        }
        let result = runner.run(
            Some(&self.root),
            [
                "-c",
                "protocol.file.allow=never",
                "-c",
                "protocol.https.allow=never",
                "-c",
                "protocol.ssh.allow=never",
                "merge",
                "--ff-only",
                "--no-edit",
                "--no-autostash",
                "--no-squash",
                "--no-verify-signatures",
                "--no-overwrite-ignore",
                "--",
                target,
            ],
            &Cancellation::default(),
        );
        let after = self.snapshot(&runner)?;
        let mut wanted = before.clone();
        wanted.head = Some(target.clone());
        for reference in &mut wanted.references {
            if reference.name == branch.name {
                reference.oid = Some(target.clone());
            }
        }
        if (result.is_ok() && after != wanted) || (result.is_err() && after != before) {
            return Err(invalid(
                "Fast-forward needs repository review. No automatic rollback was attempted.",
            ));
        }
        result.map(|_| ())
    }
}

impl Repository {
    pub fn create_lightweight_tag(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        name: &str,
        oid: &str,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        self.branch_snapshot(&runner, expected)?;
        if name.is_empty()
            || name.len() > 1024
            || name.starts_with('-')
            || name.chars().any(char::is_control)
            || !matches!(oid.len(), 40 | 64)
            || !oid.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid(
                "Enter a valid tag name and select a full commit object ID.",
            ));
        }
        let reference = format!("refs/tags/{name}");
        runner
            .run(
                Some(&self.root),
                ["check-ref-format", &reference],
                &Cancellation::default(),
            )
            .map_err(|error| {
                if error.kind == ErrorKind::Git {
                    invalid("Git rejected this tag name.")
                } else {
                    error
                }
            })?;
        if expected
            .references
            .iter()
            .any(|r| r.name == reference.as_bytes())
            || expected.references.len() >= MAX_REFERENCES
        {
            return Err(invalid(
                "Tag already exists or reference limit reached. Existing tags are never replaced.",
            ));
        }
        let oid = oid.to_ascii_lowercase();
        if runner.run(
            Some(&self.root),
            ["cat-file", "-t", &oid],
            &Cancellation::default(),
        )? != b"commit\n"
        {
            return Err(invalid(
                "A lightweight tag must target the selected commit object.",
            ));
        }
        if self.snapshot(&runner)? != *expected {
            return Err(invalid("Repository changed during tag creation review."));
        }
        let mut input = b"start\0create ".to_vec();
        input.extend(reference.as_bytes());
        input.push(0);
        input.extend(oid.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        transaction
            .refs
            .push((reference.as_bytes().to_vec(), RefState::Missing));
        let result =
            self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default());
        let mut after = expected.clone();
        after.references.push(crate::refs::Reference {
            name: reference.into_bytes(),
            oid: Some(oid),
            object_type: "commit".into(),
            target_oid: None,
            symbolic_target: None,
            upstream: None,
            kind: RefKind::Tag,
            current: false,
            checked_out: false,
        });
        after.references.sort_by(|a, b| a.name.cmp(&b.name));
        let observed = self.snapshot(&runner)?;
        if (result.is_ok() && observed != after) || (result.is_err() && observed != *expected) {
            return Err(invalid(
                "Tag creation returned with unexpected changes. Inspect Activity and references.",
            ));
        }
        result.map(|_| ())
    }
}

pub struct TagAnnotation<'a> {
    pub message: &'a str,
    pub identity: &'a str,
}
impl Repository {
    pub fn tagger_identity(&self, runner: &GitRunner) -> Result<String> {
        let raw = runner.run(
            Some(&self.root),
            ["var", "GIT_COMMITTER_IDENT"],
            &Cancellation::default(),
        )?;
        let text = std::str::from_utf8(&raw)
            .map_err(|_| invalid("Git tagger identity encoding is unsupported."))?;
        let (prefix, _) = text.rsplit_once("> ").ok_or_else(|| {
            invalid("Configure a valid Git name and email before annotating tags.")
        })?;
        let (name, email) = prefix.rsplit_once(" <").ok_or_else(|| {
            invalid("Configure a valid Git name and email before annotating tags.")
        })?;
        if name.trim().is_empty()
            || email.trim().is_empty()
            || prefix.len() > 4096
            || prefix.chars().any(char::is_control)
        {
            return Err(invalid(
                "Configure a valid Git name and email before annotating tags.",
            ));
        }
        Ok(format!("{prefix}>"))
    }
    pub fn create_annotated_tag(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        name: &str,
        oid: &str,
        annotation: TagAnnotation<'_>,
    ) -> Result<()> {
        let runner = runner.for_local_inspection()?;
        self.branch_snapshot(&runner, expected)?;
        if name.is_empty()
            || name.len() > 1024
            || name.starts_with('-')
            || name.chars().any(char::is_control)
            || !matches!(oid.len(), 40 | 64)
            || !oid.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid("Enter a valid tag name and full commit object ID."));
        }
        if annotation.message.trim().is_empty()
            || annotation.message.len() > 16_000
            || annotation.message.contains('\0')
        {
            return Err(invalid(
                "Enter an annotation up to 16,000 bytes without NUL characters.",
            ));
        }
        let reference = format!("refs/tags/{name}");
        runner.run(
            Some(&self.root),
            ["check-ref-format", &reference],
            &Cancellation::default(),
        )?;
        if expected
            .references
            .iter()
            .any(|r| r.name == reference.as_bytes())
            || expected.references.len() >= MAX_REFERENCES
        {
            return Err(invalid(
                "Tag already exists or reference limit reached. Existing tags are never replaced.",
            ));
        }
        let oid = oid.to_ascii_lowercase();
        if runner.run(
            Some(&self.root),
            ["cat-file", "-t", &oid],
            &Cancellation::default(),
        )? != b"commit\n"
        {
            return Err(invalid("Select a commit object for this tag."));
        }
        if self.tagger_identity(&runner)? != annotation.identity {
            return Err(invalid("Git tagger identity changed. Review it again."));
        }
        if self.snapshot(&runner)? != *expected {
            return Err(invalid("Repository changed during tag review."));
        }
        let message = if annotation.message.ends_with('\n') {
            annotation.message.to_owned()
        } else {
            format!("{}\n", annotation.message)
        };
        let full_identity = runner.run(
            Some(&self.root),
            ["var", "GIT_COMMITTER_IDENT"],
            &Cancellation::default(),
        )?;
        let full_identity = std::str::from_utf8(&full_identity)
            .ok()
            .and_then(|s| s.strip_suffix('\n'))
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or_else(|| invalid("Review a valid Git tagger identity."))?;
        let (prefix, _) = full_identity
            .rsplit_once("> ")
            .ok_or_else(|| invalid("Review a valid Git tagger identity."))?;
        if format!("{prefix}>") != annotation.identity {
            return Err(invalid("Git tagger identity changed. Review it again."));
        }
        let object =
            format!("object {oid}\ntype commit\ntag {name}\ntagger {full_identity}\n\n{message}")
                .into_bytes();
        let mut writer = runner.frozen()?;
        writer.tag_object_input = Some(std::sync::Arc::new(object.clone()));
        let written = writer.run(
            Some(&self.root),
            ["--no-replace-objects", "mktag"],
            &Cancellation::default(),
        )?;
        let new_oid = std::str::from_utf8(&written)
            .ok()
            .and_then(|s| s.strip_suffix('\n'))
            .filter(|s| s.len() == oid.len() && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| invalid("Git returned an invalid annotation object."))?;
        if runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "tag", new_oid],
            &Cancellation::default(),
        )? != object
        {
            return Err(invalid(
                "Git annotation object needs inspection before retrying.",
            ));
        }
        let mut input = b"start\0create ".to_vec();
        input.extend(reference.as_bytes());
        input.push(0);
        input.extend(new_oid.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        transaction
            .refs
            .push((reference.as_bytes().to_vec(), RefState::Missing));
        let guarded_snapshot = expected.clone();
        let identity = annotation.identity.to_owned();
        transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
            repo.branch_snapshot(runner, &guarded_snapshot)?;
            if repo.tagger_identity(runner)? != identity {
                return Err(invalid("Git tagger identity changed. Review it again."));
            }
            Ok(())
        }));
        let result =
            self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default());
        let after = self.snapshot(&runner)?;
        if result.is_err() {
            if after != *expected {
                return Err(invalid("Tag creation failed with external changes. Inspect references before retrying."));
            }
            return result.map(|_| ());
        }
        let tag = after
            .references
            .iter()
            .find(|r| r.name == reference.as_bytes())
            .ok_or_else(|| invalid("Annotated tag was not created."))?;
        if tag.object_type != "tag" || tag.target_oid.as_deref() != Some(&oid) {
            return Err(invalid("Annotated tag target needs review."));
        }
        let raw = runner.run(
            Some(&self.root),
            [
                "cat-file",
                "tag",
                tag.oid
                    .as_deref()
                    .ok_or_else(|| invalid("Tag object is missing."))?,
            ],
            &Cancellation::default(),
        )?;
        let split = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or_else(|| invalid("Tag annotation is malformed."))?;
        let header = String::from_utf8_lossy(&raw[..split]);
        if &raw[split + 2..] != message.as_bytes()
            || !header
                .lines()
                .any(|line| line.starts_with(&format!("tagger {} ", annotation.identity)))
        {
            return Err(invalid(
                "Tag annotation or identity needs reconciliation review.",
            ));
        }
        let mut wanted = expected.clone();
        wanted.references.push(tag.clone());
        wanted.references.sort_by(|a, b| a.name.cmp(&b.name));
        if after != wanted {
            return Err(invalid(
                "Tag creation returned with unexpected repository changes.",
            ));
        }
        Ok(())
    }
}

impl Repository {
    pub fn delete_local_tag(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid("Confirm deletion of the selected local tag."));
        }
        let runner = runner.frozen()?;
        self.branch_snapshot(&runner, expected)?;
        let tag = expected
            .references
            .get(index)
            .filter(|r| {
                r.kind == RefKind::Tag
                    && r.symbolic_target.is_none()
                    && !r.current
                    && !r.checked_out
            })
            .ok_or_else(|| invalid("Select a regular local tag to delete."))?;
        let oid = tag
            .oid
            .as_ref()
            .ok_or_else(|| invalid("The selected tag object is unavailable."))?;
        let mut input = b"start\0delete ".to_vec();
        input.extend(&tag.name);
        input.push(0);
        input.extend(oid.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let result = self.run_ref_transaction(
            &runner,
            expected,
            RefTransaction::new(input),
            &Cancellation::default(),
        );
        let after = self.snapshot(&runner)?;
        let mut wanted = expected.clone();
        wanted.references.retain(|r| r.name != tag.name);
        if (result.is_ok() && after != wanted) || (result.is_err() && after != *expected) {
            return Err(invalid("Tag deletion returned with external or unexpected changes. Inspect references before retrying."));
        }
        result.map(|_| ())
    }
}

/// A generation-bound tag source. Raw reference bytes stay native; checkout uses
/// the immutable peeled commit rather than reinterpreting a mutable tag name.
pub struct TagCommitTarget {
    snapshot: Snapshot,
    index: usize,
    pub name: Vec<u8>,
    pub tag_oid: String,
    pub commit_oid: String,
}
impl Repository {
    pub fn tag_commit_target(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
    ) -> Result<TagCommitTarget> {
        let runner = runner.frozen()?;
        let fresh = self.branch_snapshot(&runner, expected)?;
        let tag = fresh
            .references
            .get(index)
            .filter(|r| {
                r.kind == RefKind::Tag
                    && r.symbolic_target.is_none()
                    && matches!(r.object_type.as_str(), "tag" | "commit")
            })
            .ok_or_else(|| invalid("Choose a regular local tag pointing to a commit."))?;
        let oid = tag
            .oid
            .as_deref()
            .filter(|oid| {
                matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or_else(|| invalid("The selected tag object is unavailable."))?;
        let raw = runner
            .run(
                Some(&self.root),
                [
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{oid}^{{commit}}"),
                ],
                &Cancellation::default(),
            )
            .map_err(|error| {
                if error.kind == ErrorKind::Git {
                    invalid("This tag does not resolve to an available commit.")
                } else {
                    error
                }
            })?;
        let commit = std::str::from_utf8(&raw)
            .ok()
            .and_then(|raw| raw.strip_suffix('\n'))
            .filter(|oid| {
                matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or_else(|| invalid("Git returned an invalid tag commit target."))?;
        if self.snapshot(&runner)? != fresh {
            return Err(invalid(
                "The tag or repository changed during target inspection.",
            ));
        }
        Ok(TagCommitTarget {
            snapshot: fresh.clone(),
            index,
            name: tag.name.clone(),
            tag_oid: oid.into(),
            commit_oid: commit.into(),
        })
    }
    fn validate_tag_commit_target(
        &self,
        runner: &GitRunner,
        target: &TagCommitTarget,
    ) -> Result<()> {
        let fresh = self.tag_commit_target(runner, &target.snapshot, target.index)?;
        if fresh.name != target.name
            || fresh.tag_oid != target.tag_oid
            || fresh.commit_oid != target.commit_oid
        {
            return Err(invalid(
                "The reviewed tag target changed. Select the tag again.",
            ));
        }
        Ok(())
    }
    fn tag_source_unchanged(&self, runner: &GitRunner, target: &TagCommitTarget) -> Result<()> {
        let after = self.snapshot(runner)?;
        if after.refs_error.is_some()
            || !after.references.iter().any(|r| {
                r.kind == RefKind::Tag
                    && r.name == target.name
                    && r.oid.as_ref() == Some(&target.tag_oid)
                    && r.symbolic_target.is_none()
            })
        {
            return Err(invalid("The tag changed during the operation. Inspect repository state before retrying; no rollback was attempted."));
        }
        Ok(())
    }
    pub fn create_branch_from_tag(
        &self,
        runner: &GitRunner,
        target: &TagCommitTarget,
        name: &str,
        switch: bool,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        self.validate_tag_commit_target(&runner, target)?;
        self.create_branch(&runner, &target.snapshot, name, &target.commit_oid, switch)?;
        self.tag_source_unchanged(&runner, target)
    }
    pub fn checkout_tag(
        &self,
        runner: &GitRunner,
        target: &TagCommitTarget,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid(
                "Confirm checkout of this tag in detached HEAD mode.",
            ));
        }
        let runner = runner.frozen()?;
        self.validate_tag_commit_target(&runner, target)?;
        self.checkout_commit(&runner, &target.snapshot, &target.commit_oid, true)?;
        self.tag_source_unchanged(&runner, target)
    }
}

impl Repository {
    pub fn annotate_lightweight_tag(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        annotation: TagAnnotation<'_>,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid(
                "Confirm conversion of this local lightweight tag to an annotated tag.",
            ));
        }
        if annotation.message.trim().is_empty()
            || annotation.message.len() > 16_000
            || annotation.message.contains('\0')
        {
            return Err(invalid(
                "Enter an annotation up to 16,000 bytes without NUL characters.",
            ));
        }
        let runner = runner.for_local_inspection()?;
        self.branch_snapshot(&runner, expected)?;
        let tag = expected.references.get(index).filter(|r| {
            r.kind == RefKind::Tag && r.object_type == "commit" && r.symbolic_target.is_none() && !r.current && !r.checked_out
        }).ok_or_else(|| invalid("Choose a lightweight local commit tag. Existing annotations and signatures cannot be replaced here."))?;
        if tag.name.len() > 1024 || !crate::refs::ref_name(&tag.name) {
            return Err(invalid(
                "The selected tag name is unsupported for annotation.",
            ));
        }
        let oid = tag
            .oid
            .as_deref()
            .filter(|oid| {
                matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or_else(|| invalid("The selected tag object is unavailable."))?;
        if runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "-t", oid],
            &Cancellation::default(),
        )? != b"commit\n"
        {
            return Err(invalid(
                "Choose a lightweight tag pointing directly to a commit.",
            ));
        }
        if self.tagger_identity(&runner)? != annotation.identity {
            return Err(invalid("Git tagger identity changed. Review it again."));
        }
        let full_identity = runner.run(
            Some(&self.root),
            ["var", "GIT_COMMITTER_IDENT"],
            &Cancellation::default(),
        )?;
        let full_identity = std::str::from_utf8(&full_identity)
            .ok()
            .and_then(|s| s.strip_suffix('\n'))
            .filter(|s| !s.chars().any(char::is_control))
            .ok_or_else(|| invalid("Review a valid Git tagger identity."))?;
        let (prefix, _) = full_identity
            .rsplit_once("> ")
            .ok_or_else(|| invalid("Review a valid Git tagger identity."))?;
        if format!("{prefix}>") != annotation.identity {
            return Err(invalid("Git tagger identity changed. Review it again."));
        }
        let message = if annotation.message.ends_with('\n') {
            annotation.message.to_owned()
        } else {
            format!("{}\n", annotation.message)
        };
        let mut object = format!("object {oid}\ntype commit\ntag ").into_bytes();
        object.extend(tag.short_name());
        object.extend(format!("\ntagger {full_identity}\n\n{message}").as_bytes());
        let mut writer = runner.frozen()?;
        writer.tag_object_input = Some(std::sync::Arc::new(object.clone()));
        let written = writer.run(
            Some(&self.root),
            ["--no-replace-objects", "mktag"],
            &Cancellation::default(),
        )?;
        let new_oid = std::str::from_utf8(&written)
            .ok()
            .and_then(|s| s.strip_suffix('\n'))
            .filter(|s| s.len() == oid.len() && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| invalid("Git returned an invalid annotation object."))?;
        if runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "tag", new_oid],
            &Cancellation::default(),
        )? != object
        {
            return Err(invalid(
                "Git annotation object needs inspection before retrying.",
            ));
        }
        // Object creation is deliberately separate from the one-ref compare-and-swap.
        // A stale/refused update may leave an unreachable object for normal Git GC.
        self.branch_snapshot(&runner, expected)?;
        let mut input = b"start\0update ".to_vec();
        input.extend(&tag.name);
        input.push(0);
        input.extend(new_oid.as_bytes());
        input.push(0);
        input.extend(oid.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        let guarded_snapshot = expected.clone();
        transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
            repo.branch_snapshot(runner, &guarded_snapshot).map(|_| ())
        }));
        let result =
            self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default());
        let after = self.snapshot(&runner)?;
        let mut wanted = expected.clone();
        wanted.references[index].oid = Some(new_oid.into());
        wanted.references[index].object_type = "tag".into();
        wanted.references[index].target_oid = Some(oid.into());
        if (result.is_ok() && after != wanted) || (result.is_err() && after != *expected) {
            return Err(invalid("Tag annotation returned with external or unexpected changes. Inspect Activity and references before retrying; no rollback was attempted."));
        }
        result.map(|_| ())
    }
}

impl Repository {
    /// Local-only prerequisite for the reviewed tag-movement UI; callers hold the common-dir queue.
    pub fn move_lightweight_tag(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        commit: &str,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed
            || !matches!(commit.len(), 40 | 64)
            || !commit.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid(
                "Confirm movement of the selected lightweight tag to a full commit object ID.",
            ));
        }
        let runner = runner.for_local_inspection()?;
        self.branch_snapshot(&runner, expected)?;
        let tag = expected.references.get(index).filter(|r| r.kind == RefKind::Tag && r.object_type == "commit" && r.symbolic_target.is_none())
            .ok_or_else(|| invalid("Select a local lightweight commit tag. Annotated and signed tags cannot be moved here."))?;
        let old = tag
            .oid
            .as_deref()
            .ok_or_else(|| invalid("Tag object is unavailable."))?;
        let commit = commit.to_ascii_lowercase();
        if runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "-t", &commit],
            &Cancellation::default(),
        )? != b"commit\n"
        {
            return Err(invalid("Select a commit object as the new tag target."));
        }
        if old == commit {
            return Err(invalid("The tag already points to this commit."));
        }
        let mut input = b"start\0update ".to_vec();
        input.extend(&tag.name);
        input.push(0);
        input.extend(commit.as_bytes());
        input.push(0);
        input.extend(old.as_bytes());
        input.push(0);
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        let reviewed = expected.clone();
        transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
            repo.branch_snapshot(runner, &reviewed).map(|_| ())
        }));
        let result =
            self.run_ref_transaction(&runner, expected, transaction, &Cancellation::default());
        let observed = self.snapshot(&runner)?;
        let mut wanted = expected.clone();
        wanted.references[index].oid = Some(commit);
        if result.is_err() && observed == wanted {
            return Err(invalid("The local tag now points to the requested commit, but Git completion was not confirmed. Inspect the tag and Activity before retrying; no retry or rollback was attempted."));
        }
        if (result.is_ok() && observed != wanted) || (result.is_err() && observed != *expected) {
            return Err(invalid("Tag movement returned with external changes. Inspect references before retrying; no rollback was attempted."));
        }
        result.map(|_| ())
    }
}
