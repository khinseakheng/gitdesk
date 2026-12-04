//! Local remote configuration. No transport is contacted.
use crate::ref_transactions::{RefState, RefTransaction};
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result};
use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub handle: String,
    pub name: String,
    pub url: String,
    pub editable: bool,
}
#[derive(Debug, Clone)]
pub struct Remotes {
    pub revision: String,
    pub entries: Vec<Remote>,
}
pub enum RemoteChange<'a> {
    Add { name: &'a str, url: &'a str },
    Edit { handle: &'a str, url: &'a str },
    Remove { handle: &'a str, confirmed: bool },
}
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !name.starts_with('-')
}
fn safe_url(url: &str) -> bool {
    url.len() <= 4096
        && crate::validate_clone_source(url).is_ok()
        && !url.contains(['?', '#'])
        && !url
            .split_once('@')
            .is_some_and(|(user, _)| !url.contains("://") && user.contains(':'))
        && !url.chars().any(char::is_control)
}
impl Repository {
    fn remote_config(&self, runner: &GitRunner, local: bool) -> Result<Vec<u8>> {
        let mut args = vec!["config"];
        if local {
            args.extend(["--local", "--no-includes"]);
        }
        args.extend(["--null", "--list"]);
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        let mut records: Vec<&[u8]> = raw
            .split(|b| *b == 0)
            .filter(|r| r.starts_with(b"remote."))
            .collect();
        records.sort();
        Ok(records
            .into_iter()
            .flat_map(|r| r.iter().copied().chain([0]))
            .collect())
    }
    pub fn remotes(&self, runner: &GitRunner) -> Result<Remotes> {
        let raw = self.remote_config(runner, false)?;
        let local = self.remote_config(runner, true)?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.common_dir.hash(&mut hash);
        raw.hash(&mut hash);
        let revision = format!("{:016x}", hash.finish());
        let mut values: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let split = record
                .iter()
                .position(|b| *b == b'\n')
                .ok_or_else(|| invalid("Malformed remote configuration."))?;
            let key = std::str::from_utf8(&record[..split])
                .map_err(|_| invalid("Remote configuration has unsupported encoding."))?;
            let value = std::str::from_utf8(&record[split + 1..])
                .map_err(|_| invalid("Remote configuration has unsupported encoding."))?;
            let rest = key
                .strip_prefix("remote.")
                .ok_or_else(|| invalid("Malformed remote key."))?;
            let (name, property) = rest
                .rsplit_once('.')
                .ok_or_else(|| invalid("Malformed remote key."))?;
            values
                .entry(name.into())
                .or_default()
                .push((property.into(), value.into()));
        }
        let entries = values
            .into_iter()
            .enumerate()
            .map(|(index, (name, properties))| {
                let urls: Vec<_> = properties.iter().filter(|(key, _)| key == "url").collect();
                let url = urls.first().map(|(_, url)| url.as_str()).unwrap_or("");
                let editable = raw == local
                    && safe_name(&name)
                    && urls.len() == 1
                    && safe_url(url)
                    && properties
                        .iter()
                        .all(|(key, _)| ["url", "fetch"].contains(&key.as_str()));
                let editable = editable
                    && properties
                        .iter()
                        .filter(|(key, _)| key == "fetch")
                        .all(|(_, value)| value == &format!("+refs/heads/*:refs/remotes/{name}/*"));
                Remote {
                    handle: format!("remote:{revision}:{index}"),
                    name,
                    url: if safe_url(url) {
                        url.into()
                    } else {
                        "(URL hidden: unsupported or contains credentials)".into()
                    },
                    editable,
                }
            })
            .collect();
        Ok(Remotes { revision, entries })
    }
    pub fn change_remote(
        &self,
        runner: &GitRunner,
        revision: &str,
        change: RemoteChange<'_>,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        let current = self.remotes(&runner)?;
        if current.revision != revision {
            return Err(invalid(
                "Remote configuration changed. Refresh and review again.",
            ));
        }
        if self.remote_config(&runner, false)? != self.remote_config(&runner, true)? {
            return Err(invalid(
                "Inherited remote configuration must be managed using system Git.",
            ));
        }
        let before = self.snapshot(&runner)?;
        let resolve = |handle: &str| {
            current
                .entries
                .iter()
                .find(|r| r.handle == handle && r.editable)
                .ok_or_else(|| invalid("Select a supported current local remote."))
        };
        let args = match change {
            RemoteChange::Add { name, url } => {
                if !safe_name(name)
                    || !safe_url(url)
                    || current.entries.iter().any(|r| r.name == name)
                {
                    return Err(invalid("Use a unique remote name and a safe HTTPS, SSH or local URL without credentials."));
                }
                vec!["remote", "add", "--", name, url]
            }
            RemoteChange::Edit { handle, url } => {
                if !safe_url(url) {
                    return Err(invalid(
                        "Enter a safe HTTPS, SSH or local URL without credentials.",
                    ));
                }
                let remote = resolve(handle)?;
                vec!["remote", "set-url", "--", &remote.name, url]
            }
            RemoteChange::Remove { handle, confirmed } => {
                if !confirmed {
                    return Err(invalid(
                        "Confirm removal of this remote and its local tracking references.",
                    ));
                }
                let remote = resolve(handle)?;
                vec!["remote", "remove", "--", &remote.name]
            }
        };
        runner.run(Some(&self.root), args, &Cancellation::default())
            .map_err(|_| invalid("Git could not update remote configuration. Refresh and inspect repository configuration."))?;
        let after = self.snapshot(&runner)?;
        if before.head != after.head || before.branch != after.branch || before.files != after.files
        {
            return Err(invalid(
                "Unexpected repository changes. Review repository state before retrying.",
            ));
        }
        let updated = self.remotes(&runner)?;
        let correct = match change {
            RemoteChange::Add { name, url } => updated
                .entries
                .iter()
                .any(|r| r.name == name && r.url == url),
            RemoteChange::Edit { handle, url } => {
                let name = &resolve(handle)?.name;
                updated
                    .entries
                    .iter()
                    .any(|r| &r.name == name && r.url == url)
            }
            RemoteChange::Remove { handle, .. } => {
                let name = &resolve(handle)?.name;
                !updated.entries.iter().any(|r| &r.name == name)
            }
        };
        if !correct {
            return Err(invalid(
                "Remote update could not be verified. Refresh before retrying.",
            ));
        }
        Ok(())
    }
}

impl Repository {
    pub fn fetch_https_target(
        &self,
        runner: &GitRunner,
        revision: &str,
        handle: &str,
    ) -> Result<String> {
        let inventory = self.remotes(runner)?;
        if inventory.revision != revision {
            return Err(invalid(
                "Remote configuration changed. Fetch again before signing in.",
            ));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == handle && r.editable)
            .ok_or_else(|| invalid("Remote is unavailable for HTTPS sign-in."))?;
        let raw = runner.run(
            Some(&self.root),
            ["remote", "get-url", "--", &remote.name],
            &Cancellation::default(),
        )?;
        let url = std::str::from_utf8(&raw)
            .map_err(|_| invalid("Unsupported remote encoding."))?
            .trim_end_matches('\n');
        crate::https_auth::endpoint_host(url)?;
        Ok(url.into())
    }
    /// Fetch branch objects into one remote namespace; never checkout, merge or prune.
    pub fn fetch_remote(
        &self,
        runner: &GitRunner,
        revision: &str,
        handle: &str,
        cancel: &Cancellation,
        progress: Option<crate::ProgressCallback>,
    ) -> Result<()> {
        self.fetch_remote_with_auth(runner, revision, handle, cancel, progress, false)
    }
    pub fn fetch_remote_with_auth(
        &self,
        runner: &GitRunner,
        revision: &str,
        handle: &str,
        cancel: &Cancellation,
        progress: Option<crate::ProgressCallback>,
        allow_system_helpers: bool,
    ) -> Result<()> {
        let runner = runner.frozen()?;
        runner
            .configuration()?
            .network
            .check_arguments(&["fetch".into()])?;
        let inventory = self.remotes(&runner)?;
        if inventory.revision != revision {
            return Err(invalid(
                "Remote configuration changed. Refresh before fetching.",
            ));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == handle && r.editable)
            .ok_or_else(|| {
                invalid("Choose a supported repository-local remote before fetching.")
            })?;
        let resolved = runner.run(
            Some(&self.root),
            ["remote", "get-url", "--", &remote.name],
            cancel,
        )?;
        let url = std::str::from_utf8(&resolved)
            .map_err(|_| invalid("Remote URL encoding is unsupported."))?
            .trim_end_matches('\n');
        if !safe_url(url) {
            return Err(invalid(
                "Remote URL rewriting resolved to an unsupported or credential-bearing URL.",
            ));
        }
        if let Some(auth) = &runner.https_authorization {
            auth.check_target(url)?;
            // URL-scoped HTTP settings can outrank generic overrides. Refuse
            // these in this first session-auth slice rather than risk forwarding.
            let config = runner.run(Some(&self.root), ["config", "--null", "--list"], cancel)?;
            if config.split(|b| *b == 0).any(|record| {
                let key = record.split(|b| *b == b'\n').next().unwrap_or_default();
                (key.starts_with(b"http.") && key.windows(3).any(|w| w == b"://"))
                    || (key.starts_with(b"url.")
                        && (key.ends_with(b".insteadof") || key.ends_with(b".pushinsteadof")))
            }) {
                return Err(invalid("URL-specific HTTP settings and URL rewrites are not supported for one-time sign-in yet. Use system Git for this remote."));
            }
        }
        let before = self.snapshot(&runner)?;
        let refspec = format!("+refs/heads/*:refs/remotes/{}/*", remote.name);
        let mut args = runner.configuration()?.network.overrides(&[url.into()]);
        let helpers = if allow_system_helpers
            && runner.https_authorization.is_none()
            && url.starts_with("https://")
        {
            Some(runner.run(
                Some(&self.root),
                ["config", "--null", "--show-scope", "--list"],
                cancel,
            )?)
        } else {
            None
        };
        args.extend(credential_helper_overrides(helpers.as_deref())?);
        args.extend(
            [
                "fetch",
                "--progress",
                "--atomic",
                "--no-tags",
                "--no-prune",
                "--no-prune-tags",
                "--no-recurse-submodules",
                "--no-auto-maintenance",
                "--no-write-fetch-head",
                "--upload-pack=git-upload-pack",
                "--",
                url,
                &refspec,
            ]
            .map(std::ffi::OsString::from),
        );
        let result = runner.run_with_progress(Some(&self.root), args, cancel, progress);
        let after = self.snapshot(&runner)?;
        let namespace = format!("refs/remotes/{}/", remote.name);
        let untouched = |snapshot: &crate::Snapshot| {
            snapshot
                .references
                .iter()
                .filter(|r| !r.name.starts_with(namespace.as_bytes()))
                .cloned()
                .collect::<Vec<_>>()
        };
        if before.head != after.head
            || before.branch != after.branch
            || before.files != after.files
            || untouched(&before) != untouched(&after)
        {
            return Err(invalid("Fetch finished with unexpected repository changes. Review Activity and repository state."));
        }
        result.map(|_| ()).map_err(|error| {
            if error.kind == ErrorKind::Authentication && url.starts_with("https://") {
                GitError::new(ErrorKind::Authentication, if runner.https_authorization.is_some() {
                    "The server rejected these credentials. Check your username and token/password, then retry."
                } else if allow_system_helpers {
                    "System Git credential helpers could not authenticate. Sign in to retry this fetch."
                } else {
                    "HTTPS authentication is required. Sign in to retry this fetch."
                })
            } else { error }
        })
    }
}

fn credential_helper_overrides(raw: Option<&[u8]>) -> Result<Vec<std::ffi::OsString>> {
    let mut args = vec!["-c".into(), "credential.helper=".into()];
    if let Some(raw) = raw {
        for helper in system_credential_helpers(raw)? {
            args.push("-c".into());
            args.push(format!("credential.helper={helper}").into());
        }
    }
    Ok(args)
}

// Scope tags come from Git itself, not repository-supplied values. Never execute
// local/worktree helpers. The command-scope reset below overrides URL-scoped
// repository helpers too; only approved system/global helpers are appended.
fn system_credential_helpers(raw: &[u8]) -> Result<Vec<String>> {
    let mut fields = raw.split(|b| *b == 0);
    let mut helpers = Vec::new();
    while let Some(scope) = fields.next() {
        if scope.is_empty() {
            if fields.next().is_some() {
                return Err(invalid("Malformed credential helper configuration."));
            }
            break;
        }
        let record = fields
            .next()
            .ok_or_else(|| invalid("Malformed credential helper configuration."))?;
        let (key, value) = if let Some(split) = record.iter().position(|b| *b == b'\n') {
            (&record[..split], &record[split + 1..])
        } else {
            (record, b"".as_slice())
        };
        if ![b"system".as_slice(), b"global"].contains(&scope) || key != b"credential.helper" {
            continue;
        }
        let value = std::str::from_utf8(value)
            .map_err(|_| invalid("System credential helper encoding is unsupported."))?;
        if value.len() > 4096 || value.contains(['\n', '\r']) {
            return Err(invalid(
                "System credential helper configuration is unsupported.",
            ));
        }
        if value.is_empty() {
            helpers.clear();
        } else {
            helpers.push(value.to_owned());
        }
        if helpers.len() > 16 {
            return Err(invalid(
                "Too many system credential helpers are configured.",
            ));
        }
    }
    if helpers.is_empty() {
        return Err(invalid("No general system Git credential helper is configured. Configure your Git credential manager in global Git settings, then retry."));
    }
    Ok(helpers)
}

#[cfg(test)]
mod credential_tests {
    use super::*;
    #[test]
    fn system_helpers_exclude_repository_and_url_scoped_commands_and_honor_resets() {
        let raw = b"system\0credential.helper\ncache\0global\0credential.helper\n\0global\0credential.helper\nmanager\0local\0credential.helper\n!bad-local\0local\0credential.https://host.helper\n!bad-scoped\0worktree\0credential.helper\n!bad-worktree\0";
        assert_eq!(system_credential_helpers(raw).unwrap(), ["manager"]);
        assert!(system_credential_helpers(b"local\0credential.helper\n!bad\0").is_err());
        assert!(system_credential_helpers(b"global\0").is_err());
    }
    #[cfg(unix)]
    #[test]
    fn helper_execution_requires_opt_in_and_ignores_repository_url_helpers() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let directory = std::env::temp_dir().join(format!(
            "gitdesk-helper-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        assert!(Command::new("git")
            .args(["init", "--quiet"])
            .arg(&directory)
            .status()
            .unwrap()
            .success());
        let approved_marker = directory.join("approved");
        let local_marker = directory.join("local");
        let scoped_marker = directory.join("scoped");
        let helper = format!("!f() {{ printf ran > '{}'; printf 'username=fixture\\npassword=dummy-fixture-token\\n\\n'; }}; f", approved_marker.display());
        let raw = format!("global\0credential.helper\n{helper}\0");
        for (key, marker) in [
            ("credential.helper", &local_marker),
            ("credential.https://example.invalid.helper", &scoped_marker),
        ] {
            assert!(Command::new("git")
                .arg("-C")
                .arg(&directory)
                .args([
                    "config",
                    key,
                    &format!("!printf blocked > '{}'", marker.display())
                ])
                .status()
                .unwrap()
                .success());
        }
        let fill = |approved| {
            let mut command = Command::new("git");
            command
                .arg("-C")
                .arg(&directory)
                .args(
                    credential_helper_overrides(if approved { Some(raw.as_bytes()) } else { None })
                        .unwrap(),
                )
                .args(["credential", "fill"])
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ASKPASS", "")
                .env("SSH_ASKPASS", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = command.spawn().unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"protocol=https\nhost=example.invalid\n\n")
                .unwrap();
            child.wait_with_output().unwrap()
        };
        assert!(!fill(false).status.success());
        assert!(!approved_marker.exists() && !local_marker.exists() && !scoped_marker.exists());
        let result = fill(true);
        assert!(
            result.status.success(),
            "approved fixture helper must supply credentials"
        );
        assert!(result
            .stdout
            .windows(b"dummy-fixture-token".len())
            .any(|w| w == b"dummy-fixture-token"));
        assert!(approved_marker.exists());
        assert!(!local_marker.exists() && !scoped_marker.exists());
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

#[derive(Debug)]
pub struct PrunePreview {
    pub remote: String,
    pub candidates: Vec<(Vec<u8>, String)>,
}
impl Repository {
    pub fn preview_prune(
        &self,
        runner: &GitRunner,
        revision: &str,
        handle: &str,
        allow_system_helpers: bool,
    ) -> Result<PrunePreview> {
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        let inventory = self.remotes(&runner)?;
        if inventory.revision != revision {
            return Err(invalid(
                "Remote configuration changed. Refresh before previewing prune.",
            ));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == handle && r.editable)
            .ok_or_else(|| invalid("Choose a supported local remote."))?;
        let before = self.snapshot(&runner)?;
        if before.refs_error.is_some() {
            return Err(invalid(
                "Cannot preview prune while local references are unavailable.",
            ));
        }
        let raw_url = runner.run(
            Some(&self.root),
            ["remote", "get-url", "--", &remote.name],
            &Cancellation::default(),
        )?;
        let url = std::str::from_utf8(&raw_url)
            .map_err(|_| invalid("Remote URL encoding is unsupported."))?
            .trim_end_matches('\n');
        if !safe_url(url) {
            return Err(invalid("Remote URL is unsupported."));
        }
        let mut args = runner.configuration()?.network.overrides(&[url.into()]);
        let helpers = if allow_system_helpers && url.starts_with("https://") {
            Some(runner.run(
                Some(&self.root),
                ["config", "--null", "--show-scope", "--list"],
                &Cancellation::default(),
            )?)
        } else {
            None
        };
        args.extend(credential_helper_overrides(helpers.as_deref())?);
        args.extend(
            [
                "ls-remote",
                "--heads",
                "--refs",
                "--upload-pack=git-upload-pack",
                "--",
                url,
            ]
            .map(Into::into),
        );
        let advertised = runner.run(Some(&self.root), args, &Cancellation::default())?;
        let mut heads = std::collections::BTreeSet::new();
        for line in advertised.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
            let split = line
                .iter()
                .position(|b| *b == b'\t')
                .ok_or_else(|| invalid("Malformed remote reference advertisement."))?;
            let (oid, name) = (&line[..split], &line[split + 1..]);
            if !matches!(oid.len(), 40 | 64)
                || !oid.iter().all(u8::is_ascii_hexdigit)
                || !name.starts_with(b"refs/heads/")
                || name.iter().any(|b| *b <= b' ' || *b == 127)
            {
                return Err(invalid("Malformed remote reference advertisement."));
            }
            heads.insert(name.to_vec());
        }
        let namespace = format!("refs/remotes/{}/", remote.name);
        let candidates = before
            .references
            .iter()
            .filter_map(|r| {
                if r.kind != crate::refs::RefKind::Remote || r.symbolic_target.is_some() {
                    return None;
                }
                let suffix = r.name.strip_prefix(namespace.as_bytes())?;
                let mut source = b"refs/heads/".to_vec();
                source.extend(suffix);
                if heads.contains(&source) {
                    None
                } else {
                    r.oid.clone().map(|oid| (r.name.clone(), oid))
                }
            })
            .collect();
        if self.snapshot(&runner)? != before || self.remotes(&runner)?.revision != revision {
            return Err(invalid(
                "Repository changed while previewing prune. Review a fresh preview.",
            ));
        }
        Ok(PrunePreview {
            remote: remote.name.clone(),
            candidates,
        })
    }
}

pub struct PrunePlan {
    revision: String,
    handle: String,
    allow_system_helpers: bool,
    snapshot: crate::Snapshot,
    pub preview: PrunePreview,
}
impl Repository {
    pub fn prepare_prune(
        &self,
        runner: &GitRunner,
        revision: &str,
        handle: &str,
        allow_system_helpers: bool,
    ) -> Result<PrunePlan> {
        let snapshot = self.snapshot(runner)?;
        let preview = self.preview_prune(runner, revision, handle, allow_system_helpers)?;
        if self.snapshot(runner)? != snapshot {
            return Err(invalid("Repository changed. Preview prune again."));
        }
        Ok(PrunePlan {
            revision: revision.into(),
            handle: handle.into(),
            allow_system_helpers,
            snapshot,
            preview,
        })
    }
    pub fn apply_prune(&self, runner: &GitRunner, plan: &PrunePlan, confirmed: bool) -> Result<()> {
        if !confirmed {
            return Err(invalid(
                "Confirm removal of the reviewed tracking references.",
            ));
        }
        if self.snapshot(runner)? != plan.snapshot {
            return Err(invalid("Repository changed. Preview prune again."));
        }
        let fresh = self.preview_prune(
            runner,
            &plan.revision,
            &plan.handle,
            plan.allow_system_helpers,
        )?;
        if fresh.remote != plan.preview.remote || fresh.candidates != plan.preview.candidates {
            return Err(invalid(
                "Remote branches changed. Review a fresh prune preview.",
            ));
        }
        if fresh.candidates.is_empty() {
            return Err(invalid("There are no tracking references to prune."));
        }
        if self.snapshot(runner)? != plan.snapshot {
            return Err(invalid("Repository changed during prune validation."));
        }
        if plan.snapshot.references.iter().any(|r| {
            r.symbolic_target
                .as_ref()
                .is_some_and(|target| fresh.candidates.iter().any(|(name, _)| target == name))
        }) {
            return Err(invalid("A symbolic reference points to a prune candidate. Repoint it using system Git and preview again."));
        }
        if plan.snapshot.references.iter().any(|r| {
            (r.current || r.checked_out) && fresh.candidates.iter().any(|(name, _)| r.name == *name)
        }) {
            return Err(invalid(
                "A prune candidate is in use by HEAD or a worktree. Review it using system Git.",
            ));
        }
        let mut transaction = b"start\0".to_vec();
        let namespace = format!("refs/remotes/{}/", fresh.remote);
        for (name, oid) in &fresh.candidates {
            if !name.starts_with(namespace.as_bytes())
                || name.contains(&0)
                || !matches!(oid.len(), 40 | 64)
                || !oid.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid("Invalid prune review."));
            }
            transaction.extend(b"delete ");
            transaction.extend(name);
            transaction.push(0);
            transaction.extend(oid.as_bytes());
            transaction.push(0);
        }
        transaction.extend(b"prepare\0");
        if transaction.len() > 16 * 1024 * 1024 {
            return Err(invalid("Prune transaction is too large."));
        }
        let result = self.run_ref_transaction(
            runner,
            &plan.snapshot,
            RefTransaction::new(transaction),
            &Cancellation::default(),
        );
        let after = self.snapshot(runner)?;
        let mut expected = plan.snapshot.clone();
        expected
            .references
            .retain(|r| !fresh.candidates.iter().any(|(name, _)| r.name == *name));
        if (result.is_ok() && after != expected) || (result.is_err() && after != plan.snapshot) {
            return Err(invalid(
                "Prune returned with unexpected changes. Review Activity and repository state.",
            ));
        }
        result.map(|_| ())
    }
}

/// Native-only review for a normal, single existing upstream branch push.
/// Fields controlling transport and mutation are never supplied by the frontend.
pub struct PushPlan {
    source_ref: Vec<u8>,
    publication: Option<PublicationOptions>,
    helper_overrides: Vec<std::ffi::OsString>,
    allow_system_helpers: bool,
    revision: String,
    handle: String,
    snapshot: crate::Snapshot,
    tracking_ref: Vec<u8>,
    pub remote: String,
    pub local_branch: String,
    pub destination: String,
    pub source: String,
    pub expected_remote: String,
    pub url: String,
}
impl Repository {
    pub fn prepare_push(&self, runner: &GitRunner) -> Result<PushPlan> {
        self.prepare_push_with_helpers(runner, false)
    }
    pub fn prepare_push_with_helpers(
        &self,
        runner: &GitRunner,
        allow_system_helpers: bool,
    ) -> Result<PushPlan> {
        self.prepare_selected_push(runner, None, allow_system_helpers)
    }
    pub fn prepare_branch_push(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        index: usize,
        allow_system_helpers: bool,
    ) -> Result<PushPlan> {
        if self.snapshot(runner)? != *expected {
            return Err(invalid("Branch selection is stale."));
        }
        let plan = self.prepare_selected_push(runner, Some(index), allow_system_helpers)?;
        if plan.snapshot != *expected {
            return Err(invalid("Branch selection changed during review."));
        }
        Ok(plan)
    }
    fn prepare_selected_push(
        &self,
        runner: &GitRunner,
        selected: Option<usize>,
        allow_system_helpers: bool,
    ) -> Result<PushPlan> {
        let runner = runner.frozen()?;
        let before = self.snapshot(&runner)?;
        let branch = before
            .references
            .iter()
            .enumerate()
            .find(|(i, r)| {
                r.kind == crate::refs::RefKind::Local
                    && r.symbolic_target.is_none()
                    && selected.map_or(r.current, |index| index == *i)
            })
            .map(|(_, r)| r)
            .ok_or_else(|| invalid("Choose a local branch with an existing upstream."))?;
        let upstream = branch
            .upstream
            .as_ref()
            .ok_or_else(|| invalid("Configure an upstream before pushing."))?;
        let inventory = self.remotes(&runner)?;
        let (remote, suffix) = inventory
            .entries
            .iter()
            .filter(|r| r.editable)
            .find_map(|r| {
                upstream
                    .strip_prefix(format!("refs/remotes/{}/", r.name).as_bytes())
                    .map(|s| (r, s))
            })
            .ok_or_else(|| invalid("Push requires a supported local upstream remote."))?;
        let suffix = std::str::from_utf8(suffix)
            .map_err(|_| invalid("This upstream name has unsupported encoding."))?;
        let destination = format!("refs/heads/{suffix}");
        let source = branch
            .oid
            .clone()
            .ok_or_else(|| invalid("Commit before pushing."))?;
        let expected_remote = before
            .references
            .iter()
            .find(|r| {
                &r.name == upstream
                    && r.symbolic_target.is_none()
                    && r.kind == crate::refs::RefKind::Remote
            })
            .and_then(|r| r.oid.clone())
            .ok_or_else(|| invalid("Fetch the upstream before pushing."))?;
        let tracking = self
            .branch_tracking(&runner, &before)?
            .into_iter()
            .find(|t| t.name == branch.name && !t.gone)
            .ok_or_else(|| invalid("Fetch the upstream before pushing."))?;
        if tracking.behind != Some(0) || !tracking.ahead.is_some_and(|n| n > 0) {
            return Err(invalid(
                "Push requires outgoing commits and no missing upstream commits.",
            ));
        }
        let helper_overrides =
            push_helper_policy(self, &runner, &remote.url, allow_system_helpers)?;
        let plan = PushPlan {
            source_ref: branch.name.clone(),
            local_branch: String::from_utf8_lossy(branch.short_name()).into_owned(),
            publication: None,
            helper_overrides,
            allow_system_helpers,
            revision: inventory.revision,
            handle: remote.handle.clone(),
            tracking_ref: upstream.clone(),
            snapshot: before.clone(),
            remote: remote.name.clone(),
            destination,
            source,
            expected_remote,
            url: remote.url.clone(),
        };
        if self.snapshot(&runner)? != before {
            return Err(invalid("Repository changed. Review again."));
        }
        Ok(plan)
    }
    pub fn apply_push(&self, runner: &GitRunner, plan: &PushPlan, confirmed: bool) -> Result<()> {
        if !confirmed {
            return Err(invalid(
                "Confirm the destination and commits before pushing.",
            ));
        }
        let runner = runner.frozen()?;
        runner
            .configuration()?
            .network
            .check_arguments(&["push".into()])?;
        let inventory = self.remotes(&runner)?;
        if inventory.revision != plan.revision
            || !inventory
                .entries
                .iter()
                .any(|r| r.handle == plan.handle && r.editable && r.url == plan.url)
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid("Push review is stale. Review again."));
        }
        let fresh = if let Some(publication) = &plan.publication {
            self.prepare_publication(
                &runner,
                Publication {
                    source_id: None,
                    revision: &plan.revision,
                    handle: &plan.handle,
                    branch: &publication.branch,
                    set_upstream: publication.set_upstream,
                    allow_system_helpers: plan.allow_system_helpers,
                },
            )?
        } else {
            let index = plan
                .snapshot
                .references
                .iter()
                .position(|r| r.name == plan.source_ref)
                .ok_or_else(|| invalid("Reviewed source branch is unavailable."))?;
            self.prepare_branch_push(&runner, &plan.snapshot, index, plan.allow_system_helpers)?
        };
        if fresh.source != plan.source
            || fresh.destination != plan.destination
            || fresh.url != plan.url
            || fresh.helper_overrides != plan.helper_overrides
        {
            return Err(invalid("Push destination changed. Review again."));
        }
        let cancel = Cancellation::default();
        let transport = || {
            let mut args = runner
                .configuration()?
                .network
                .overrides(&[plan.url.clone().into()]);
            args.extend(plan.helper_overrides.clone());
            Ok::<_, GitError>(args)
        };
        let mut args = transport()?;
        args.extend(
            [
                "ls-remote",
                "--refs",
                "--heads",
                "--upload-pack=git-upload-pack",
                "--",
                &plan.url,
                &plan.destination,
            ]
            .map(Into::into),
        );
        let advertisement = runner.run(Some(&self.root), args, &cancel)?;
        let expected = if plan.publication.is_some() {
            String::new()
        } else {
            format!("{}\t{}\n", plan.expected_remote, plan.destination)
        };
        if advertisement != expected.as_bytes() {
            return Err(invalid("Server branch changed. Fetch and review again."));
        }
        if self.snapshot(&runner)? != plan.snapshot
            || self.remotes(&runner)?.revision != plan.revision
        {
            return Err(invalid("Push review changed during server inspection."));
        }
        let mut args = transport()?;
        // Explicit OID/refspec, normal fast-forward validation, no hooks, signing,
        // tags, recursion, default refspecs or repository-selected receive program.
        args.extend(
            [
                "-c",
                "push.followTags=false",
                "-c",
                "push.pushOption=",
                "push",
                "--porcelain",
                "--no-verify",
                "--no-signed",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--receive-pack=git-receive-pack",
                "--",
                &plan.url,
                &format!("{}:{}", plan.source, plan.destination),
            ]
            .map(Into::into),
        );
        if plan.publication.is_some() {
            // Empty expectation is a create-only CAS guard, never overwrite permission.
            args.insert(
                args.len() - 3,
                format!("--force-with-lease={}:", plan.destination).into(),
            );
        }
        runner.run(Some(&self.root), args, &cancel)?;
        let mut verify = transport()?;
        verify.extend(
            [
                "ls-remote",
                "--refs",
                "--heads",
                "--upload-pack=git-upload-pack",
                "--",
                &plan.url,
                &plan.destination,
            ]
            .map(Into::into),
        );
        let observed = runner.run(Some(&self.root), verify, &cancel)?;
        if observed != format!("{}\t{}\n", plan.source, plan.destination).as_bytes()
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid("Push returned but server or local state changed. Fetch and inspect before retrying."));
        }
        // Update only the reviewed tracking ref, with its old OID as a CAS guard.
        let mut transaction = b"start\0update ".to_vec();
        transaction.extend(&plan.tracking_ref);
        transaction.push(0);
        transaction.extend(plan.source.as_bytes());
        transaction.push(0);
        transaction.extend(plan.expected_remote.as_bytes());
        transaction.push(0);
        transaction.extend(b"prepare\0");
        let mut update = RefTransaction::new(transaction);
        if plan.publication.is_some() {
            update
                .refs
                .push((plan.tracking_ref.clone(), RefState::Missing));
        }
        self.run_ref_transaction(&runner, &plan.snapshot, update, &cancel)
            .map_err(|_| {
                invalid(
                    "Push reached the server but tracking could not update. Fetch before retrying.",
                )
            })?;
        let mut expected = plan.snapshot.clone();
        if plan.publication.is_some() {
            expected.references.push(crate::refs::Reference {
                name: plan.tracking_ref.clone(),
                oid: Some(plan.source.clone()),
                object_type: "commit".into(),
                target_oid: None,
                symbolic_target: None,
                upstream: None,
                kind: crate::refs::RefKind::Remote,
                current: false,
                checked_out: false,
            });
            expected.references.sort_by(|a, b| a.name.cmp(&b.name));
        } else {
            let reference = expected
                .references
                .iter_mut()
                .find(|r| r.name == plan.tracking_ref)
                .ok_or_else(|| invalid("Reviewed tracking reference is unavailable."))?;
            reference.oid = Some(plan.source.clone());
        }
        if self.snapshot(&runner)? != expected {
            return Err(invalid(
                "Push completed but tracking reconciliation needs review. Fetch before retrying.",
            ));
        }
        if plan.publication.as_ref().is_some_and(|p| p.set_upstream) {
            let local_index = expected
                .references
                .iter()
                .position(|r| r.current && r.kind == crate::refs::RefKind::Local)
                .ok_or_else(|| invalid("Published branch is unavailable for upstream setup."))?;
            let remote_index = expected
                .references
                .iter()
                .position(|r| r.name == plan.tracking_ref)
                .ok_or_else(|| invalid("Published tracking reference is unavailable."))?;
            self.set_branch_upstream(&runner, &expected, local_index, remote_index)
                .map_err(|_| invalid("Branch was published but upstream setup needs review. Inspect branch settings before retrying."))?;
            expected.references[local_index].upstream = Some(plan.tracking_ref.clone());
            if self.snapshot(&runner)? != expected {
                return Err(invalid(
                    "Publication succeeded but upstream reconciliation needs review.",
                ));
            }
        }
        Ok(())
    }
}

/// Resolved without transport access; a Pull never guesses origin or another remote.
pub struct PullFetchTarget {
    pub revision: String,
    pub handle: String,
    pub source_id: String,
}
impl Repository {
    pub fn pull_fetch_target(&self, runner: &GitRunner) -> Result<PullFetchTarget> {
        let before = self.snapshot(runner)?;
        let branch = before
            .references
            .iter()
            .find(|r| r.kind == crate::refs::RefKind::Local && r.current)
            .ok_or_else(|| {
                invalid("Choose a committed local branch with an upstream before pulling.")
            })?;
        let upstream = branch
            .upstream
            .as_ref()
            .ok_or_else(|| invalid("Set an upstream before pulling."))?;
        let head = before
            .head
            .as_ref()
            .ok_or_else(|| invalid("Commit before pulling."))?;
        let inventory = self.remotes(runner)?;
        let remote = inventory
            .entries
            .iter()
            .find(|r| {
                r.editable && upstream.starts_with(format!("refs/remotes/{}/", r.name).as_bytes())
            })
            .ok_or_else(|| {
                invalid("Pull requires a supported repository-local upstream remote.")
            })?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.common_dir.hash(&mut hash);
        self.root.hash(&mut hash);
        branch.name.hash(&mut hash);
        head.hash(&mut hash);
        upstream.hash(&mut hash);
        inventory.revision.hash(&mut hash);
        if self.snapshot(runner)? != before {
            return Err(invalid(
                "Repository changed while resolving Pull. Try again.",
            ));
        }
        Ok(PullFetchTarget {
            revision: inventory.revision,
            handle: remote.handle.clone(),
            source_id: format!("pull-source:{:016x}", hash.finish()),
        })
    }
}

fn push_helper_policy(
    repo: &Repository,
    runner: &GitRunner,
    url: &str,
    allow_system_helpers: bool,
) -> Result<Vec<std::ffi::OsString>> {
    // Refuse rewriting rather than silently publishing to a different endpoint.
    let raw = runner.run(
        Some(&repo.root),
        ["config", "--null", "--list"],
        &Cancellation::default(),
    )?;
    if raw.split(|b| *b == 0).any(|r| {
        let key = r.split(|b| *b == b'\n').next().unwrap_or_default();
        key.starts_with(b"url.")
            && (key.ends_with(b".insteadof") || key.ends_with(b".pushinsteadof"))
    }) {
        return Err(invalid("URL rewrites are unsupported for reviewed push."));
    }
    let scoped = if allow_system_helpers && url.starts_with("https://") {
        Some(runner.run(
            Some(&repo.root),
            ["config", "--null", "--show-scope", "--list"],
            &Cancellation::default(),
        )?)
    } else {
        None
    };
    credential_helper_overrides(scoped.as_deref())
}

struct PublicationOptions {
    branch: String,
    set_upstream: bool,
}
pub struct Publication<'a> {
    pub source_id: Option<&'a str>,
    pub revision: &'a str,
    pub handle: &'a str,
    pub branch: &'a str,
    pub set_upstream: bool,
    pub allow_system_helpers: bool,
}
impl Repository {
    pub fn prepare_publication(
        &self,
        runner: &GitRunner,
        request: Publication<'_>,
    ) -> Result<PushPlan> {
        let runner = runner.frozen()?;
        let before = self.snapshot(&runner)?;
        self.branch_snapshot(&runner, &before)?;
        if request.source_id.is_some_and(|expected| {
            self.push_source_id(&runner)
                .map_or(true, |current| current != expected)
        }) {
            return Err(invalid(
                "Source branch or configuration changed. Reopen Push before publishing.",
            ));
        }
        let branch = before
            .references
            .iter()
            .find(|r| r.current && r.kind == crate::refs::RefKind::Local)
            .ok_or_else(|| invalid("Choose a committed local branch to publish."))?;
        if self.bare || branch.upstream.is_some() {
            return Err(invalid(
                "First publication requires a working branch without an upstream.",
            ));
        }
        let source = before
            .head
            .clone()
            .ok_or_else(|| invalid("Commit before publishing."))?;
        let inventory = self.remotes(&runner)?;
        if inventory.revision != request.revision {
            return Err(invalid(
                "Remote configuration changed. Choose the destination again.",
            ));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == request.handle && r.editable)
            .ok_or_else(|| invalid("Choose a supported local remote."))?;
        if request.branch.is_empty()
            || request.branch.len() > 1024
            || request.branch.chars().any(char::is_control)
        {
            return Err(invalid("Enter a valid remote branch name."));
        }
        let destination = format!("refs/heads/{}", request.branch);
        runner.run(
            Some(&self.root),
            ["check-ref-format", &destination],
            &Cancellation::default(),
        )?;
        let tracking_ref = format!("refs/remotes/{}/{}", remote.name, request.branch).into_bytes();
        if before.references.iter().any(|r| r.name == tracking_ref)
            || before.references.len() >= crate::refs::MAX_REFERENCES
        {
            return Err(invalid("Tracking branch already exists or reference limit reached. Fetch and review the destination."));
        }
        let helper_overrides =
            push_helper_policy(self, &runner, &remote.url, request.allow_system_helpers)?;
        if self.snapshot(&runner)? != before {
            return Err(invalid("Repository changed. Review publication again."));
        }
        Ok(PushPlan {
            source_ref: branch.name.clone(),
            local_branch: before.branch.clone(),
            publication: Some(PublicationOptions {
                branch: request.branch.into(),
                set_upstream: request.set_upstream,
            }),
            helper_overrides,
            allow_system_helpers: request.allow_system_helpers,
            revision: inventory.revision,
            handle: remote.handle.clone(),
            snapshot: before,
            tracking_ref,
            remote: remote.name.clone(),
            destination,
            expected_remote: "0".repeat(source.len()),
            source,
            url: remote.url.clone(),
        })
    }
    pub fn publication_details(plan: &PushPlan) -> Option<(&str, bool)> {
        plan.publication
            .as_ref()
            .map(|p| (p.branch.as_str(), p.set_upstream))
    }
}

impl Repository {
    pub fn push_source_id(&self, runner: &GitRunner) -> Result<String> {
        let snapshot = self.snapshot(runner)?;
        let branch = snapshot
            .references
            .iter()
            .find(|r| r.current && r.kind == crate::refs::RefKind::Local)
            .ok_or_else(|| invalid("Choose a committed local branch."))?;
        let head = snapshot
            .head
            .as_ref()
            .ok_or_else(|| invalid("Commit before publishing."))?;
        let inventory = self.remotes(runner)?;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.root.hash(&mut hash);
        self.common_dir.hash(&mut hash);
        branch.name.hash(&mut hash);
        head.hash(&mut hash);
        branch.upstream.hash(&mut hash);
        inventory.revision.hash(&mut hash);
        if self.snapshot(runner)? != snapshot {
            return Err(invalid("Source changed during inspection."));
        }
        Ok(format!("push-source:{:016x}", hash.finish()))
    }
}

pub struct RemoteDeletePlan {
    snapshot: crate::Snapshot,
    revision: String,
    handle: String,
    tracking_ref: Vec<u8>,
    helpers: Vec<std::ffi::OsString>,
    allow_system_helpers: bool,
    pub remote: String,
    pub url: String,
    pub destination: String,
    pub oid: String,
}
impl Repository {
    pub fn prepare_remote_delete(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        index: usize,
        allow_system_helpers: bool,
    ) -> Result<RemoteDeletePlan> {
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        if self.snapshot(&runner)? != *expected {
            return Err(invalid(
                "Branch selection changed. Refresh before deleting.",
            ));
        }
        let reference = expected
            .references
            .get(index)
            .filter(|r| {
                r.kind == crate::refs::RefKind::Remote
                    && r.symbolic_target.is_none()
                    && !r.current
                    && !r.checked_out
            })
            .ok_or_else(|| invalid("Select a regular remote-tracking branch."))?;
        if expected.refs_error.is_some()
            || expected
                .references
                .iter()
                .any(|r| r.symbolic_target.as_ref() == Some(&reference.name))
        {
            return Err(invalid(
                "Cannot delete an unavailable or symbolic default-branch target.",
            ));
        }
        let inventory = self.remotes(&runner)?;
        let (remote, suffix) = inventory
            .entries
            .iter()
            .filter(|r| r.editable)
            .find_map(|r| {
                reference
                    .name
                    .strip_prefix(format!("refs/remotes/{}/", r.name).as_bytes())
                    .map(|suffix| (r, suffix))
            })
            .ok_or_else(|| invalid("Choose a branch from a supported repository-local remote."))?;
        let suffix = std::str::from_utf8(suffix)
            .map_err(|_| invalid("Remote branch name encoding is unsupported."))?;
        let destination = format!("refs/heads/{suffix}");
        runner.run(
            Some(&self.root),
            ["check-ref-format", &destination],
            &Cancellation::default(),
        )?;
        let oid = reference
            .oid
            .clone()
            .ok_or_else(|| invalid("Fetch this branch before deletion."))?;
        let helpers = push_helper_policy(self, &runner, &remote.url, allow_system_helpers)?;
        let plan = RemoteDeletePlan {
            snapshot: expected.clone(),
            revision: inventory.revision,
            handle: remote.handle.clone(),
            tracking_ref: reference.name.clone(),
            helpers,
            allow_system_helpers,
            remote: remote.name.clone(),
            url: remote.url.clone(),
            destination,
            oid,
        };
        if self.remote_delete_advertisement(&runner, &plan)?
            != format!("{}\t{}\n", plan.oid, plan.destination).as_bytes()
        {
            return Err(invalid(
                "Server branch changed or disappeared. Fetch and review again.",
            ));
        }
        if self.snapshot(&runner)? != *expected || self.remotes(&runner)?.revision != plan.revision
        {
            return Err(invalid("Repository changed during deletion preview."));
        }
        Ok(plan)
    }
    fn remote_delete_advertisement(
        &self,
        runner: &GitRunner,
        plan: &RemoteDeletePlan,
    ) -> Result<Vec<u8>> {
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "ls-remote",
                "--refs",
                "--heads",
                "--upload-pack=git-upload-pack",
                "--",
                &plan.url,
                &plan.destination,
            ]
            .map(Into::into),
        );
        runner.run(Some(&self.root), args, &Cancellation::default())
    }
}
impl Repository {
    pub fn apply_remote_delete(
        &self,
        runner: &GitRunner,
        plan: &RemoteDeletePlan,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid("Confirm deletion from the remote server first."));
        }
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        runner
            .configuration()?
            .network
            .check_arguments(&["push".into()])?;
        if self.remotes(&runner)?.revision != plan.revision
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid("Deletion review is stale. Review again."));
        }
        let index = plan
            .snapshot
            .references
            .iter()
            .position(|r| r.name == plan.tracking_ref)
            .ok_or_else(|| invalid("Tracking branch disappeared."))?;
        let fresh =
            self.prepare_remote_delete(&runner, &plan.snapshot, index, plan.allow_system_helpers)?;
        if fresh.handle != plan.handle
            || fresh.url != plan.url
            || fresh.helpers != plan.helpers
            || fresh.oid != plan.oid
        {
            return Err(invalid(
                "Deletion destination or credential policy changed.",
            ));
        }
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "-c",
                "push.followTags=false",
                "-c",
                "push.pushOption=",
                "push",
                "--porcelain",
                "--no-verify",
                "--no-signed",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--receive-pack=git-receive-pack",
            ]
            .map(Into::into),
        );
        args.push(format!("--force-with-lease={}:{}", plan.destination, plan.oid).into());
        args.extend(["--", &plan.url, &format!(":{}", plan.destination)].map(Into::into));
        runner.run(Some(&self.root), args, &Cancellation::default())?;
        if !self.remote_delete_advertisement(&runner, plan)?.is_empty()
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid("Server deletion returned with unexpected state. Fetch and inspect before retrying."));
        }
        let mut transaction = b"start\0delete ".to_vec();
        transaction.extend(&plan.tracking_ref);
        transaction.push(0);
        transaction.extend(plan.oid.as_bytes());
        transaction.push(0);
        transaction.extend(b"prepare\0");
        self.run_ref_transaction(&runner, &plan.snapshot, RefTransaction::new(transaction), &Cancellation::default())
            .map_err(|_| invalid("Server branch was deleted but tracking cleanup failed. Fetch and inspect before retrying."))?;
        let mut expected = plan.snapshot.clone();
        expected.references.retain(|r| r.name != plan.tracking_ref);
        if self.snapshot(&runner)? != expected {
            return Err(invalid(
                "Remote deletion needs local reconciliation review.",
            ));
        }
        Ok(())
    }
}

pub struct TagPushPlan {
    snapshot: crate::Snapshot,
    revision: String,
    handle: String,
    helpers: Vec<std::ffi::OsString>,
    allow_system_helpers: bool,
    pub remote: String,
    pub url: String,
    pub destination: String,
    pub oid: String,
    pub object_type: String,
    pub already_published: bool,
}
pub struct TagDestination<'a> {
    pub revision: &'a str,
    pub handle: &'a str,
    pub allow_system_helpers: bool,
}
impl Repository {
    pub fn prepare_tag_push(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        index: usize,
        destination: TagDestination<'_>,
    ) -> Result<TagPushPlan> {
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        if expected.refs_error.is_some() {
            return Err(invalid(
                "Tag references are unavailable. Refresh before publishing.",
            ));
        }
        if self.snapshot(&runner)? != *expected {
            return Err(invalid(
                "Tag selection changed. Refresh and select it again.",
            ));
        }
        let tag = expected
            .references
            .get(index)
            .filter(|r| {
                r.kind == crate::refs::RefKind::Tag
                    && r.symbolic_target.is_none()
                    && matches!(r.object_type.as_str(), "tag" | "commit")
            })
            .ok_or_else(|| invalid("Select a local lightweight commit tag or annotated tag."))?;
        let name = std::str::from_utf8(&tag.name)
            .map_err(|_| invalid("Tag name encoding is unsupported."))?;
        let oid = tag
            .oid
            .clone()
            .ok_or_else(|| invalid("Tag object is unavailable."))?;
        let inventory = self.remotes(&runner)?;
        if inventory.revision != destination.revision {
            return Err(invalid("Remote configuration changed. Choose it again."));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == destination.handle && r.editable)
            .ok_or_else(|| invalid("Choose a supported local remote."))?;
        let helpers =
            push_helper_policy(self, &runner, &remote.url, destination.allow_system_helpers)?;
        let mut plan = TagPushPlan {
            snapshot: expected.clone(),
            revision: inventory.revision,
            handle: remote.handle.clone(),
            helpers,
            allow_system_helpers: destination.allow_system_helpers,
            remote: remote.name.clone(),
            url: remote.url.clone(),
            destination: name.into(),
            oid,
            object_type: tag.object_type.clone(),
            already_published: false,
        };
        let advertised = self.tag_push_advertisement(&runner, &plan)?;
        if !advertised.is_empty() {
            if advertised != format!("{}\t{}\n", plan.oid, plan.destination).as_bytes() {
                return Err(invalid("A different tag already exists on this server. Tag replacement is not offered."));
            }
            plan.already_published = true;
        }
        if self.snapshot(&runner)? != *expected || self.remotes(&runner)?.revision != plan.revision
        {
            return Err(invalid("Tag or repository changed during preview."));
        }
        Ok(plan)
    }
    fn tag_push_advertisement(&self, runner: &GitRunner, plan: &TagPushPlan) -> Result<Vec<u8>> {
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "ls-remote",
                "--refs",
                "--tags",
                "--upload-pack=git-upload-pack",
                "--",
                &plan.url,
                &plan.destination,
            ]
            .map(Into::into),
        );
        runner.run(Some(&self.root), args, &Cancellation::default())
    }
    pub fn apply_tag_push(
        &self,
        runner: &GitRunner,
        plan: &TagPushPlan,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed || plan.already_published {
            return Err(invalid("Confirm a new tag publication first."));
        }
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        runner
            .configuration()?
            .network
            .check_arguments(&["push".into()])?;
        let index = plan
            .snapshot
            .references
            .iter()
            .position(|r| r.name == plan.destination.as_bytes())
            .ok_or_else(|| invalid("Reviewed tag is unavailable."))?;
        let fresh = self.prepare_tag_push(
            &runner,
            &plan.snapshot,
            index,
            TagDestination {
                revision: &plan.revision,
                handle: &plan.handle,
                allow_system_helpers: plan.allow_system_helpers,
            },
        )?;
        if fresh.already_published
            || fresh.helpers != plan.helpers
            || fresh.oid != plan.oid
            || fresh.url != plan.url
        {
            return Err(invalid("Tag publication review changed. Preview again."));
        }
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "-c",
                "push.followTags=false",
                "-c",
                "push.pushOption=",
                "push",
                "--porcelain",
                "--no-verify",
                "--no-signed",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--receive-pack=git-receive-pack",
            ]
            .map(Into::into),
        );
        args.push(format!("--force-with-lease={}:", plan.destination).into());
        args.extend(
            [
                "--",
                &plan.url,
                &format!("{}:{}", plan.oid, plan.destination),
            ]
            .map(Into::into),
        );
        runner.run(Some(&self.root), args, &Cancellation::default())?;
        if self.tag_push_advertisement(&runner, plan)?
            != format!("{}\t{}\n", plan.oid, plan.destination).as_bytes()
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid(
                "Tag push returned with unexpected server or local state. Inspect before retrying.",
            ));
        }
        Ok(())
    }
}

pub struct RemoteTagDeletePlan {
    snapshot: crate::Snapshot,
    revision: String,
    handle: String,
    helpers: Vec<std::ffi::OsString>,
    allow_system_helpers: bool,
    pub remote: String,
    pub url: String,
    pub destination: String,
    pub oid: String,
    pub local_oid: Option<String>,
}
impl Repository {
    pub fn prepare_remote_tag_delete(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        index: usize,
        destination: TagDestination<'_>,
    ) -> Result<RemoteTagDeletePlan> {
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        if expected.refs_error.is_some() {
            return Err(invalid(
                "Tag references are unavailable. Refresh before deleting.",
            ));
        }
        if self.snapshot(&runner)? != *expected {
            return Err(invalid(
                "Tag selection changed. Refresh and select it again.",
            ));
        }
        let tag = expected
            .references
            .get(index)
            .filter(|r| {
                r.kind == crate::refs::RefKind::Tag
                    && r.symbolic_target.is_none()
                    && matches!(r.object_type.as_str(), "tag" | "commit")
            })
            .ok_or_else(|| invalid("Select a local lightweight commit tag or annotated tag."))?;
        let name = std::str::from_utf8(&tag.name)
            .map_err(|_| invalid("Tag name encoding is unsupported."))?;
        self.prepare_remote_tag_delete_named(&runner, expected, name, destination)
    }
    fn prepare_remote_tag_delete_named(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        name: &str,
        destination: TagDestination<'_>,
    ) -> Result<RemoteTagDeletePlan> {
        if !name.starts_with("refs/tags/") || !crate::refs::ref_name(name.as_bytes()) {
            return Err(invalid("Select a valid server tag."));
        }
        if expected.refs_error.is_some() || self.snapshot(runner)? != *expected {
            return Err(invalid("Repository changed. Refresh the tag selection."));
        }
        let local_oid = expected
            .references
            .iter()
            .find(|r| r.name == name.as_bytes())
            .and_then(|r| r.oid.clone());
        let inventory = self.remotes(runner)?;
        if inventory.revision != destination.revision {
            return Err(invalid("Remote configuration changed. Choose it again."));
        }
        let remote = inventory
            .entries
            .iter()
            .find(|r| r.handle == destination.handle && r.editable)
            .ok_or_else(|| invalid("Choose a supported local remote."))?;
        let helpers =
            push_helper_policy(self, runner, &remote.url, destination.allow_system_helpers)?;
        let mut plan = RemoteTagDeletePlan {
            snapshot: expected.clone(),
            revision: inventory.revision,
            handle: remote.handle.clone(),
            helpers,
            allow_system_helpers: destination.allow_system_helpers,
            remote: remote.name.clone(),
            url: remote.url.clone(),
            destination: name.into(),
            oid: String::new(),
            local_oid,
        };
        let advertised = self.remote_tag_delete_advertisement(runner, &plan)?;
        let tags = parse_remote_tags(&advertised)?;
        let selected = tags
            .first()
            .filter(|t| tags.len() == 1 && t.name == plan.destination)
            .ok_or_else(|| invalid("This tag is missing from the selected server."))?;
        plan.oid = selected.oid.clone();
        if self.snapshot(runner)? != *expected || self.remotes(runner)?.revision != plan.revision {
            return Err(invalid("Tag or repository changed during preview."));
        }
        Ok(plan)
    }
    fn remote_tag_delete_advertisement(
        &self,
        runner: &GitRunner,
        plan: &RemoteTagDeletePlan,
    ) -> Result<Vec<u8>> {
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "ls-remote",
                "--refs",
                "--tags",
                "--upload-pack=git-upload-pack",
                "--",
                &plan.url,
                &plan.destination,
            ]
            .map(Into::into),
        );
        runner.run(Some(&self.root), args, &Cancellation::default())
    }
    pub fn apply_remote_tag_delete(
        &self,
        runner: &GitRunner,
        plan: &RemoteTagDeletePlan,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err(invalid(
                "Confirm deletion of this tag from the selected server first.",
            ));
        }
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        runner
            .configuration()?
            .network
            .check_arguments(&["push".into()])?;
        let fresh = self.prepare_remote_tag_delete_named(
            &runner,
            &plan.snapshot,
            &plan.destination,
            TagDestination {
                revision: &plan.revision,
                handle: &plan.handle,
                allow_system_helpers: plan.allow_system_helpers,
            },
        )?;
        if fresh.helpers != plan.helpers
            || fresh.oid != plan.oid
            || fresh.local_oid != plan.local_oid
            || fresh.url != plan.url
        {
            return Err(invalid(
                "Remote tag deletion review changed. Preview again.",
            ));
        }
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[plan.url.clone().into()]);
        args.extend(plan.helpers.clone());
        args.extend(
            [
                "-c",
                "push.followTags=false",
                "-c",
                "push.pushOption=",
                "push",
                "--porcelain",
                "--no-verify",
                "--no-signed",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--receive-pack=git-receive-pack",
            ]
            .map(Into::into),
        );
        args.push(format!("--force-with-lease={}:{}", plan.destination, plan.oid).into());
        args.extend(["--", &plan.url, &format!(":{}", plan.destination)].map(Into::into));
        runner.run(Some(&self.root), args, &Cancellation::default())?;
        if !self
            .remote_tag_delete_advertisement(&runner, plan)?
            .is_empty()
            || self.snapshot(&runner)? != plan.snapshot
        {
            return Err(invalid(
                "Remote tag deletion returned with unexpected state. Inspect the server before retrying; local tags were not deleted.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct RemoteTag {
    pub name: String,
    pub oid: String,
    pub local_oid: Option<String>,
}
#[derive(Clone)]
pub struct RemoteTagsInventory {
    snapshot: crate::Snapshot,
    revision: String,
    handle: String,
    helpers: Vec<std::ffi::OsString>,
    allow_system_helpers: bool,
    pub remote: String,
    pub url: String,
    pub entries: Vec<RemoteTag>,
}
fn parse_remote_tags(raw: &[u8]) -> Result<Vec<RemoteTag>> {
    let mut tags = BTreeMap::new();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    if !raw.ends_with(b"\n") {
        return Err(invalid("Server returned an incomplete tag inventory."));
    }
    for record in raw
        .strip_suffix(b"\n")
        .unwrap_or(raw)
        .split(|b| *b == b'\n')
    {
        if tags.len() >= crate::refs::MAX_REFERENCES {
            return Err(crate::refs::limit());
        }
        let separator = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or_else(|| invalid("Server returned malformed tag data."))?;
        let (oid, rest) = record.split_at(separator);
        let name = &rest[1..];
        if !matches!(oid.len(), 40 | 64)
            || !oid.iter().all(u8::is_ascii_hexdigit)
            || oid.iter().all(|b| *b == b'0')
            || name.len() > 4096
            || !name.starts_with(b"refs/tags/")
            || !crate::refs::ref_name(name)
        {
            return Err(invalid("Server returned invalid tag data."));
        }
        let name = std::str::from_utf8(name)
            .map_err(|_| invalid("Server tags contain unsupported non-UTF8 names. No partial inventory is shown."))?.to_owned();
        let oid = std::str::from_utf8(oid)
            .map_err(|_| invalid("Server returned invalid tag object data."))?
            .to_owned();
        if tags
            .insert(
                name.clone(),
                RemoteTag {
                    name,
                    oid,
                    local_oid: None,
                },
            )
            .is_some()
        {
            return Err(invalid("Server returned duplicate tag references."));
        }
    }
    Ok(tags.into_values().collect())
}
impl Repository {
    pub fn remote_tags(
        &self,
        runner: &GitRunner,
        expected: &crate::Snapshot,
        destination: TagDestination<'_>,
    ) -> Result<RemoteTagsInventory> {
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        if expected.refs_error.is_some() || self.snapshot(&runner)? != *expected {
            return Err(invalid(
                "Repository changed. Refresh before inspecting server tags.",
            ));
        }
        let remotes = self.remotes(&runner)?;
        if remotes.revision != destination.revision {
            return Err(invalid("Remote configuration changed. Choose it again."));
        }
        let remote = remotes
            .entries
            .iter()
            .find(|r| r.handle == destination.handle && r.editable)
            .ok_or_else(|| invalid("Choose a supported local remote."))?;
        let helpers =
            push_helper_policy(self, &runner, &remote.url, destination.allow_system_helpers)?;
        let mut args = runner
            .configuration()?
            .network
            .overrides(&[remote.url.clone().into()]);
        args.extend(helpers.clone());
        args.extend(
            [
                "ls-remote",
                "--refs",
                "--tags",
                "--upload-pack=git-upload-pack",
                "--",
                &remote.url,
            ]
            .map(Into::into),
        );
        let mut entries =
            parse_remote_tags(&runner.run(Some(&self.root), args, &Cancellation::default())?)?;
        let locals: BTreeMap<_, _> = expected
            .references
            .iter()
            .map(|r| (r.name.as_slice(), r.oid.as_ref()))
            .collect();
        for tag in &mut entries {
            tag.local_oid = locals
                .get(tag.name.as_bytes())
                .and_then(|oid| (*oid).cloned());
        }
        if self.snapshot(&runner)? != *expected
            || self.remotes(&runner)?.revision != remotes.revision
        {
            return Err(invalid(
                "Repository or remote changed during tag inspection.",
            ));
        }
        Ok(RemoteTagsInventory {
            snapshot: expected.clone(),
            revision: remotes.revision,
            handle: remote.handle.clone(),
            helpers,
            allow_system_helpers: destination.allow_system_helpers,
            remote: remote.name.clone(),
            url: remote.url.clone(),
            entries,
        })
    }
    pub fn prepare_inventory_tag_delete(
        &self,
        runner: &GitRunner,
        inventory: &RemoteTagsInventory,
        index: usize,
    ) -> Result<RemoteTagDeletePlan> {
        let tag = inventory
            .entries
            .get(index)
            .ok_or_else(|| invalid("Choose a tag from the server inventory."))?;
        let mut runner = runner.frozen()?;
        runner.timeout = std::time::Duration::from_secs(30);
        let plan = self.prepare_remote_tag_delete_named(
            &runner,
            &inventory.snapshot,
            &tag.name,
            TagDestination {
                revision: &inventory.revision,
                handle: &inventory.handle,
                allow_system_helpers: inventory.allow_system_helpers,
            },
        )?;
        if plan.oid != tag.oid || plan.url != inventory.url || plan.helpers != inventory.helpers {
            return Err(invalid(
                "Server tag or credential policy changed. Reload server tags.",
            ));
        }
        Ok(plan)
    }
}

#[cfg(test)]
mod remote_tag_parser_tests {
    use super::*;
    #[test]
    fn server_tag_parser_is_bounded_exact_and_rejects_ambiguous_advertisements() {
        let oid = "a".repeat(40);
        let sha256 = "b".repeat(64);
        let parsed = parse_remote_tags(
            format!("{oid}\trefs/tags/z\n{sha256}\trefs/tags/release/日本\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "refs/tags/release/日本");
        assert_eq!(parsed[0].oid, sha256);
        assert!(parse_remote_tags(b"").unwrap().is_empty());
        for text in [
            format!("{oid}\trefs/heads/main\n"),
            format!("{oid}\trefs/tags/x^{{}}\n"),
            format!("{oid}\trefs/tags/x\n{oid}\trefs/tags/x\n"),
            format!("{oid}\trefs/tags/../x\n"),
            format!("{oid}\trefs/tags/x"),
            format!("{}\trefs/tags/x\n", "0".repeat(40)),
            "abcd\trefs/tags/x\n".into(),
        ] {
            assert!(parse_remote_tags(text.as_bytes()).is_err());
        }
        let mut bytes = format!("{oid}\trefs/tags/").into_bytes();
        bytes.extend([255, b'\n']);
        assert!(parse_remote_tags(&bytes).is_err());
        let many = (0..=crate::refs::MAX_REFERENCES)
            .map(|i| format!("{oid}\trefs/tags/t{i}\n"))
            .collect::<String>();
        assert_eq!(
            parse_remote_tags(many.as_bytes()).err().unwrap().kind,
            ErrorKind::OutputLimit
        );
    }
}
