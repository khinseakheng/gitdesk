//! Whole-file index changes. Callers serialize against the repository queue.
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot};
use std::ffi::OsString;
mod reopen;
pub use reopen::{ReopenEntry, ReopenInventory, ReopenReview};

impl Repository {
    pub fn change_index(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        selected: &[usize],
        stage: bool,
    ) -> Result<()> {
        let invalid = || {
            GitError::new(
                ErrorKind::InvalidInput,
                "Select changed files from the current staging group.",
            )
        };
        if self.bare || selected.is_empty() || selected.len() > 10_000 {
            return Err(invalid());
        }
        let runner = runner.frozen()?;
        let current = self.snapshot(&runner)?;
        if &current != expected {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Repository changed. Refresh and select the files again.",
            ));
        }
        let mut args = self.disabled_filter_args(&runner)?;
        if stage && !args.is_empty() {
            return Err(GitError::new(ErrorKind::UntrustedConfiguration, "Staging repositories with configured content filters is not supported yet. Use trusted system Git to preserve filter behavior."));
        }
        args.extend(
            [
                "--literal-pathspecs",
                "--no-replace-objects",
                "-c",
                "submodule.recurse=false",
            ]
            .map(OsString::from),
        );
        if stage {
            args.extend(["add", "--all"].map(OsString::from));
        } else if current.head.is_some() {
            args.extend(["reset", "--quiet", "HEAD"].map(OsString::from));
        } else {
            args.extend(["rm", "--cached", "--force", "--quiet"].map(OsString::from));
        }
        args.push("--".into());
        let mut paths = std::collections::BTreeSet::new();
        for index in selected {
            let file = current.files.get(*index).ok_or_else(invalid)?;
            if file.conflicted
                || (if stage {
                    file.worktree == '.'
                } else {
                    matches!(file.index, '.' | '?')
                })
            {
                return Err(invalid());
            }
            paths.insert(file.path.as_slice());
            if !stage && file.index == 'R' {
                if let Some(original) = &file.original_path {
                    paths.insert(original.as_slice());
                }
            }
        }
        for path in paths {
            #[cfg(unix)]
            let path = {
                use std::os::unix::ffi::OsStrExt;
                std::ffi::OsStr::from_bytes(path)
            };
            #[cfg(not(unix))]
            let path = std::ffi::OsStr::new(std::str::from_utf8(path).map_err(|_| invalid())?);
            // Never recursively add a collapsed nested repository or submodule.
            if stage
                && std::fs::symlink_metadata(self.root.join(path))
                    .is_ok_and(|metadata| metadata.is_dir())
            {
                return Err(GitError::new(
                    ErrorKind::InvalidInput,
                    "Directory and submodule staging is not supported. Select individual files.",
                ));
            }
            args.push(path.to_os_string());
        }
        runner.run(Some(&self.root), args, &Cancellation::default())?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictStage {
    pub stage: u8,
    pub mode: String,
    pub oid: String,
}
impl Repository {
    pub fn conflict_stages(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
    ) -> Result<Vec<ConflictStage>> {
        let invalid = || {
            GitError::new(
                ErrorKind::InvalidInput,
                "Conflict selection changed. Refresh and select the file again.",
            )
        };
        let runner = runner.for_local_inspection()?;
        if self.snapshot(&runner)? != *expected {
            return Err(invalid());
        }
        let file = expected
            .files
            .get(index)
            .filter(|file| file.conflicted)
            .ok_or_else(invalid)?;
        #[cfg(unix)]
        let path = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(file.path.clone())
        };
        #[cfg(not(unix))]
        let path = OsString::from(std::str::from_utf8(&file.path).map_err(|_| invalid())?);
        let args = [
            OsString::from("--literal-pathspecs"),
            "ls-files".into(),
            "--unmerged".into(),
            "-z".into(),
            "--".into(),
            path,
        ];
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        if raw.len() > 64 * 1024 || !raw.ends_with(&[0]) {
            return Err(invalid());
        }
        let mut stages = Vec::new();
        for row in raw[..raw.len() - 1].split(|b| *b == 0) {
            let tab = row.iter().position(|b| *b == b'\t').ok_or_else(invalid)?;
            if row[tab + 1..] != file.path {
                return Err(invalid());
            }
            let parts = row[..tab].split(|b| *b == b' ').collect::<Vec<_>>();
            if parts.len() != 3
                || parts[0].len() != 6
                || !parts[0].iter().all(|b| (b'0'..=b'7').contains(b))
                || !matches!(parts[1].len(), 40 | 64)
                || !parts[1].iter().all(u8::is_ascii_hexdigit)
            {
                return Err(invalid());
            }
            let stage = match parts[2] {
                b"1" => 1,
                b"2" => 2,
                b"3" => 3,
                _ => return Err(invalid()),
            };
            if stages.iter().any(|s: &ConflictStage| s.stage == stage) {
                return Err(invalid());
            }
            stages.push(ConflictStage {
                stage,
                mode: String::from_utf8_lossy(parts[0]).into_owned(),
                oid: String::from_utf8_lossy(parts[1]).into_owned(),
            });
        }
        if stages.is_empty() || self.snapshot(&runner)? != *expected {
            return Err(invalid());
        }
        stages.sort_by_key(|s| s.stage);
        Ok(stages)
    }
}

impl Repository {
    pub fn conflict_stage_content(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        stage: u8,
        reviewed_oid: &str,
    ) -> Result<(String, Option<usize>, Option<String>)> {
        let stale = || {
            GitError::new(
                ErrorKind::InvalidInput,
                "Conflict stage changed. Refresh and inspect it again.",
            )
        };
        let runner = runner.for_local_inspection()?;
        let stages = self.conflict_stages(&runner, expected, index)?;
        let selected = stages
            .iter()
            .find(|s| s.stage == stage && s.oid == reviewed_oid)
            .ok_or_else(stale)?;
        let result = if selected.mode == "160000" {
            ("submodule".into(), None, None)
        } else {
            if runner.run(
                Some(&self.root),
                ["--no-replace-objects", "cat-file", "-t", &selected.oid],
                &Cancellation::default(),
            )? != b"blob\n"
            {
                return Err(stale());
            }
            let size = runner.run(
                Some(&self.root),
                ["--no-replace-objects", "cat-file", "-s", &selected.oid],
                &Cancellation::default(),
            )?;
            let size = std::str::from_utf8(&size)
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .ok_or_else(stale)?;
            if size > 128 * 1024 {
                ("large".into(), Some(size), None)
            } else {
                let bytes = runner.run(
                    Some(&self.root),
                    ["--no-replace-objects", "cat-file", "blob", &selected.oid],
                    &Cancellation::default(),
                )?;
                if bytes.len() != size {
                    return Err(stale());
                }
                match String::from_utf8(bytes) {
                    Ok(text) if !text.contains('\0') => ("text".into(), Some(size), Some(text)),
                    _ => ("binary".into(), Some(size), None),
                }
            }
        };
        if self.conflict_stages(&runner, expected, index)? != stages {
            return Err(stale());
        }
        Ok(result)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolutionReview {
    pub raw_oid: String,
    pub staged_oid: String,
    pub mode: String,
    pub text: String,
    pub kind: String,
    pub source_stage: Option<u8>,
    pub bytes: Vec<u8>,
    pub stages: Vec<ConflictStage>,
}
impl Repository {
    pub fn resolution_review(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
    ) -> Result<ResolutionReview> {
        let invalid = || {
            GitError::new(ErrorKind::InvalidInput, "Select a regular text conflict file without conflict markers, then refresh and review its resolution.")
        };
        let mut runner = runner.for_local_inspection()?;
        if !self.disabled_filter_args(&runner)?.is_empty() {
            return Err(GitError::new(
                ErrorKind::UntrustedConfiguration,
                "Resolve configured content filters with trusted system Git.",
            ));
        }
        let stages = self.conflict_stages(&runner, expected, index)?;
        if stages
            .iter()
            .any(|s| !matches!(s.mode.as_str(), "100644" | "100755" | "120000"))
        {
            return Err(invalid());
        }
        let file = &expected.files[index];
        let (bytes, mode) = read_resolution_bytes(&self.root, &file.path)?;
        let (kind, text) = if mode == "000000" {
            ("delete", String::new())
        } else {
            match String::from_utf8(bytes.clone()) {
                Ok(text) if !text.contains('\0') => {
                    if mode != "120000"
                        && text.lines().any(|line| {
                            ["<<<<<<<", "=======", ">>>>>>>", "|||||||"]
                                .iter()
                                .any(|marker| line.starts_with(marker))
                        })
                    {
                        return Err(invalid());
                    }
                    (if mode == "120000" { "symlink" } else { "text" }, text)
                }
                _ => ("binary", String::new()),
            }
        };
        runner.blob_input = Some(std::sync::Arc::new(bytes.clone()));
        let raw = runner.run(
            Some(&self.root),
            [
                "--no-replace-objects",
                "hash-object",
                "--no-filters",
                "--stdin",
            ],
            &Cancellation::default(),
        )?;
        let raw_oid = String::from_utf8(raw)
            .map_err(|_| invalid())?
            .trim()
            .to_owned();
        let staged_oid = raw_oid.clone();
        if read_resolution_bytes(&self.root, &file.path)? != (bytes.clone(), mode.clone())
            || self.conflict_stages(&runner, expected, index)? != stages
        {
            return Err(invalid());
        }
        Ok(ResolutionReview {
            raw_oid,
            staged_oid,
            mode,
            text,
            kind: kind.into(),
            source_stage: None,
            bytes,
            stages,
        })
    }
    pub fn resolution_gitlink_review(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        stage: u8,
    ) -> Result<ResolutionReview> {
        let stages = self.conflict_stages(runner, expected, index)?;
        if stages.iter().any(|value| value.mode != "160000") {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Select a submodule conflict pointer.",
            ));
        }
        let selected = stages
            .iter()
            .find(|value| value.stage == stage)
            .ok_or_else(|| {
                GitError::new(
                    ErrorKind::InvalidInput,
                    "The selected submodule side is absent.",
                )
            })?;
        Ok(ResolutionReview {
            raw_oid: selected.oid.clone(),
            staged_oid: selected.oid.clone(),
            mode: "160000".into(),
            text: String::new(),
            kind: "gitlink".into(),
            source_stage: Some(stage),
            bytes: vec![],
            stages,
        })
    }
    fn revalidate_resolution(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        reviewed: &ResolutionReview,
    ) -> Result<ResolutionReview> {
        if let Some(stage) = reviewed.source_stage {
            self.resolution_gitlink_review(runner, expected, index, stage)
        } else {
            self.resolution_review(runner, expected, index)
        }
    }
    pub fn mark_conflict_resolved(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
        reviewed: &ResolutionReview,
        confirmed: bool,
    ) -> Result<()> {
        if cfg!(not(unix)) {
            return Err(GitError::new(ErrorKind::Unavailable,"Conflict resolution staging requires a verified native file/index adapter on this platform."));
        }
        if !confirmed || self.revalidate_resolution(runner, expected, index, reviewed)? != *reviewed
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Resolution changed or was not confirmed. Review it again.",
            ));
        }
        let runner = runner.for_local_inspection()?;
        let file = &expected.files[index];
        #[cfg(unix)]
        let path = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(file.path.clone())
        };
        #[cfg(not(unix))]
        let path =
            OsString::from(std::str::from_utf8(&file.path).map_err(|_| {
                GitError::new(ErrorKind::InvalidInput, "Unsupported path encoding.")
            })?);
        if reviewed.kind != "gitlink" && reviewed.kind != "delete" {
            let mut writer = runner.frozen()?;
            writer.blob_input = Some(std::sync::Arc::new(reviewed.bytes.clone()));
            let written = writer.run(
                Some(&self.root),
                [
                    "--no-replace-objects",
                    "hash-object",
                    "-w",
                    "--no-filters",
                    "--stdin",
                ],
                &Cancellation::default(),
            )?;
            if String::from_utf8_lossy(&written).trim() != reviewed.raw_oid {
                return Err(GitError::new(
                    ErrorKind::InvalidInput,
                    "Resolution object changed. Review again.",
                ));
            }
        }
        let transaction = ResolutionIndex::begin(self)?;
        if self.revalidate_resolution(&runner, expected, index, reviewed)? != *reviewed {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Resolution changed. Review again.",
            ));
        }
        let mut index_runner = runner.frozen()?;
        index_runner.index_file = Some(transaction.path.clone());
        if reviewed.kind == "delete" {
            index_runner.run(
                Some(&self.root),
                [
                    OsString::from("--literal-pathspecs"),
                    "update-index".into(),
                    "--force-remove".into(),
                    "--".into(),
                    path.clone(),
                ],
                &Cancellation::default(),
            )?;
        } else {
            index_runner.run(
                Some(&self.root),
                [
                    OsString::from("--no-replace-objects"),
                    "update-index".into(),
                    "--add".into(),
                    "--cacheinfo".into(),
                    reviewed.mode.clone().into(),
                    reviewed.staged_oid.clone().into(),
                    path.clone(),
                ],
                &Cancellation::default(),
            )?;
        }
        transaction.publish(self)?;
        let after = self.snapshot(&runner)?;
        let staged = runner.run(
            Some(&self.root),
            [
                OsString::from("--literal-pathspecs"),
                "ls-files".into(),
                "--stage".into(),
                "-z".into(),
                "--".into(),
                path.clone(),
            ],
            &Cancellation::default(),
        )?;
        let mut staged_expected = Vec::new();
        if reviewed.kind != "delete" {
            staged_expected
                .extend(format!("{} {} 0\t", reviewed.mode, reviewed.staged_oid).as_bytes());
            staged_expected.extend(&file.path);
            staged_expected.push(0);
        }
        let mut old = expected.clone();
        old.files.retain(|f| f.path != file.path);
        let mut observed = after.clone();
        observed.files.retain(|f| f.path != file.path);
        if staged != staged_expected
            || old != observed
            || after
                .files
                .iter()
                .any(|f| f.path == file.path && f.conflicted)
        {
            return Err(GitError::new(ErrorKind::InvalidInput,"Resolution staging returned with unexpected changes. Inspect the index; no rollback was attempted."));
        }
        Ok(())
    }
}

#[cfg(unix)]
fn read_resolution_bytes(root: &std::path::Path, path: &[u8]) -> Result<(Vec<u8>, String)> {
    use std::{
        io::Read,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
            },
        },
    };
    let invalid = || {
        GitError::new(ErrorKind::InvalidInput,"Resolution path must be a single-link regular file inside the repository without symlink parents (128 KiB maximum).")
    };
    let mut directory = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)
        .map_err(crate::io_error)?;
    let parts = std::path::Path::new(std::ffi::OsStr::from_bytes(path))
        .components()
        .collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        let std::path::Component::Normal(name) = part else {
            return Err(invalid());
        };
        let name = std::ffi::CString::new(name.as_bytes()).map_err(|_| invalid())?;
        let last = index + 1 == parts.len();
        if last {
            let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
            let status = unsafe {
                libc::fstatat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    stat.as_mut_ptr(),
                    libc::AT_SYMLINK_NOFOLLOW,
                )
            };
            if status < 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() == std::io::ErrorKind::NotFound {
                    return Ok((vec![], "000000".into()));
                }
                return Err(crate::io_error(error));
            }
            let stat = unsafe { stat.assume_init() };
            if stat.st_mode & libc::S_IFMT == libc::S_IFLNK {
                if stat.st_nlink != 1 {
                    return Err(invalid());
                }
                let mut bytes = vec![0u8; 128 * 1024 + 1];
                let length = unsafe {
                    libc::readlinkat(
                        directory.as_raw_fd(),
                        name.as_ptr(),
                        bytes.as_mut_ptr().cast(),
                        bytes.len(),
                    )
                };
                if length < 0 {
                    return Err(crate::io_error(std::io::Error::last_os_error()));
                }
                if length as usize > 128 * 1024 {
                    return Err(invalid());
                }
                bytes.truncate(length as usize);
                return Ok((bytes, "120000".into()));
            }
        }
        let flags = libc::O_RDONLY
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | if last {
                libc::O_NONBLOCK
            } else {
                libc::O_DIRECTORY
            };
        // Each lookup stays relative to a held directory descriptor; symlink parents are refused.
        let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(crate::io_error(std::io::Error::last_os_error()));
        }
        let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
        if last {
            let metadata = file.metadata().map_err(crate::io_error)?;
            if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > 128 * 1024 {
                return Err(invalid());
            }
            let mut bytes = Vec::new();
            file.by_ref()
                .take(128 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(crate::io_error)?;
            if bytes.len() > 128 * 1024 {
                return Err(invalid());
            }
            return Ok((
                bytes,
                if metadata.permissions().mode() & 0o111 != 0 {
                    "100755"
                } else {
                    "100644"
                }
                .into(),
            ));
        }
        directory = file;
    }
    Err(invalid())
}
#[cfg(not(unix))]
fn read_resolution_bytes(_: &std::path::Path, _: &[u8]) -> Result<(Vec<u8>, String)> {
    Err(GitError::new(
        ErrorKind::Unavailable,
        "Conflict resolution writes require a verified no-follow file adapter on this platform.",
    ))
}

struct ResolutionIndex {
    path: std::path::PathBuf,
    original: Vec<u8>,
    published: bool,
}
impl ResolutionIndex {
    fn begin(repo: &Repository) -> Result<Self> {
        use std::io::Write;
        let source = repo.git_dir.join("index");
        let metadata = std::fs::symlink_metadata(&source).map_err(crate::io_error)?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > 64 * 1024 * 1024
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Unsupported index file.",
            ));
        }
        let path = repo.git_dir.join("index.lock");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| if error.kind()==std::io::ErrorKind::AlreadyExists {GitError::new(ErrorKind::Locked,"The index is locked by another operation. Inspect the lock owner and retry after it finishes; GitDesk did not remove it.")}else{crate::io_error(error)})?;
        let original = match read_index_bytes(&source) {
            Ok(value) => value,
            Err(error) => {
                let _ = std::fs::remove_file(&path);
                return Err(error);
            }
        };
        let transaction = Self {
            path,
            original,
            published: false,
        };
        file.write_all(&transaction.original)
            .map_err(crate::io_error)?;
        file.set_permissions(metadata.permissions())
            .map_err(crate::io_error)?;
        file.sync_all().map_err(crate::io_error)?;
        Ok(transaction)
    }
    fn publish(mut self, repo: &Repository) -> Result<()> {
        if read_index_bytes(&repo.git_dir.join("index"))? != self.original {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Index changed outside its lock. Inspect before retrying.",
            ));
        }
        std::fs::File::open(&self.path)
            .map_err(crate::io_error)?
            .sync_all()
            .map_err(crate::io_error)?;
        std::fs::rename(&self.path, repo.git_dir.join("index")).map_err(crate::io_error)?;
        self.published = true;
        Ok(())
    }
}
impl Drop for ResolutionIndex {
    fn drop(&mut self) {
        if !self.published {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn read_index_bytes(path: &std::path::Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options.open(path).map_err(crate::io_error)?;
    let metadata = file.metadata().map_err(crate::io_error)?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 * 1024 {
        return Err(GitError::new(
            ErrorKind::OutputLimit,
            "Index exceeds the supported resolution size.",
        ));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(crate::io_error)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(GitError::new(
            ErrorKind::OutputLimit,
            "Index exceeds the supported resolution size.",
        ));
    }
    Ok(bytes)
}
