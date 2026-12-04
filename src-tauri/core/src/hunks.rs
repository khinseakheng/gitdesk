//! Whole-hunk and selected-line index changes, bound to an exact source patch and index tree.
use crate::{
    Cancellation, ErrorKind, FileStatus, GitError, GitRunner, Repository, Result, Snapshot,
};
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkPlan {
    pub staged: bool,
    pub file: FileStatus,
    pub patch: String,
    source_patch: String,
    index_tree: Vec<u8>,
    head: Option<String>,
    branch: String,
    hunk_index: usize,
    selected_lines: Option<Vec<usize>>,
    root: PathBuf,
}
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
fn stale() -> GitError {
    invalid("The file or index changed after this hunk was reviewed. Refresh the diff and review it again.")
}

fn select_hunk(source: &str, wanted: usize) -> Result<String> {
    let mut first = None;
    let mut starts = Vec::new();
    let mut offset = 0;
    let mut regular_mode = false;
    let mut files = 0;
    for line in source.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            files += 1;
        }
        if line.starts_with("old mode ")
            || line.starts_with("new mode ")
            || line.starts_with("Binary files ")
            || line.starts_with("GIT binary patch")
        {
            return Err(invalid("Partial staging requires regular text files. Use whole-file staging for this change."));
        }
        if line.starts_with("new file mode ") || line.starts_with("deleted file mode ") {
            if !matches!(
                line.trim_end().rsplit_once(' ').map(|(_, mode)| mode),
                Some("100644" | "100755")
            ) {
                return Err(invalid("Partial staging requires a regular text file."));
            }
            regular_mode = true;
        }
        if line.starts_with("index ")
            && (line.trim_end().ends_with(" 100644") || line.trim_end().ends_with(" 100755"))
        {
            regular_mode = true;
        }
        if line.starts_with("@@ ") {
            first.get_or_insert(offset);
            starts.push(offset);
        }
        offset += line.len();
    }
    let header_end =
        first.ok_or_else(|| invalid("There is no supported text hunk in this file."))?;
    if files != 1 || !regular_mode {
        return Err(invalid("Partial staging requires regular text files."));
    }
    let start = *starts.get(wanted).ok_or_else(|| {
        invalid("This hunk is outside the current diff. Refresh and select a hunk again.")
    })?;
    let end = starts.get(wanted + 1).copied().unwrap_or(source.len());
    Ok(format!("{}{}", &source[..header_end], &source[start..end]))
}

fn selected_patch(whole_hunk: &str, staged: bool, selection: &[usize]) -> Result<String> {
    if selection.is_empty() || selection.len() > 5_000 {
        return Err(invalid(
            "Select at least one changed line within a single hunk.",
        ));
    }
    let mut selected = selection.to_vec();
    selected.sort_unstable();
    if selected.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid(
            "Changed-line selections must not contain duplicate lines.",
        ));
    }
    let lines: Vec<_> = whole_hunk.split_inclusive('\n').collect();
    let header_index = lines
        .iter()
        .position(|line| line.starts_with("@@ "))
        .ok_or_else(|| invalid("There is no text hunk to select lines from."))?;
    let header = lines[header_index];
    let fields: Vec<_> = header.split_whitespace().collect();
    if fields.len() < 4 || fields[0] != "@@" || fields[3] != "@@" {
        return Err(invalid("Unsupported Git hunk header."));
    }
    let range = |value: &str, prefix: char| -> Result<(usize, usize)> {
        let value = value
            .strip_prefix(prefix)
            .ok_or_else(|| invalid("Invalid Git hunk range."))?;
        let (start, count) = value.split_once(',').unwrap_or((value, "1"));
        Ok((
            start
                .parse()
                .map_err(|_| invalid("Invalid Git hunk range."))?,
            count
                .parse()
                .map_err(|_| invalid("Invalid Git hunk range."))?,
        ))
    };
    let (old_start, old_count) = range(fields[1], '-')?;
    let (new_start, new_count) = range(fields[2], '+')?;
    let mut changed = 0;
    let mut old_actual = 0;
    let mut new_actual = 0;
    let mut old_result = 0;
    let mut new_result = 0;
    let mut result = String::new();
    // Git's EOF marker describes the preceding data line, not a separate line.
    // Attach it before transforming so omitted lines also omit their metadata.
    let mut data: Vec<(&str, bool)> = Vec::new();
    for line in &lines[header_index + 1..] {
        if line.trim_end_matches(['\r', '\n']) == "\\ No newline at end of file" {
            let previous = data
                .last_mut()
                .ok_or_else(|| invalid("Orphan Git end-of-file marker."))?;
            if previous.1 {
                return Err(invalid("Duplicate Git end-of-file marker."));
            }
            previous.1 = true;
        } else {
            data.push((line, false));
        }
    }
    let mut old_ended = false;
    let mut new_ended = false;
    for (line, unterminated) in data {
        let kind = line
            .as_bytes()
            .first()
            .copied()
            .ok_or_else(|| invalid("Invalid Git hunk line."))?;
        let emitted = match kind {
            b' ' => {
                old_actual += 1;
                new_actual += 1;
                Some(b' ')
            }
            b'-' | b'+' => {
                let chosen = selected.binary_search(&changed).is_ok();
                changed += 1;
                if kind == b'-' {
                    old_actual += 1;
                } else {
                    new_actual += 1;
                }
                if chosen {
                    Some(kind)
                } else if (!staged && kind == b'-') || (staged && kind == b'+') {
                    Some(b' ')
                } else {
                    None
                }
            }
            _ => return Err(invalid(
                "This hunk contains unsupported patch metadata. Use whole-hunk staging instead.",
            )),
        };
        if let Some(kind) = emitted {
            let old = kind != b'+';
            let new = kind != b'-';
            if (old && old_ended) || (new && new_ended) {
                return Err(invalid("Selected lines would place text after an unterminated line. Select the related EOF changes together or use the whole hunk."));
            }
            old_result += usize::from(old);
            new_result += usize::from(new);
            result.push(char::from(kind));
            result.push_str(&line[1..]);
            if unterminated {
                result.push_str("\\ No newline at end of file\n");
                old_ended |= old;
                new_ended |= new;
            }
        }
    }
    if old_actual != old_count || new_actual != new_count {
        return Err(invalid("Git hunk counts do not match its contents."));
    }
    if selected.last().is_some_and(|line| *line >= changed) {
        return Err(invalid(
            "A selected line is outside the current hunk. Refresh and select lines again.",
        ));
    }
    // Stage against the old/index positions. Reverse-unstage against the new/index
    // positions. Earlier unselected hunks must not shift the selected patch's baseline.
    let (base_start, base_count) = if staged {
        (new_start, new_count)
    } else {
        (old_start, old_count)
    };
    let before = if base_count == 0 {
        base_start
    } else {
        base_start
            .checked_sub(1)
            .ok_or_else(|| invalid("Invalid Git hunk start."))?
    };
    let start = |count| {
        before
            .checked_add(usize::from(count > 0))
            .ok_or_else(|| invalid("Git hunk position exceeds the supported range."))
    };
    let selected_header = format!(
        "@@ -{},{} +{},{} @@\n",
        start(old_result)?,
        old_result,
        start(new_result)?,
        new_result
    );
    let mut prefix = lines[..header_index].concat();
    let addition = prefix
        .lines()
        .find_map(|line| line.strip_prefix("new file mode "));
    let deletion = prefix
        .lines()
        .find_map(|line| line.strip_prefix("deleted file mode "));
    if (addition.is_some() && old_result > 0) || (deletion.is_some() && new_result > 0) {
        let mode = addition.or(deletion).unwrap().to_owned();
        let path = prefix
            .lines()
            .find_map(|line| {
                if addition.is_some() {
                    line.strip_prefix("+++ ")
                } else {
                    line.strip_prefix("--- ")
                }
            })
            .ok_or_else(|| invalid("Missing patch path."))?
            .to_owned();
        let replacement = if addition.is_some() {
            path.replacen("b/", "a/", 1)
        } else {
            path.replacen("a/", "b/", 1)
        };
        prefix = prefix
            .lines()
            .filter_map(|line| {
                if line.starts_with("new file mode ") || line.starts_with("deleted file mode ") {
                    None
                } else if line.starts_with("index ") {
                    Some(format!("{line} {mode}\n"))
                } else if line == "--- /dev/null" {
                    Some(format!("--- {replacement}\n"))
                } else if line == "+++ /dev/null" {
                    Some(format!("+++ {replacement}\n"))
                } else {
                    Some(format!("{line}\n"))
                }
            })
            .collect();
    }
    Ok(format!("{}{}{}", prefix, selected_header, result))
}

impl Repository {
    fn hunk_source(&self, runner: &GitRunner, file: &FileStatus, staged: bool) -> Result<String> {
        let untracked = !staged && file.index == '?' && file.worktree == '?';
        if self.bare
            || file.conflicted
            || (file.original_path.is_some() && file.index != 'R')
            || !(untracked
                || matches!(
                    if staged { file.index } else { file.worktree },
                    'M' | 'A' | 'D' | 'R'
                ))
        {
            return Err(invalid("Partial staging supports regular text additions, modifications and deletions only. Use whole-file staging for other changes."));
        }
        if !self.disabled_filter_args(runner)?.is_empty() {
            return Err(GitError::new(ErrorKind::UntrustedConfiguration, "Hunk staging with configured content filters is not supported yet. Use trusted system Git to preserve filter behavior."));
        }
        if untracked {
            // Reuse the preview path-containment and individual-file checks.
            self.working_patch(runner, file, false)?;
        }
        let mut args: Vec<OsString> = [
            "--literal-pathspecs",
            "--no-replace-objects",
            "-c",
            "core.quotePath=true",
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
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--output-indicator-new=+",
            "--output-indicator-old=-",
            "--output-indicator-context= ",
        ]
        .map(Into::into)
        .into();
        if staged && file.index == 'R' {
            args.retain(|arg| arg != "--no-renames");
            args.push("--find-renames".into());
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
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            args.push(std::ffi::OsStr::from_bytes(&file.path).into());
        }
        #[cfg(not(unix))]
        args.push(
            std::str::from_utf8(&file.path)
                .map_err(|_| invalid("This path encoding is unsupported."))?
                .into(),
        );
        if staged && file.index == 'R' {
            let old = file
                .original_path
                .as_ref()
                .ok_or_else(|| invalid("Missing original rename path."))?;
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStrExt;
                args.push(std::ffi::OsStr::from_bytes(old).into());
            }
            #[cfg(not(unix))]
            args.push(
                std::str::from_utf8(old)
                    .map_err(|_| invalid("Unsupported path encoding."))?
                    .into(),
            );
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
        if raw.len() > 512 * 1024
            || raw.iter().filter(|byte| **byte == b'\n').take(5001).count() > 5000
        {
            return Err(GitError::new(
                ErrorKind::OutputLimit,
                "This patch exceeds the hunk preview limit (512 KiB or 5,000 lines).",
            ));
        }
        String::from_utf8(raw).map_err(|_| {
            invalid("Hunk staging requires UTF-8 text. Use whole-file staging for other encodings.")
        })
    }

    pub fn prepare_hunk(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        file_index: usize,
        staged: bool,
        hunk_index: usize,
    ) -> Result<HunkPlan> {
        self.prepare_selection(runner, expected, file_index, staged, hunk_index, None)
    }

    pub fn prepare_lines(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        file_index: usize,
        staged: bool,
        hunk_index: usize,
        selected_lines: &[usize],
    ) -> Result<HunkPlan> {
        self.prepare_selection(
            runner,
            expected,
            file_index,
            staged,
            hunk_index,
            Some(selected_lines),
        )
    }

    fn prepare_selection(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        file_index: usize,
        staged: bool,
        hunk_index: usize,
        selected_lines: Option<&[usize]>,
    ) -> Result<HunkPlan> {
        let runner = runner.frozen()?;
        let fresh = self.snapshot(&runner)?;
        if &fresh != expected {
            return Err(stale());
        }
        if fresh.files.iter().any(|file| file.conflicted) {
            return Err(invalid(
                "Resolve conflicts before staging individual hunks.",
            ));
        }
        let file = fresh.files.get(file_index).ok_or_else(stale)?.clone();
        let source_patch = self.hunk_source(&runner, &file, staged)?;
        let whole_hunk = select_hunk(&source_patch, hunk_index)?;
        let patch = match selected_lines {
            Some(lines) => selected_patch(&whole_hunk, staged, lines)?,
            None => whole_hunk,
        };
        let selected_lines = selected_lines.map(|lines| {
            let mut sorted = lines.to_vec();
            sorted.sort_unstable();
            sorted
        });
        let index_tree = runner.run(Some(&self.root), ["write-tree"], &Cancellation::default())?;
        Ok(HunkPlan {
            staged,
            file,
            patch,
            source_patch,
            index_tree,
            head: fresh.head,
            branch: fresh.branch,
            hunk_index,
            selected_lines,
            root: self.root.clone(),
        })
    }

    pub fn apply_hunk(&self, runner: &GitRunner, plan: &HunkPlan) -> Result<()> {
        let runner = runner.frozen()?;
        let snapshot = self.snapshot(&runner)?;
        let index = snapshot
            .files
            .iter()
            .position(|file| file.path == plan.file.path)
            .ok_or_else(stale)?;
        let fresh = self.prepare_selection(
            &runner,
            &snapshot,
            index,
            plan.staged,
            plan.hunk_index,
            plan.selected_lines.as_deref(),
        )?;
        if &fresh != plan {
            return Err(stale());
        }
        let temp = TempPatch::create(plan.patch.as_bytes())?;
        let run = |check: bool| -> Result<()> {
            let mut args: Vec<OsString> = [
                "--no-replace-objects",
                "-c",
                "apply.ignoreWhitespace=false",
                "apply",
                "--cached",
                "--whitespace=nowarn",
            ]
            .map(Into::into)
            .into();
            if plan.staged {
                args.push("--reverse".into());
            }
            if check {
                args.push("--check".into());
            }
            args.push("--".into());
            args.push(temp.path.as_os_str().into());
            runner.run(Some(&self.root), args, &Cancellation::default())?;
            Ok(())
        };
        run(true)?;
        run(false)
    }
}

static NEXT_PATCH: AtomicU64 = AtomicU64::new(0);
struct TempPatch {
    directory: PathBuf,
    path: PathBuf,
}
impl TempPatch {
    fn create(contents: &[u8]) -> Result<Self> {
        for _ in 0..32 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| invalid("The system clock is unavailable."))?
                .as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "gitdesk-hunk-{}-{nanos}-{}",
                std::process::id(),
                NEXT_PATCH.fetch_add(1, Ordering::Relaxed)
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&directory) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(crate::io_error(error)),
            }
            let temp = Self {
                path: directory.join("patch"),
                directory,
            };
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp.path).map_err(crate::io_error)?;
            file.write_all(contents).map_err(crate::io_error)?;
            file.flush().map_err(crate::io_error)?;
            return Ok(temp);
        }
        Err(invalid(
            "Could not reserve a private hunk patch file. Retry the operation.",
        ))
    }
}
impl Drop for TempPatch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.directory);
    }
}
