//! Local Git boundary. No shell, network service, or frontend-defined command execution.
mod branches;
pub use branches::{TagAnnotation, TagCommitTarget};
mod capabilities;
pub mod commits;
pub mod coordination;
pub mod diagnostics;
pub mod history;
pub mod https_auth;
pub mod hunks;
pub mod preferences;
mod progress;
mod ref_transactions;
pub mod refs;
pub mod remotes;
pub mod runtime;
mod staging;
pub use staging::{ConflictStage, ReopenEntry, ReopenInventory, ReopenReview, ResolutionReview};
pub mod tags;
pub mod tracking;
pub mod watch;
pub use capabilities::{GitCapabilities, GitVersion};
pub use progress::{GitProgress, ProgressPhase};
pub type ProgressCallback = Arc<dyn Fn(GitProgress) + Send + Sync>;

use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    Unavailable,
    NotRepository,
    InvalidInput,
    DestinationExists,
    Cancelled,
    Timeout,
    Locked,
    Authentication,
    Git,
    Io,
    OutputLimit,
    NetworkDisabled,
    UntrustedConfiguration,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError {
    pub kind: ErrorKind,
    pub message: String,
}
impl GitError {
    pub fn new(kind: ErrorKind, message: &str) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}
impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for GitError {}
pub type Result<T> = std::result::Result<T, GitError>;
fn io_error(_: std::io::Error) -> GitError {
    GitError::new(
        ErrorKind::Io,
        "Unable to access the selected path. Check permissions and try again.",
    )
}

#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
#[derive(Clone)]
pub struct GitRunner {
    configuration: Arc<RwLock<runtime::RuntimeConfiguration>>,
    pub timeout: Duration,
    https_authorization: Option<Arc<https_auth::Authorization>>,
    ref_transaction_input: Option<Arc<Vec<u8>>>,
    ref_transaction_guard: Option<Arc<dyn Fn() -> Result<()> + Send + Sync>>,
    tag_object_input: Option<Arc<Vec<u8>>>,
    blob_input: Option<Arc<Vec<u8>>>,
    index_file: Option<PathBuf>,
    local_inspection: bool,
}
impl Default for GitRunner {
    fn default() -> Self {
        Self {
            configuration: Arc::new(RwLock::new(runtime::RuntimeConfiguration::default())),
            timeout: Duration::from_secs(120),
            https_authorization: None,
            ref_transaction_input: None,
            ref_transaction_guard: None,
            tag_object_input: None,
            blob_input: None,
            index_file: None,
            local_inspection: false,
        }
    }
}
const MAX_OUTPUT: usize = 16 * 1024 * 1024;
fn drain(
    mut pipe: impl Read,
    progress: Option<ProgressCallback>,
    mut prepared: Option<std::sync::mpsc::Sender<()>>,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut decoder = progress::ProgressDecoder::default();
    let mut output = Vec::new();
    let mut chunk = [0; 8192];
    let mut exceeded = false;
    loop {
        let n = pipe.read(&mut chunk)?;
        if n == 0 {
            if let Some(callback) = &progress {
                decoder.finish(|p| callback(p));
            }
            break;
        }
        if let Some(callback) = &progress {
            decoder.feed(&chunk[..n], |p| callback(p));
        }
        if output.len() + n <= MAX_OUTPUT {
            output.extend_from_slice(&chunk[..n]);
            if output == b"start: ok\nprepare: ok\n" {
                if let Some(sender) = prepared.take() {
                    let _ = sender.send(());
                }
            }
        } else {
            exceeded = true;
        }
    }
    Ok((output, exceeded))
}
fn stop_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}
impl GitRunner {
    pub fn version(&self) -> Result<String> {
        let raw = self.run(None, ["--version"], &Cancellation::default())?;
        Ok(String::from_utf8_lossy(&raw).trim().into())
    }
    pub fn detected_version(&self) -> Result<GitVersion> {
        GitVersion::parse(&self.version()?)
    }
    pub fn ensure_compatible(&self) -> Result<()> {
        self.detected_version()?.require_supported()
    }
    // This is a Rust-only API. IPC exposes specific operations, never this method.
    pub fn run<I, S>(&self, cwd: Option<&Path>, args: I, cancel: &Cancellation) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_with_progress(cwd, args, cancel, None)
    }
    pub fn run_with_progress<I, S>(
        &self,
        cwd: Option<&Path>,
        args: I,
        cancel: &Cancellation,
        progress: Option<ProgressCallback>,
    ) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_internal(cwd, args, cancel, progress, false, None)
    }
    // No-index differences and quiet existence probes accept Git's documented exit code 1.
    fn run_internal<I, S>(
        &self,
        cwd: Option<&Path>,
        args: I,
        cancel: &Cancellation,
        progress: Option<ProgressCallback>,
        accept_difference: bool,
        author_date: Option<&str>,
    ) -> Result<Vec<u8>>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        if cancel.is_cancelled() {
            return Err(GitError::new(
                ErrorKind::Cancelled,
                "Operation cancelled. Refresh repository state before retrying.",
            ));
        }
        let args: Vec<OsString> = args
            .into_iter()
            .map(|arg| arg.as_ref().to_owned())
            .collect();
        let configuration = self.configuration()?;
        configuration.network.check_arguments(&args)?;
        let mut cmd = Command::new(&configuration.executable);
        cmd.args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "submodule.recurse=false",
            "-c",
            "http.sslVerify=true",
            "-c",
            "http.proxySSLVerify=true",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
        ]);
        cmd.args(configuration.network.overrides(&args));
        if !configuration.network.bypass.is_empty() {
            let bypass = configuration.network.bypass.join(",");
            cmd.env("no_proxy", &bypass).env("NO_PROXY", bypass);
        }
        if let Some(path) = cwd {
            cmd.arg("-C").arg(path);
        }
        // Inherited Git environment must not redirect reads/writes to another repository.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                cmd.env_remove(key);
            }
        }
        if self.local_inspection {
            cmd.env("GIT_NO_LAZY_FETCH", "1")
                .env("GIT_ALLOW_PROTOCOL", "");
        }
        // Only reviewed commit creation supplies a date read from the original commit.
        if let Some(date) = author_date {
            if !(20..=35).contains(&date.len())
                || !date
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || b"-+T:Z".contains(&byte))
            {
                return Err(GitError::new(
                    ErrorKind::InvalidInput,
                    "The original author date is unsupported.",
                ));
            }
            cmd.env("GIT_AUTHOR_DATE", date);
        }
        if let Some(auth) = &self.https_authorization {
            auth.apply(&mut cmd, &args)?;
        }
        if let Some(path) = &self.index_file {
            cmd.env("GIT_INDEX_FILE", path);
        }
        let input =
            if args.iter().any(|a| a == "hash-object") && args.iter().any(|a| a == "--stdin") {
                self.blob_input.clone()
            } else if args.iter().any(|a| a == "update-ref") {
                self.ref_transaction_input.clone()
            } else if args.iter().any(|a| a == "mktag") {
                self.tag_object_input.clone()
            } else {
                None
            };
        if self.ref_transaction_guard.is_some()
            && args.iter().any(|a| a == "update-ref")
            && input.as_ref().is_none_or(|bytes| {
                !bytes.starts_with(b"start\0")
                    || !bytes.ends_with(b"prepare\0")
                    || bytes.split(|b| *b == 0).any(|token| token == b"commit")
            })
        {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Guarded reference updates require a prepared transaction without an early commit.",
            ));
        }
        cmd.args(&args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS", "")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env(
                "GIT_SSH_COMMAND",
                "ssh -o StrictHostKeyChecking=yes -o BatchMode=yes",
            )
            .env("LC_ALL", "C")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|_| {
            GitError::new(
                ErrorKind::Unavailable,
                "Git could not start. Install Git and ensure it is on PATH.",
            )
        })?;
        let guard = if args.iter().any(|a| a == "update-ref") {
            self.ref_transaction_guard.clone()
        } else {
            None
        };
        let (prepared_tx, prepared_rx) = std::sync::mpsc::channel();
        let notify = guard.as_ref().map(|_| prepared_tx);
        let timeout = self.timeout;
        let writer = input.map(|input| {
            let mut pipe = child.stdin.take().expect("piped transaction input");
            thread::spawn(move || -> Result<()> {
                use std::io::Write;
                pipe.write_all(&input).map_err(io_error)?;
                if let Some(guard) = guard {
                    pipe.flush().map_err(io_error)?;
                    prepared_rx.recv_timeout(timeout).map_err(|_| GitError::new(ErrorKind::Git, "Git did not prepare the reference transaction. Refresh before retrying."))?;
                    if let Err(error) = guard() {
                        let _ = pipe.write_all(b"abort\0");
                        return Err(error);
                    }
                    pipe.write_all(b"commit\0").map_err(io_error)?;
                }
                Ok(())
            })
        });
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let out = thread::spawn(move || drain(stdout, None, notify));
        let err = thread::spawn(move || drain(stderr, progress, None));
        let started = Instant::now();
        let result = loop {
            if cancel.is_cancelled() || started.elapsed() > self.timeout {
                stop_tree(&mut child);
                break Err(GitError::new(if cancel.is_cancelled() { ErrorKind::Cancelled } else { ErrorKind::Timeout }, "Operation interrupted. Refresh state; an incomplete clone may remain at the destination."));
            }
            match child.try_wait() {
                Ok(Some(status)) if out.is_finished() && err.is_finished() => break Ok(status),
                Ok(Some(_)) => thread::sleep(Duration::from_millis(15)),
                Ok(None) => thread::sleep(Duration::from_millis(15)),
                Err(e) => {
                    stop_tree(&mut child);
                    break Err(io_error(e));
                }
            }
        };
        let (stdout, limit_out) = out
            .join()
            .map_err(|_| GitError::new(ErrorKind::Io, "Git output reader failed."))?
            .map_err(io_error)?;
        let (stderr, limit_err) = err
            .join()
            .map_err(|_| GitError::new(ErrorKind::Io, "Git error reader failed."))?
            .map_err(io_error)?;
        let input_result = writer
            .map(|writer| {
                writer
                    .join()
                    .map_err(|_| GitError::new(ErrorKind::Io, "Git transaction writer failed."))
                    .and_then(std::convert::identity)
            })
            .transpose();
        let status = result?;
        if status.success() {
            input_result?;
        }
        if limit_out || limit_err {
            return Err(GitError::new(
                ErrorKind::OutputLimit,
                "Git output exceeded the safety limit. Narrow the operation.",
            ));
        }
        if !status.success() && !(accept_difference && status.code() == Some(1)) {
            return Err(classify(&stderr));
        }
        Ok(stdout)
    }
}
fn classify(stderr: &[u8]) -> GitError {
    let text = String::from_utf8_lossy(stderr);
    let (kind, message) = if text.contains("not a git repository") {
        (ErrorKind::NotRepository, "This folder is not a Git repository. Select its working directory or initialize a new destination.")
    } else if text.contains("index.lock") || text.contains("another git process") {
        (ErrorKind::Locked, "Another Git process holds a lock. Wait for it to finish; GitDesk will not remove lock files.")
    } else if text.contains("would be overwritten") || text.contains("would be lost") {
        (ErrorKind::Git, "Git refused to switch because local files would be overwritten. Commit or stash your changes using trusted Git tools, then retry. No force option was used.")
    } else if text.contains("already checked out") || text.contains("already used by worktree") {
        (
            ErrorKind::Git,
            "This branch is in use by another worktree. Open that worktree instead.",
        )
    } else if text.contains("Authentication failed")
        || text.contains("Permission denied")
        || text.contains("Host key verification")
        || text.contains("could not read Username")
    {
        (ErrorKind::Authentication, "Authentication or host verification failed. Configure your system Git credentials or known hosts, then retry.")
    } else {
        (ErrorKind::Git, "Git refused the operation. Verify the path, repository permissions, and configuration using your system Git.")
    };
    // Deliberately do not send raw stderr (URLs, credentials, file contents) to logs or IPC.
    GitError::new(kind, message)
}
#[derive(Debug, Clone)]
pub struct Repository {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub bare: bool,
}
fn path_output(raw: Vec<u8>) -> Result<PathBuf> {
    let bytes = raw.strip_suffix(b"\n").unwrap_or(&raw);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(OsString::from_vec(bytes.to_vec())))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(bytes.to_vec())
            .map(PathBuf::from)
            .map_err(|_| {
                GitError::new(
                    ErrorKind::InvalidInput,
                    "Git returned an unsupported path encoding.",
                )
            })
    }
}
impl Repository {
    pub fn open(runner: &GitRunner, path: &Path) -> Result<Self> {
        let runner = runner.frozen()?;
        runner.ensure_compatible()?;
        let path = path.canonicalize().map_err(io_error)?;
        let cancel = Cancellation::default();
        let bare =
            runner.run(Some(&path), ["rev-parse", "--is-bare-repository"], &cancel)? == b"true\n";
        let root = if bare {
            path.clone()
        } else {
            path_output(runner.run(Some(&path), ["rev-parse", "--show-toplevel"], &cancel)?)?
        };
        let git_dir = path_output(runner.run(
            Some(&path),
            ["rev-parse", "--path-format=absolute", "--git-dir"],
            &cancel,
        )?)?;
        let common_dir = path_output(runner.run(
            Some(&path),
            ["rev-parse", "--path-format=absolute", "--git-common-dir"],
            &cancel,
        )?)?;
        Ok(Self {
            root,
            git_dir,
            common_dir,
            bare,
        })
    }
    fn disabled_filter_args(&self, runner: &GitRunner) -> Result<Vec<OsString>> {
        let names = runner.run(
            Some(&self.root),
            ["config", "--null", "--name-only", "--list"],
            &Cancellation::default(),
        )?;
        let mut args: Vec<OsString> = vec![];
        for key in names.split(|byte| *byte == 0).filter(|key| !key.is_empty()) {
            let lower = key.to_ascii_lowercase();
            if !lower.starts_with(b"filter.")
                || ![b".clean".as_slice(), b".smudge", b".process", b".required"]
                    .iter()
                    .any(|suffix| lower.ends_with(suffix))
            {
                continue;
            }
            if key.contains(&b'=') {
                return Err(GitError::new(ErrorKind::UntrustedConfiguration,"Safe inspection cannot neutralize this repository's unusual filter name. Review its Git configuration using trusted system tools."));
            }
            #[cfg(unix)]
            let mut value = {
                use std::os::unix::ffi::OsStringExt;
                OsString::from_vec(key.to_vec())
            };
            #[cfg(not(unix))]
            let mut value = OsString::from(std::str::from_utf8(key).map_err(|_| {
                GitError::new(
                    ErrorKind::UntrustedConfiguration,
                    "Repository filter names have unsupported encoding.",
                )
            })?);
            value.push(if lower.ends_with(b".required") {
                "=false"
            } else {
                "="
            });
            args.push(OsString::from("-c"));
            args.push(value);
        }
        Ok(args)
    }

    pub fn operation_states(&self) -> Result<Vec<String>> {
        let mut states = Vec::new();
        for (marker, label, directory) in [
            ("MERGE_HEAD", "merge", false),
            ("CHERRY_PICK_HEAD", "cherry_pick", false),
            ("REVERT_HEAD", "revert", false),
            ("rebase-merge", "rebase", true),
            ("rebase-apply", "rebase_or_am", true),
            ("sequencer", "sequencer", true),
        ] {
            match std::fs::symlink_metadata(self.git_dir.join(marker)) {
                Ok(meta) => states.push(
                    if meta.file_type().is_symlink()
                        || (directory && !meta.is_dir())
                        || (!directory && !meta.is_file())
                    {
                        "unknown"
                    } else {
                        label
                    }
                    .to_owned(),
                ),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(io_error(error)),
            }
        }
        if let Some(index) = states.iter().position(|state| state == "rebase_or_am") {
            let mut kinds = Vec::new();
            for (marker, label) in [("rebasing", "rebase"), ("applying", "am")] {
                match std::fs::symlink_metadata(self.git_dir.join("rebase-apply").join(marker)) {
                    Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                        kinds.push(label)
                    }
                    Ok(_) => kinds.push("unknown"),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(io_error(error)),
                }
            }
            states[index] = match kinds.as_slice() {
                [kind] => (*kind).into(),
                [] => "rebase_or_am".into(),
                _ => "unknown".into(),
            };
        }
        if states
            .iter()
            .any(|state| state == "cherry_pick" || state == "revert")
        {
            states.retain(|state| state != "sequencer");
        }
        states.sort();
        states.dedup();
        Ok(states)
    }
    pub fn snapshot(&self, runner: &GitRunner) -> Result<Snapshot> {
        let runner = runner.frozen()?;
        if self.bare {
            let (references, refs_error) = match self.references(&runner) {
                Ok(refs) => (refs, None),
                Err(error) => (vec![], Some(error)),
            };
            return Ok(Snapshot {
                branch: "Bare repository".into(),
                head: None,
                files: vec![],
                bare: true,
                filters_disabled: false,
                operations: vec![],
                references,
                refs_error,
            });
        }
        let mut args = self.disabled_filter_args(&runner)?;
        let filters_disabled = !args.is_empty();
        args.extend(
            [
                "status",
                "--porcelain=v2",
                "--branch",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=all",
            ]
            .map(OsString::from),
        );
        let raw = runner.run(Some(&self.root), args, &Cancellation::default())?;
        let mut snapshot = parse_status(&raw)?;
        snapshot.filters_disabled = filters_disabled;
        snapshot.operations = self.operation_states()?;
        match self.references(&runner) {
            Ok(mut refs) => {
                if snapshot.head.is_none() && snapshot.branch != "(detached)" {
                    let raw = runner.run(
                        Some(&self.root),
                        ["symbolic-ref", "--quiet", "HEAD"],
                        &Cancellation::default(),
                    )?;
                    let name = raw.strip_suffix(b"\n").unwrap_or(&raw).to_vec();
                    if name.starts_with(b"refs/heads/") && !refs.iter().any(|r| r.name == name) {
                        if refs.len() >= refs::MAX_REFERENCES {
                            snapshot.refs_error = Some(refs::limit());
                        } else {
                            refs.insert(
                                0,
                                refs::Reference {
                                    name,
                                    oid: None,
                                    object_type: "commit".into(),
                                    target_oid: None,
                                    symbolic_target: None,
                                    upstream: None,
                                    kind: refs::RefKind::Local,
                                    current: true,
                                    checked_out: true,
                                },
                            );
                        }
                    }
                }
                if snapshot.refs_error.is_none() {
                    snapshot.references = refs;
                }
            }
            Err(error) => snapshot.refs_error = Some(error),
        }
        Ok(snapshot)
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: Vec<u8>,
    pub original_path: Option<Vec<u8>>,
    pub index: char,
    pub worktree: char,
    pub conflicted: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub branch: String,
    pub head: Option<String>,
    pub files: Vec<FileStatus>,
    pub bare: bool,
    pub filters_disabled: bool,
    pub operations: Vec<String>,
    pub references: Vec<refs::Reference>,
    pub refs_error: Option<GitError>,
}
pub fn parse_status(raw: &[u8]) -> Result<Snapshot> {
    let mut snapshot = Snapshot {
        branch: "(unborn)".into(),
        head: None,
        files: vec![],
        bare: false,
        filters_disabled: false,
        operations: vec![],
        references: vec![],
        refs_error: None,
    };
    let mut records = raw.split(|b| *b == 0).filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        if let Some(branch) = record.strip_prefix(b"# branch.head ") {
            snapshot.branch = String::from_utf8_lossy(branch).into();
            continue;
        }
        if let Some(oid) = record.strip_prefix(b"# branch.oid ") {
            if oid != b"(initial)" {
                snapshot.head = Some(String::from_utf8_lossy(oid).into());
            }
            continue;
        }
        if record[0] == b'#' || record[0] == b'!' {
            continue;
        }
        if let Some(path) = record.strip_prefix(b"? ") {
            snapshot.files.push(FileStatus {
                path: path.to_vec(),
                original_path: None,
                index: '?',
                worktree: '?',
                conflicted: false,
            });
            continue;
        }
        let fields = match record[0] {
            b'1' => 9,
            b'2' => 10,
            b'u' => 11,
            _ => {
                return Err(GitError::new(
                    ErrorKind::Git,
                    "Unsupported Git status record.",
                ))
            }
        };
        let parts: Vec<_> = record.splitn(fields, |b| *b == b' ').collect();
        if parts.len() != fields || parts[1].len() != 2 {
            return Err(GitError::new(
                ErrorKind::Git,
                "Malformed Git status record.",
            ));
        }
        let original_path = if record[0] == b'2' {
            Some(
                records
                    .next()
                    .ok_or_else(|| GitError::new(ErrorKind::Git, "Missing rename source."))?
                    .to_vec(),
            )
        } else {
            None
        };
        snapshot.files.push(FileStatus {
            path: parts[fields - 1].to_vec(),
            original_path,
            index: parts[1][0] as char,
            worktree: parts[1][1] as char,
            conflicted: record[0] == b'u',
        });
    }
    Ok(snapshot)
}
fn reserve_destination(path: &Path) -> Result<()> {
    // Atomic reservation: never reinitialize or clone over an existing directory.
    fs::create_dir(path).map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { GitError::new(ErrorKind::DestinationExists, "Destination already exists. Choose a new directory; existing files will not be changed.") } else { io_error(e) })
}
pub fn init(
    runner: &GitRunner,
    path: &Path,
    branch: &str,
    readme: bool,
    gitignore: bool,
) -> Result<Repository> {
    let runner = runner.frozen()?;
    if branch.starts_with('-') || branch.is_empty() {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            "Enter a valid initial branch name.",
        ));
    }
    runner.run(
        None,
        ["check-ref-format", "--branch", branch],
        &Cancellation::default(),
    )?;
    runner.ensure_compatible()?;
    reserve_destination(path)?;
    runner.run(
        Some(path),
        ["init", "--initial-branch", branch],
        &Cancellation::default(),
    )?;
    if readme {
        fs::write(path.join("README.md"), "# New project\n").map_err(io_error)?;
    }
    if gitignore {
        fs::write(path.join(".gitignore"), ".DS_Store\nThumbs.db\n").map_err(io_error)?;
    }
    Repository::open(&runner, path)
}
pub fn validate_clone_source(source: &str) -> Result<()> {
    if source.is_empty()
        || source.starts_with('-')
        || source.contains(['\n', '\r', '\0'])
        || source.starts_with("ext:")
    {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            "Enter a local repository path, HTTPS URL, or SSH URL.",
        ));
    }
    if let Some((scheme, rest)) = source.split_once("://") {
        if !["https", "ssh", "file"].contains(&scheme)
            || (scheme == "https" && rest.split('/').next().unwrap_or("").contains('@'))
            || (scheme == "ssh"
                && rest
                    .split('/')
                    .next()
                    .unwrap_or("")
                    .split_once('@')
                    .is_some_and(|(user, _)| user.contains(':')))
        {
            return Err(GitError::new(ErrorKind::InvalidInput, "Use verified HTTPS or SSH without embedded passwords. Local file URLs are also supported."));
        }
    } else if source.contains(':') && !source.contains('@') && !Path::new(source).is_absolute() {
        return Err(GitError::new(
            ErrorKind::InvalidInput,
            "Unsupported clone transport. Use an absolute local path, HTTPS or SSH.",
        ));
    }
    Ok(())
}
pub fn clone_repository(
    runner: &GitRunner,
    source: &str,
    path: &Path,
    cancel: &Cancellation,
) -> Result<Repository> {
    clone_repository_with_progress(runner, source, path, cancel, None)
}
pub fn clone_repository_with_progress(
    runner: &GitRunner,
    source: &str,
    path: &Path,
    cancel: &Cancellation,
    progress: Option<ProgressCallback>,
) -> Result<Repository> {
    let runner = runner.frozen()?;
    runner
        .configuration()?
        .network
        .check_arguments(&[OsString::from("clone")])?;
    if cancel.is_cancelled() {
        return Err(GitError::new(
            ErrorKind::Cancelled,
            "Clone cancelled before creating the destination.",
        ));
    }
    validate_clone_source(source)?;
    runner.ensure_compatible()?;
    let resolved = runner.run(None, ["ls-remote", "--get-url", source], cancel)?;
    let resolved = std::str::from_utf8(&resolved)
        .map_err(|_| {
            GitError::new(
                ErrorKind::InvalidInput,
                "Clone source URL has unsupported encoding.",
            )
        })?
        .trim_end_matches('\n');
    validate_clone_source(resolved)?;
    let mut clone_args = runner
        .configuration()?
        .network
        .overrides(&[OsString::from(resolved)]);
    clone_args.extend(
        [
            OsStr::new("clone"),
            OsStr::new("--no-checkout"),
            OsStr::new("--progress"),
            OsStr::new("--no-local"),
            OsStr::new("--"),
            OsStr::new(source),
            path.as_os_str(),
        ]
        .map(OsStr::to_owned),
    );
    reserve_destination(path)?;
    // Do not run checkout filters from a newly downloaded, untrusted repository.
    runner.run_with_progress(None, clone_args, cancel, progress)?;
    Repository::open(&runner, path)
}
