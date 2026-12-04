//! Bounded, read-only commit DAG retrieval in Git topological order.
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result};

pub const HISTORY_LIMIT: usize = 500;
pub const HISTORY_VIEW_LIMIT: usize = 5_000;

#[derive(Debug, PartialEq, Eq)]
pub struct Commit {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub authored_at: i64,
    pub committer: String,
    pub committed_at: i64,
    pub message: String,
}

pub struct History {
    pub commits: Vec<Commit>,
    pub truncated: bool,
    pub next_oid: Option<String>,
}

fn malformed() -> GitError {
    GitError::new(ErrorKind::Git, "Git returned malformed commit history.")
}

fn oid(value: &[u8]) -> Result<String> {
    if !(4..=128).contains(&value.len()) || !value.iter().all(u8::is_ascii_hexdigit) {
        return Err(malformed());
    }
    String::from_utf8(value.to_vec()).map_err(|_| malformed())
}

fn parse(raw: &[u8]) -> Result<History> {
    if raw.is_empty() {
        return Ok(History {
            commits: vec![],
            truncated: false,
            next_oid: None,
        });
    }
    let raw = raw.strip_suffix(&[0]).ok_or_else(malformed)?;
    let fields: Vec<_> = raw.split(|byte| *byte == 0).collect();
    let (rows, remainder) = fields.as_chunks::<7>();
    if !remainder.is_empty() || rows.len() > HISTORY_LIMIT + 1 {
        return Err(malformed());
    }
    let next_oid = rows.get(HISTORY_LIMIT).map(|row| oid(row[0])).transpose()?;
    let truncated = next_oid.is_some();
    let commits = rows
        .iter()
        .take(HISTORY_LIMIT)
        .map(|row| {
            Ok(Commit {
                oid: oid(row[0])?,
                parents: row[1]
                    .split(|byte| *byte == b' ')
                    .filter(|part| !part.is_empty())
                    .map(oid)
                    .collect::<Result<_>>()?,
                author: String::from_utf8_lossy(row[2]).into_owned(),
                authored_at: std::str::from_utf8(row[3])
                    .map_err(|_| malformed())?
                    .parse()
                    .map_err(|_| malformed())?,
                committer: String::from_utf8_lossy(row[4]).into_owned(),
                committed_at: std::str::from_utf8(row[5])
                    .map_err(|_| malformed())?
                    .parse()
                    .map_err(|_| malformed())?,
                message: String::from_utf8_lossy(row[6]).into_owned(),
            })
        })
        .collect::<Result<_>>()?;
    Ok(History {
        commits,
        truncated,
        next_oid,
    })
}

impl Repository {
    pub fn history(&self, runner: &GitRunner) -> Result<History> {
        self.history_page(runner, 0, None)
    }

    pub fn history_page(
        &self,
        runner: &GitRunner,
        offset: usize,
        expected: Option<&str>,
    ) -> Result<History> {
        if offset >= HISTORY_VIEW_LIMIT
            || !offset.is_multiple_of(HISTORY_LIMIT)
            || (offset == 0) != expected.is_none()
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Invalid history page.",
            ));
        }
        let skip = format!("--skip={offset}");
        let limit = format!("--max-count={}", HISTORY_LIMIT + 1);
        let raw = runner.run(
            Some(&self.root),
            [
                "--no-replace-objects",
                "-c",
                "log.showSignature=false",
                "-c",
                "protocol.file.allow=never",
                "-c",
                "protocol.https.allow=never",
                "-c",
                "protocol.ssh.allow=never",
                "log",
                "--exclude=refs/gitdesk/recovery/*",
                "--all",
                "--topo-order",
                "--no-notes",
                "--no-decorate",
                "--no-show-signature",
                "--no-patch",
                "--no-color",
                "--encoding=UTF-8",
                "-z",
                "--format=%H%x00%P%x00%an%x00%at%x00%cn%x00%ct%x00%B",
                &limit,
                &skip,
                "--",
            ],
            &Cancellation::default(),
        )?;
        let history = parse(&raw)?;
        if let Some(expected) = expected {
            if history.commits.first().map(|commit| commit.oid.as_str()) != Some(expected) {
                return Err(GitError::new(
                    ErrorKind::InvalidInput,
                    "The history changed. Reload it before loading older commits.",
                ));
            }
        }
        Ok(history)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ChangedPath {
    pub status: char,
    pub path: Vec<u8>,
}

fn diff_args<'a>(target: &'a str, base: Option<&'a str>) -> Result<Vec<&'a str>> {
    if !std::iter::once(target).chain(base).all(|value| {
        matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            "A full commit object ID is required.",
        ));
    }
    Ok(vec![
        "--no-replace-objects",
        "--literal-pathspecs",
        "-c",
        "protocol.file.allow=never",
        "-c",
        "protocol.https.allow=never",
        "-c",
        "protocol.ssh.allow=never",
        "diff-tree",
        "--root",
        "--no-commit-id",
        "--no-renames",
        "--no-relative",
        "--ignore-submodules=none",
        "--no-ext-diff",
        "--no-textconv",
        "-r",
    ])
}

impl Repository {
    pub fn changed_paths(
        &self,
        runner: &GitRunner,
        target: &str,
        base: Option<&str>,
    ) -> Result<Vec<ChangedPath>> {
        let mut args = diff_args(target, base)?;
        args.extend(["--name-status", "-z"]);
        args.extend(base);
        args.extend([target, "--"]);
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        if raw.is_empty() {
            return Ok(vec![]);
        }
        let raw = raw.strip_suffix(&[0]).ok_or_else(malformed)?;
        let mut fields = raw.split(|byte| *byte == 0);
        let mut changes = Vec::new();
        while let Some(status) = fields.next() {
            let path = fields
                .next()
                .filter(|path| !path.is_empty())
                .ok_or_else(malformed)?;
            if status.len() != 1 || !b"ADMTUXB".contains(&status[0]) {
                return Err(malformed());
            }
            changes.push(ChangedPath {
                status: char::from(status[0]),
                path: path.to_vec(),
            });
        }
        Ok(changes)
    }
}

impl Repository {
    pub fn commit_patch(
        &self,
        runner: &GitRunner,
        target: &str,
        base: Option<&str>,
        file_index: usize,
    ) -> Result<String> {
        self.commit_patch_with_whitespace(runner, target, base, file_index, false)
    }

    pub fn commit_patch_with_whitespace(
        &self,
        runner: &GitRunner,
        target: &str,
        base: Option<&str>,
        file_index: usize,
        ignore_whitespace: bool,
    ) -> Result<String> {
        let runner = runner.frozen()?;
        let changes = self.changed_paths(&runner, target, base)?;
        let path = &changes
            .get(file_index)
            .ok_or_else(|| {
                GitError::new(
                    ErrorKind::InvalidInput,
                    "This file is outside the selected comparison.",
                )
            })?
            .path;
        let mut args = diff_args(target, base)?;
        args.extend([
            "--patch",
            "--no-color",
            "--submodule=short",
            "--no-indent-heuristic",
            "--unified=3",
            "--output-indicator-new=+",
            "--output-indicator-old=-",
            "--output-indicator-context= ",
        ]);
        if ignore_whitespace {
            args.push("--ignore-all-space");
        }
        args.extend(base);
        args.extend([target, "--"]);
        let mut args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            args.push(std::ffi::OsStr::from_bytes(path).into());
        }
        #[cfg(not(unix))]
        args.push(std::str::from_utf8(path).map_err(|_| malformed())?.into());
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        preview_text(&raw)
    }

    pub fn working_patch(
        &self,
        runner: &GitRunner,
        file: &crate::FileStatus,
        staged: bool,
    ) -> Result<String> {
        self.working_patch_with_whitespace(runner, file, staged, false)
    }

    pub fn working_patch_with_whitespace(
        &self,
        runner: &GitRunner,
        file: &crate::FileStatus,
        staged: bool,
        ignore_whitespace: bool,
    ) -> Result<String> {
        let status = if staged { file.index } else { file.worktree };
        let untracked = !staged && file.index == '?' && file.worktree == '?';
        if self.bare
            || file.conflicted
            || !(untracked || matches!(status, 'A' | 'M' | 'D' | 'R' | 'C' | 'T'))
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "This file has no supported changes in the selected group.",
            ));
        }
        if untracked {
            #[cfg(unix)]
            let path = {
                use std::os::unix::ffi::OsStrExt;
                std::path::Path::new(std::ffi::OsStr::from_bytes(&file.path))
            };
            #[cfg(not(unix))]
            let path =
                std::path::Path::new(std::str::from_utf8(&file.path).map_err(|_| malformed())?);
            if path
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                return Err(malformed());
            }
            let full = self.root.join(path);
            let metadata = std::fs::symlink_metadata(&full).map_err(crate::io_error)?;
            if !(metadata.is_file() || metadata.file_type().is_symlink()) {
                return Err(GitError::new(
                    ErrorKind::InvalidInput,
                    "Select an individual regular file or symbolic link to preview.",
                ));
            }
            let parent = full
                .parent()
                .ok_or_else(malformed)?
                .canonicalize()
                .map_err(crate::io_error)?;
            if !parent.starts_with(self.root.canonicalize().map_err(crate::io_error)?) {
                return Err(malformed());
            }
        }
        let runner = runner.frozen()?;
        let mut args = self.disabled_filter_args(&runner)?;
        args.extend(
            [
                "--literal-pathspecs",
                "--no-replace-objects",
                "-c",
                "protocol.file.allow=never",
                "-c",
                "protocol.https.allow=never",
                "-c",
                "protocol.ssh.allow=never",
                "diff",
                "--patch",
                "--no-color",
                "--no-relative",
                "--no-ext-diff",
                "--no-textconv",
                "--word-diff=none",
                "--no-renames",
                "--ignore-submodules=all",
                "--unified=3",
                "--output-indicator-new=+",
                "--output-indicator-old=-",
                "--output-indicator-context= ",
            ]
            .map(std::ffi::OsString::from),
        );
        if staged && file.index == 'R' {
            args.retain(|arg| arg != "--no-renames");
            args.push("--find-renames".into());
        }
        if ignore_whitespace {
            args.push("--ignore-all-space".into());
        }
        if staged {
            args.push("--cached".into());
        }
        if untracked {
            args.push("--no-index".into());
        }
        args.push("--".into());
        if untracked {
            args.push("/dev/null".into());
        }
        for path in std::iter::once(file.path.as_slice()).chain(
            file.original_path
                .as_deref()
                .filter(|_| staged && matches!(status, 'R' | 'C')),
        ) {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStrExt;
                args.push(std::ffi::OsStr::from_bytes(path).into());
            }
            #[cfg(not(unix))]
            args.push(std::str::from_utf8(path).map_err(|_| malformed())?.into());
        }
        let raw = if untracked {
            runner.run_internal(
                Some(&self.root),
                args,
                &Cancellation::default(),
                None,
                true,
                None,
            )?
        } else {
            runner.run(Some(&self.root), args, &Cancellation::default())?
        };
        preview_text(&raw)
    }
}

fn preview_text(raw: &[u8]) -> Result<String> {
    if raw.len() > 512 * 1024
        || raw
            .iter()
            .filter(|byte| **byte == b'\n')
            .take(5_001)
            .count()
            > 5_000
    {
        return Err(GitError::new(
            ErrorKind::OutputLimit,
            "This patch exceeds the preview limit (512 KiB or 5,000 lines).",
        ));
    }
    Ok(String::from_utf8_lossy(raw).into_owned())
}

impl Repository {
    /// Local-only, bounded commit identity/subject preview for an exact object ID.
    pub fn commit_target_preview(
        &self,
        runner: &GitRunner,
        target: &str,
    ) -> Result<(String, String, String)> {
        if !matches!(target.len(), 40 | 64) || !target.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Enter a full commit SHA.",
            ));
        }
        let runner = runner.for_local_inspection()?;
        let size = runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "-s", target],
            &Cancellation::default(),
        )?;
        if std::str::from_utf8(&size)
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .is_none_or(|n| n > 64 * 1024)
        {
            return Err(GitError::new(
                ErrorKind::OutputLimit,
                "Commit is too large for target preview.",
            ));
        }
        if runner.run(
            Some(&self.root),
            ["--no-replace-objects", "cat-file", "-t", target],
            &Cancellation::default(),
        )? != b"commit\n"
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Select a commit object.",
            ));
        }
        let raw = runner.run(
            Some(&self.root),
            [
                "--no-replace-objects",
                "show",
                "--no-patch",
                "--no-show-signature",
                "--format=%H%x00%an <%ae>%x00%s%x00",
                target,
                "--",
            ],
            &Cancellation::default(),
        )?;
        let fields = raw.split(|b| *b == 0).collect::<Vec<_>>();
        if fields.len() != 4
            || fields[3] != b"\n"
            || !fields[0].eq_ignore_ascii_case(target.as_bytes())
        {
            return Err(malformed());
        }
        Ok((
            String::from_utf8_lossy(fields[0]).into_owned(),
            String::from_utf8_lossy(fields[1]).into_owned(),
            String::from_utf8_lossy(fields[2]).into_owned(),
        ))
    }
}
