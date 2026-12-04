//! Reviewed local commits. Git owns object creation and compare-and-swap ref updates.
use crate::ref_transactions::{RefState, RefTransaction};
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitPlan {
    pub branch_ref: String,
    pub tree: String,
    pub parent: Option<String>,
    pub parents: Vec<String>,
    pub amend: bool,
    pub author_date: Option<String>,
    pub author: String,
    pub committer: String,
    pub message: String,
    pub files: Vec<Vec<u8>>,
}
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
fn output(raw: Vec<u8>) -> Result<String> {
    String::from_utf8(raw)
        .map(|text| text.trim_end().to_owned())
        .map_err(|_| invalid("Git returned unsupported commit metadata."))
}
fn message(summary: &str, body: &str) -> Result<String> {
    if summary.trim().is_empty()
        || summary.contains(['\n', '\r', '\0'])
        || body.contains('\0')
        || summary.len() > 200
        || body.len() > 16_000
    {
        return Err(invalid("Enter a single-line summary (up to 200 bytes) and a body up to 16,000 bytes, without NUL characters."));
    }
    let body = body.replace("\r\n", "\n");
    Ok(if body.trim().is_empty() {
        summary.trim().to_owned()
    } else {
        format!("{}\n\n{}", summary.trim(), body.trim())
    })
}
impl Repository {
    pub fn prepare_commit(
        &self,
        runner: &GitRunner,
        summary: &str,
        body: &str,
    ) -> Result<CommitPlan> {
        self.prepare_commit_mode(runner, summary, body, false)
    }

    pub fn prepare_amend(
        &self,
        runner: &GitRunner,
        summary: &str,
        body: &str,
    ) -> Result<CommitPlan> {
        self.prepare_commit_mode(runner, summary, body, true)
    }

    fn prepare_commit_mode(
        &self,
        runner: &GitRunner,
        summary: &str,
        body: &str,
        amend: bool,
    ) -> Result<CommitPlan> {
        let message = message(summary, body)?;
        if self.bare {
            return Err(invalid("Open a working repository to commit."));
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
                Ok(_) => return Err(invalid("Finish or abort the current merge, rebase or sequencer operation using system Git before committing.")),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
                Err(error) => return Err(crate::io_error(error)),
            }
        }
        let runner = runner.frozen()?;
        let snapshot = self.snapshot(&runner)?;
        if snapshot.files.iter().any(|file| file.conflicted) {
            return Err(invalid("Resolve all conflicts before committing."));
        }
        let files: Vec<_> = snapshot
            .files
            .iter()
            .filter(|file| !matches!(file.index, '.' | '?'))
            .map(|file| file.path.clone())
            .collect();
        if files.is_empty() && !amend {
            return Err(invalid("Stage changes before creating a commit."));
        }
        let run = |args: &[&str]| {
            runner
                .run(
                    Some(&self.root),
                    args.iter().copied(),
                    &Cancellation::default(),
                )
                .and_then(output)
        };
        let branch_ref = run(&["symbolic-ref", "--quiet", "HEAD"]).map_err(|_| {
            invalid("Detached HEAD commits are not supported yet. Check out a branch first.")
        })?;
        if !branch_ref.starts_with("refs/heads/") {
            return Err(invalid("Select a local branch before committing."));
        }
        let signing = run(&[
            "config",
            "--default",
            "false",
            "--bool",
            "--get",
            "commit.gpgsign",
        ])?;
        if signing != "false" {
            return Err(invalid("Commit signing is configured. Use trusted system Git until GitDesk signing support is available."));
        }
        let identity = |key| -> Result<String> {
            let value = run(&["-c", "user.useConfigOnly=true", "var", key]).map_err(|_| invalid("Configure user.name and user.email using system Git, then review the commit again."))?;
            let end = value
                .rfind('>')
                .ok_or_else(|| invalid("Configure a valid Git author name and email."))?;
            Ok(value[..=end].to_owned())
        };
        let original = if amend {
            Some(self.amend_source(&runner)?)
        } else {
            None
        };
        let author = match &original {
            Some(source) => source.author.clone(),
            None => identity("GIT_AUTHOR_IDENT")?,
        };
        let committer = identity("GIT_COMMITTER_IDENT")?;
        let tree = run(&["write-tree"])?;
        if let Some(parent) = &snapshot.head {
            if run(&["rev-parse", "--verify", &format!("{parent}^{{tree}}")])? == tree
                && (!amend
                    || original
                        .as_ref()
                        .is_some_and(|source| source.message.trim_end() == message))
            {
                return Err(invalid(
                    "The message and staged tree have no changes to commit.",
                ));
            }
        } else if run(&["ls-tree", "--name-only", &tree])?.is_empty() {
            return Err(invalid("Stage changes before creating a commit."));
        }
        Ok(CommitPlan {
            branch_ref,
            tree,
            parents: original
                .as_ref()
                .map(|source| source.parents.clone())
                .unwrap_or_else(|| snapshot.head.clone().into_iter().collect()),
            amend,
            author_date: original.as_ref().map(|source| source.author_date.clone()),
            parent: snapshot.head,
            author,
            committer,
            message,
            files,
        })
    }

    pub fn create_reviewed_commit(&self, runner: &GitRunner, plan: &CommitPlan) -> Result<String> {
        let runner = runner.for_local_inspection()?;
        let (summary, body) = plan
            .message
            .split_once("\n\n")
            .unwrap_or((&plan.message, ""));
        let fresh = self.prepare_commit_mode(&runner, summary, body, plan.amend)?;
        if &fresh != plan {
            return Err(invalid(
                "Commit review is stale. Review the staged changes and message again.",
            ));
        }
        let expected_snapshot = self.snapshot(&runner)?;
        let head_state = RefState::Symbolic(plan.branch_ref.as_bytes().to_vec());
        if self.ref_state(&runner, b"HEAD")? != head_state {
            return Err(invalid("HEAD must point directly to the reviewed local branch. Refresh and choose the branch again."));
        }
        let identity_parts = |identity: &str| -> Result<(String, String)> {
            let (name, email) = identity
                .rsplit_once(" <")
                .ok_or_else(|| invalid("Review a valid Git identity before committing."))?;
            Ok((
                name.to_owned(),
                email
                    .strip_suffix('>')
                    .ok_or_else(|| invalid("Invalid Git email."))?
                    .to_owned(),
            ))
        };
        let (author_name, author_email) = identity_parts(&plan.author)?;
        let (committer_name, committer_email) = identity_parts(&plan.committer)?;
        let overrides = [
            format!("author.name={author_name}"),
            format!("author.email={author_email}"),
            format!("committer.name={committer_name}"),
            format!("committer.email={committer_email}"),
        ];
        let mut args = vec![
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-c",
            "commit.gpgsign=false",
        ];
        for value in &overrides {
            args.extend(["-c", value]);
        }
        args.extend(["commit-tree", &plan.tree]);
        for parent in &plan.parents {
            args.extend(["-p", parent]);
        }
        args.extend(["-m", &plan.message]);
        let oid = output(runner.run_internal(
            Some(&self.root),
            args,
            &Cancellation::default(),
            None,
            false,
            plan.author_date.as_deref(),
        )?)?;
        if !matches!(oid.len(), 40 | 64)
            || !oid.bytes().all(|b| b.is_ascii_hexdigit())
            || oid.bytes().all(|b| b == b'0')
        {
            return Err(invalid("Git returned an invalid commit object ID."));
        }
        // Git prepares the current branch's HEAD lock automatically. A separate
        // verify HEAD command conflicts with that update on Git 2.43; recheck
        // HEAD's immediate symbolic target in the prepared validation instead.
        let mut input = b"start\0".to_vec();
        let mut checks = vec![(b"HEAD".to_vec(), head_state)];
        if plan.amend {
            let old = plan
                .parent
                .as_deref()
                .ok_or_else(|| invalid("There is no commit to amend."))?;
            let recovery = format!("refs/gitdesk/recovery/amend/{old}");
            let state = self.ref_state(&runner, recovery.as_bytes())?;
            match &state {
                RefState::Missing => {
                    input.extend(format!("create {recovery}\0{old}\0").as_bytes());
                }
                RefState::Direct(existing) if existing == old => {
                    input.extend(format!("verify {recovery}\0{old}\0").as_bytes());
                }
                _ => return Err(invalid("Amend recovery reference changed or is symbolic. Preserve it and inspect repository state before retrying.")),
            }
            checks.push((recovery.into_bytes(), state));
        }
        if let Some(old) = &plan.parent {
            input.extend(format!("update {}\0{oid}\0{old}\0", plan.branch_ref).as_bytes());
        } else {
            input.extend(format!("create {}\0{oid}\0", plan.branch_ref).as_bytes());
            checks.push((plan.branch_ref.as_bytes().to_vec(), RefState::Missing));
        }
        input.extend(b"prepare\0");
        let mut transaction = RefTransaction::new(input);
        transaction.refs = checks;
        transaction.reflog = Some(
            if plan.amend {
                "GitDesk: amend"
            } else {
                "GitDesk: commit"
            }
            .into(),
        );
        let reviewed = plan.clone();
        transaction.validate = Some(std::sync::Arc::new(move |repo, runner| {
            let (summary, body) = reviewed
                .message
                .split_once("\n\n")
                .unwrap_or((&reviewed.message, ""));
            if repo.prepare_commit_mode(runner, summary, body, reviewed.amend)? != reviewed {
                return Err(invalid("Commit review changed while the reference locks were held. Review staged changes again."));
            }
            Ok(())
        }));
        self.run_ref_transaction(
            &runner,
            &expected_snapshot,
            transaction,
            &Cancellation::default(),
        )?;
        Ok(oid)
    }
}

#[derive(Clone, Debug)]
pub struct CoAuthor {
    pub name: String,
    pub email: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitTemplate {
    pub text: String,
    pub scope: String,
}

pub fn coauthored_body(body: &str, authors: &[CoAuthor]) -> Result<String> {
    if authors.len() > 20 {
        return Err(invalid("A commit supports at most 20 added co-authors."));
    }
    let normalized = body.replace("\r\n", "\n");
    let mut result = normalized.trim_end().to_owned();
    let footer = result.rsplit("\n\n").next().unwrap_or("");
    let mut seen = std::collections::HashSet::new();
    for line in footer.lines() {
        if line.to_ascii_lowercase().starts_with("co-authored-by:") {
            if let Some((_, email)) = line.rsplit_once('<') {
                if let Some(email) = email.strip_suffix('>') {
                    seen.insert(email.to_lowercase());
                }
            }
        }
    }
    let known_footer = !footer.is_empty()
        && footer.lines().all(|line| {
            [
                "co-authored-by:",
                "signed-off-by:",
                "reviewed-by:",
                "acked-by:",
                "tested-by:",
                "reported-by:",
            ]
            .iter()
            .any(|prefix| line.to_ascii_lowercase().starts_with(prefix))
        });
    let mut trailers = Vec::new();
    for author in authors {
        let name = author.name.trim();
        let email = author.email.trim();
        if name.is_empty()
            || author.name.chars().any(char::is_control)
            || author.email.chars().any(char::is_control)
            || name.len() > 200
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>'))
            || email.len() > 254
            || email
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>'))
            || email.matches('@').count() != 1
            || email.starts_with('@')
            || email.ends_with('@')
        {
            return Err(invalid(
                "Each co-author needs a name and email without line breaks or angle brackets.",
            ));
        }
        if seen.insert(email.to_lowercase()) {
            trailers.push(format!("Co-authored-by: {name} <{email}>"));
        }
    }
    if !trailers.is_empty() {
        if !result.is_empty() {
            result.push_str(if known_footer { "\n" } else { "\n\n" });
        }
        result.push_str(&trailers.join("\n"));
    }
    if result.len() > 16_000 {
        return Err(invalid(
            "The body and co-author trailers exceed 16,000 bytes.",
        ));
    }
    Ok(result)
}

impl Repository {
    pub fn prepare_coauthored_commit(
        &self,
        runner: &GitRunner,
        summary: &str,
        body: &str,
        authors: &[CoAuthor],
    ) -> Result<CommitPlan> {
        self.prepare_commit(runner, summary, &coauthored_body(body, authors)?)
    }

    pub fn commit_template(&self, runner: &GitRunner) -> Result<Option<CommitTemplate>> {
        use std::io::Read;
        let runner = runner.frozen()?;
        let raw = runner.run(
            Some(&self.root),
            [
                "config",
                "--null",
                "--show-scope",
                "--path",
                "--default",
                "",
                "--get",
                "commit.template",
            ],
            &Cancellation::default(),
        )?;
        let fields: Vec<_> = raw.split(|byte| *byte == 0).collect();
        if fields.len() != 3 || !fields[2].is_empty() {
            return Err(invalid(
                "Git returned an unsupported template configuration.",
            ));
        }
        if fields[1].is_empty() {
            return Ok(None);
        }
        let scope = std::str::from_utf8(fields[0])
            .map_err(|_| invalid("Invalid template scope."))?
            .to_owned();
        #[cfg(unix)]
        let configured = {
            use std::os::unix::ffi::OsStrExt;
            std::path::PathBuf::from(std::ffi::OsStr::from_bytes(fields[1]))
        };
        #[cfg(not(unix))]
        let configured = std::path::PathBuf::from(
            std::str::from_utf8(fields[1])
                .map_err(|_| invalid("Unsupported template path encoding."))?,
        );
        let path = self.root.join(configured).canonicalize().map_err(|_| invalid("The configured commit template is unavailable. Check commit.template using system Git."))?;
        if matches!(scope.as_str(), "local" | "worktree")
            && !path.starts_with(self.root.canonicalize().map_err(crate::io_error)?)
            && !path.starts_with(self.git_dir.canonicalize().map_err(crate::io_error)?)
        {
            return Err(invalid("Repository commit templates must be inside the working directory or Git directory. External repository-configured templates are not supported."));
        }
        let metadata = std::fs::metadata(&path).map_err(crate::io_error)?;
        if !metadata.is_file() {
            return Err(invalid("The commit template must be a regular text file."));
        }
        if metadata.len() > 16_384 {
            return Err(invalid("Commit templates must be at most 16 KiB."));
        }
        let file = std::fs::File::open(&path).map_err(crate::io_error)?;
        if !file.metadata().map_err(crate::io_error)?.is_file() {
            return Err(invalid("The commit template must be a regular text file."));
        }
        let mut bytes = Vec::new();
        file.take(16_385)
            .read_to_end(&mut bytes)
            .map_err(crate::io_error)?;
        if bytes.len() > 16_384 || bytes.contains(&0) {
            return Err(invalid(
                "The commit template is oversized or contains binary data.",
            ));
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| invalid("Commit templates must use UTF-8 text."))?;
        let config = |key, default| {
            runner
                .run(
                    Some(&self.root),
                    ["config", "--get", "--default", default, key],
                    &Cancellation::default(),
                )
                .and_then(output)
        };
        let mut prefix = config("core.commentString", "")?;
        if prefix.is_empty() {
            prefix = config("core.commentChar", "#")?;
        }
        if prefix == "auto"
            || prefix.is_empty()
            || prefix.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(invalid(
                "Configure a fixed Git comment prefix before loading a template.",
            ));
        }
        let text = text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|line| !line.starts_with(&prefix))
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned();
        Ok(Some(CommitTemplate { text, scope }))
    }
}

#[derive(Clone, Debug)]
pub struct AmendSource {
    pub oid: String,
    pub message: String,
    pub author: String,
    pub author_date: String,
    pub parents: Vec<String>,
}
impl Repository {
    pub fn amend_source(&self, runner: &GitRunner) -> Result<AmendSource> {
        let runner = runner.frozen()?;
        let head = self
            .snapshot(&runner)?
            .head
            .ok_or_else(|| invalid("There is no commit to amend."))?;
        let raw = runner.run(
            Some(&self.root),
            [
                "--no-replace-objects",
                "log",
                "-1",
                "--no-show-signature",
                "--no-notes",
                "--no-patch",
                "--encoding=UTF-8",
                "--format=%an%x00%ae%x00%aI%x00%P%x00%B%x00",
                &head,
                "--",
            ],
            &Cancellation::default(),
        )?;
        if raw.len() > 65_536 {
            return Err(invalid(
                "The original commit metadata is too large to amend in GitDesk.",
            ));
        }
        let text = std::str::from_utf8(&raw)
            .map_err(|_| invalid("Amending requires UTF-8 commit metadata."))?;
        let fields: Vec<_> = text.split('\0').collect();
        if fields.len() != 6 || !fields[5].trim().is_empty() || fields[4].len() > 16_202 {
            return Err(invalid(
                "The original commit message is unsupported or too large to edit.",
            ));
        }
        if fields[0].is_empty()
            || fields[0].len() > 1024
            || fields[1].is_empty()
            || fields[1].len() > 254
            || fields[0]
                .chars()
                .any(|c| c.is_control() || matches!(c, '<' | '>'))
            || fields[1]
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>'))
        {
            return Err(invalid(
                "The original author metadata is unsupported. Use system Git to inspect it.",
            ));
        }
        let parents = fields[3]
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if parents
            .iter()
            .any(|oid| oid.len() != head.len() || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(invalid("Invalid original commit parents."));
        }
        Ok(AmendSource {
            oid: head,
            message: fields[4].trim_end().to_owned(),
            author: format!("{} <{}>", fields[0], fields[1]),
            author_date: fields[2].to_owned(),
            parents,
        })
    }
}
