//! Native-only prepared transactions. Git owns every lock and ref write.
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot};
use std::{ffi::OsString, sync::Arc, time::Duration};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RefState {
    Missing,
    Direct(String),
    Symbolic(Vec<u8>),
}
pub(crate) type Validation = Arc<dyn Fn(&Repository, &GitRunner) -> Result<()> + Send + Sync>;
pub(crate) struct RefTransaction {
    pub input: Vec<u8>,
    pub refs: Vec<(Vec<u8>, RefState)>,
    pub reflog: Option<String>,
    pub validate: Option<Validation>,
}
impl RefTransaction {
    pub fn new(input: Vec<u8>) -> Self {
        Self {
            input,
            refs: Vec::new(),
            reflog: None,
            validate: None,
        }
    }
}
fn stale() -> GitError {
    GitError::new(ErrorKind::InvalidInput, "Reference shape or repository state changed. Refresh and review before retrying; no automatic rollback was attempted.")
}
fn argument(name: &[u8]) -> Result<OsString> {
    if name != b"HEAD" && !crate::refs::ref_name(name) {
        return Err(stale());
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(name.to_vec()))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(name)
            .map(Into::into)
            .map_err(|_| stale())
    }
}
fn oid(raw: &[u8]) -> Result<String> {
    if !matches!(raw.len(), 40 | 64)
        || !raw.iter().all(u8::is_ascii_hexdigit)
        || raw.iter().all(|b| *b == b'0')
    {
        return Err(stale());
    }
    String::from_utf8(raw.to_vec()).map_err(|_| stale())
}
impl Repository {
    /// Inspect immediate symbolic state, including dangling refs omitted by for-each-ref.
    pub(crate) fn ref_state(&self, runner: &GitRunner, name: &[u8]) -> Result<RefState> {
        let name_arg = argument(name)?;
        let args: Vec<OsString> = ["symbolic-ref", "--no-recurse", "--quiet"]
            .map(Into::into)
            .into_iter()
            .chain([name_arg.clone()])
            .collect();
        let symbolic = runner.run_internal(
            Some(&self.root),
            args,
            &Cancellation::default(),
            None,
            true,
            None,
        )?;
        if !symbolic.is_empty() {
            let target = symbolic
                .strip_suffix(b"\n")
                .filter(|v| crate::refs::ref_name(v))
                .ok_or_else(stale)?;
            return Ok(RefState::Symbolic(target.to_vec()));
        }
        if name == b"HEAD" {
            let value = runner.run_internal(
                Some(&self.root),
                ["rev-parse", "--verify", "--quiet", "HEAD"],
                &Cancellation::default(),
                None,
                true,
                None,
            )?;
            return if value.is_empty() {
                Ok(RefState::Missing)
            } else {
                Ok(RefState::Direct(oid(value
                    .strip_suffix(b"\n")
                    .ok_or_else(stale)?)?))
            };
        }
        let args: Vec<OsString> = [
            "for-each-ref",
            "--count=10001",
            "--format=%(refname)%00%(objectname)%00",
            "--",
        ]
        .map(Into::into)
        .into_iter()
        .chain([name_arg])
        .collect();
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        for record in raw
            .split(|b| *b == b'\n')
            .filter(|record| !record.is_empty())
        {
            let fields: Vec<_> = record.split(|b| *b == 0).collect();
            if fields.len() != 3 || !fields[2].is_empty() {
                return Err(stale());
            }
            if fields[0] == name {
                return Ok(RefState::Direct(oid(fields[1])?));
            }
        }
        Ok(RefState::Missing)
    }
    pub(crate) fn run_ref_transaction(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        transaction: RefTransaction,
        cancel: &Cancellation,
    ) -> Result<Vec<u8>> {
        let mut isolated = runner.for_local_inspection()?;
        if expected.refs_error.is_some() || self.snapshot(&isolated)? != *expected {
            return Err(stale());
        }
        for (name, state) in &transaction.refs {
            if &self.ref_state(&isolated, name)? != state {
                return Err(stale());
            }
        }
        isolated.ref_transaction_input = Some(Arc::new(transaction.input));
        let repo = self.clone();
        let expected = expected.clone();
        let mut guard_runner = runner.for_local_inspection()?;
        guard_runner.timeout = guard_runner.timeout.min(Duration::from_secs(15));
        let refs = transaction.refs;
        let validate = transaction.validate;
        isolated.ref_transaction_guard = Some(Arc::new(move || {
            if repo.snapshot(&guard_runner)? != expected {
                return Err(stale());
            }
            for (name, state) in &refs {
                if &repo.ref_state(&guard_runner, name)? != state {
                    return Err(stale());
                }
            }
            if let Some(validate) = &validate {
                validate(&repo, &guard_runner)?;
            }
            Ok(())
        }));
        let mut args = vec!["update-ref".to_owned(), "--no-deref".to_owned()];
        if let Some(message) = transaction.reflog {
            if message.contains(['\0', '\n', '\r']) || message.len() > 200 {
                return Err(stale());
            }
            args.extend(["-m".into(), message]);
        }
        args.extend(["--stdin".into(), "-z".into()]);
        isolated.run(Some(&self.root), args, cancel)
    }
}
