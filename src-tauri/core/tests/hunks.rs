use gitdesk_core::{GitRunner, Repository, Snapshot};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "gitdesk hunk fixture 日本 {}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let fixture = Self(path);
        fixture.git(&["init", "-b", "main"]);
        fixture.git(&["config", "user.name", "Fixture"]);
        fixture.git(&["config", "user.email", "fixture@example.com"]);
        fixture.git(&["config", "core.autocrlf", "false"]);
        fixture
    }
    fn git(&self, args: &[&str]) -> String {
        let result = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout)
            .trim_end()
            .to_owned()
    }
    fn setup(&self, path: &str) -> (GitRunner, Repository, String) {
        let base = content(false, false, "\n");
        fs::write(self.0.join(path), &base).unwrap();
        fs::write(self.0.join("neighbor"), "neighbor base\n").unwrap();
        self.git(&["add", "."]);
        self.git(&["commit", "-m", "base"]);
        let runner = GitRunner::default();
        let repo = Repository::open(&runner, &self.0).unwrap();
        (runner, repo, base)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn content(first: bool, second: bool, eol: &str) -> String {
    (1..=40)
        .map(|line| {
            format!(
                "{}{}",
                if line == 3 && first {
                    "first changed".to_owned()
                } else if line == 32 && second {
                    "second changed".to_owned()
                } else {
                    format!("line {line}")
                },
                eol
            )
        })
        .collect()
}
fn index(snapshot: &Snapshot, name: &[u8]) -> usize {
    snapshot
        .files
        .iter()
        .position(|file| file.path == name)
        .unwrap()
}

#[test]
fn stage_one_hunk_preserves_other_hunks_neighbor_index_and_working_files() {
    let fixture = Fixture::new();
    let name = "[file] with spaces";
    let (runner, repo, _) = fixture.setup(name);
    let edited = content(true, true, "\n");
    fs::write(fixture.0.join(name), &edited).unwrap();
    fs::write(fixture.0.join("neighbor"), "neighbor staged\n").unwrap();
    fixture.git(&["add", "--", "neighbor"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(
            &runner,
            &snapshot,
            index(&snapshot, name.as_bytes()),
            false,
            0,
        )
        .unwrap();
    assert_eq!(plan.patch.matches("@@ ").count(), 1);
    assert!(plan.patch.contains("+first changed"));
    assert!(!plan.patch.contains("second changed"));
    repo.apply_hunk(&runner, &plan).unwrap();
    assert_eq!(
        fixture.git(&["show", &format!(":{name}")]),
        content(true, false, "\n").trim_end()
    );
    assert_eq!(fixture.git(&["show", ":neighbor"]), "neighbor staged");
    assert_eq!(fs::read_to_string(fixture.0.join(name)).unwrap(), edited);
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    assert!(repo.apply_hunk(&runner, &plan).is_err());
}

#[test]
fn unstage_one_hunk_preserves_other_staged_hunks_and_all_working_edits() {
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("file");
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    fixture.git(&["add", "--", "file"]);
    let working = format!("{}extra worktree edit\n", content(true, true, "\n"));
    fs::write(fixture.0.join("file"), &working).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), true, 1)
        .unwrap();
    assert!(plan.patch.contains("+second changed"));
    repo.apply_hunk(&runner, &plan).unwrap();
    assert_eq!(
        fixture.git(&["show", ":file"]),
        content(true, false, "\n").trim_end()
    );
    assert_eq!(fs::read_to_string(fixture.0.join("file")).unwrap(), working);
}

#[test]
fn stale_same_status_content_and_unrelated_index_changes_refuse_before_mutation() {
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("file");
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &before, index(&before, b"file"), false, 0)
        .unwrap();
    let original_index = fixture.git(&["ls-files", "--stage"]);
    fs::write(
        fixture.0.join("file"),
        content(true, true, "\n").replace("first changed", "new external edit"),
    )
    .unwrap();
    assert_eq!(before, repo.snapshot(&runner).unwrap());
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(original_index, fixture.git(&["ls-files", "--stage"]));
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    fs::write(fixture.0.join("neighbor"), "externally staged\n").unwrap();
    fixture.git(&["add", "--", "neighbor"]);
    let changed_index = fixture.git(&["ls-files", "--stage"]);
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(changed_index, fixture.git(&["ls-files", "--stage"]));
    let snapshot = repo.snapshot(&runner).unwrap();
    let renewed = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 0)
        .unwrap();
    fixture.git(&["commit", "--allow-empty", "-m", "external HEAD move"]);
    assert!(repo.apply_hunk(&runner, &renewed).is_err());
    assert_eq!(changed_index, fixture.git(&["ls-files", "--stage"]));
}

#[test]
fn locked_and_tampered_hunks_preserve_index_and_existing_lock() {
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("file");
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 0)
        .unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    let mut tampered = plan.clone();
    tampered.patch.push_str("malicious replacement\n");
    assert!(repo.apply_hunk(&runner, &tampered).is_err());
    fs::write(repo.git_dir.join("index.lock"), "existing lock").unwrap();
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(
        fs::read(repo.git_dir.join("index.lock")).unwrap(),
        b"existing lock"
    );
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
}

#[test]
fn binary_invalid_utf8_rename_and_invalid_hunk_are_refused() {
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("file");
    fs::write(fixture.0.join("file"), b"binary\0data").unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 0)
        .is_err());
    fs::write(fixture.0.join("file"), b"invalid\xff\n").unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 0)
        .is_err());
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 10)
        .is_err());
    fixture.git(&["mv", "file", "renamed"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"renamed"), true, 0)
        .is_err());
}

#[test]
fn crlf_and_missing_final_newline_are_preserved_by_selected_hunk() {
    let fixture = Fixture::new();
    let base = content(false, false, "\r\n");
    fs::write(fixture.0.join("file"), &base).unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    let edited = content(true, true, "\r\n")
        .replace("second changed", "line 32")
        .replace("line 38", "second changed")
        .trim_end_matches("\r\n")
        .to_owned();
    fs::write(fixture.0.join("file"), &edited).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 1)
        .unwrap();
    assert!(plan.patch.contains("\\ No newline at end of file"));
    repo.apply_hunk(&runner, &plan).unwrap();
    let raw = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["show", ":file"])
        .output()
        .unwrap();
    assert!(raw.status.success());
    assert_eq!(
        raw.stdout,
        content(false, false, "\r\n")
            .replace("line 38", "second changed")
            .trim_end_matches("\r\n")
            .as_bytes()
    );
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
}

#[cfg(unix)]
#[test]
fn hunk_filter_and_mode_refusals_never_execute_repository_code() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("file");
    fs::write(fixture.0.join("file"), content(true, false, "\n")).unwrap();
    fixture.git(&["add", "--", "file"]);
    fs::write(fixture.0.join("file"), content(true, true, "\n")).unwrap();
    fs::write(fixture.0.join(".gitattributes"), "* filter=unsafe\n").unwrap();
    fixture.git(&["config", "filter.unsafe.clean", "touch FILTER_EXECUTED"]);
    fixture.git(&["config", "filter.unsafe.process", "touch FILTER_EXECUTED"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    for staged in [false, true] {
        assert!(repo
            .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), staged, 0)
            .is_err());
    }
    assert!(!fixture.0.join("FILTER_EXECUTED").exists());
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    fixture.git(&["config", "--unset", "filter.unsafe.clean"]);
    fixture.git(&["config", "--unset", "filter.unsafe.process"]);
    fixture.git(&["config", "core.filemode", "true"]);
    fs::set_permissions(fixture.0.join("file"), fs::Permissions::from_mode(0o755)).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), false, 0)
        .is_err());
}

#[cfg(unix)]
#[test]
fn hunk_stage_preserves_distinct_non_utf8_paths_with_quoted_patch_headers() {
    use std::os::unix::ffi::OsStringExt;
    let fixture = Fixture::new();
    let names = [b"raw-\xff".as_slice(), b"raw-\xfe".as_slice()];
    for name in names {
        fs::write(
            fixture.0.join(std::ffi::OsString::from_vec(name.to_vec())),
            content(false, false, "\n"),
        )
        .unwrap();
    }
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    for name in names {
        fs::write(
            fixture.0.join(std::ffi::OsString::from_vec(name.to_vec())),
            content(true, true, "\n"),
        )
        .unwrap();
    }
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, names[0]), false, 0)
        .unwrap();
    assert!(plan.patch.contains("\\377"));
    repo.apply_hunk(&runner, &plan).unwrap();
    for (i, name) in names.iter().enumerate() {
        let mut object = vec![b':'];
        object.extend_from_slice(name);
        let result = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .arg("show")
            .arg(std::ffi::OsString::from_vec(object))
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, content(i == 0, false, "\n").as_bytes());
    }
}

fn line_fixture(eol: &str, staged: bool) -> (Fixture, GitRunner, Repository, String, String) {
    let fixture = Fixture::new();
    let base = ["one", "old-a", "old-b", "four", "five"].join(eol) + eol;
    let edited = ["one", "new-a", "new-b", "four", "five"].join(eol) + eol;
    fs::write(fixture.0.join("file"), &base).unwrap();
    fs::write(fixture.0.join("neighbor"), "neighbor base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    fs::write(fixture.0.join("file"), &edited).unwrap();
    if staged {
        fixture.git(&["add", "--", "file"]);
    }
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    (fixture, runner, repo, base, edited)
}
fn index_bytes(fixture: &Fixture) -> Vec<u8> {
    let raw = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["show", ":file"])
        .output()
        .unwrap();
    assert!(raw.status.success());
    raw.stdout
}

#[test]
fn stage_selected_deletion_addition_and_mixed_lines_leave_unselected_changes_unstaged() {
    for (selection, expected) in [
        (vec![0], "one\nold-b\nfour\nfive\n"),
        (vec![2], "one\nold-a\nold-b\nnew-a\nfour\nfive\n"),
        (vec![2, 0], "one\nold-b\nnew-a\nfour\nfive\n"),
    ] {
        let (fixture, runner, repo, _, edited) = line_fixture("\n", false);
        fs::write(fixture.0.join("neighbor"), "neighbor staged\n").unwrap();
        fixture.git(&["add", "--", "neighbor"]);
        let head = fixture.git(&["rev-parse", "HEAD"]);
        let snapshot = repo.snapshot(&runner).unwrap();
        let plan = repo
            .prepare_lines(
                &runner,
                &snapshot,
                index(&snapshot, b"file"),
                false,
                0,
                &selection,
            )
            .unwrap();
        repo.apply_hunk(&runner, &plan).unwrap();
        assert_eq!(index_bytes(&fixture), expected.as_bytes());
        assert_eq!(fixture.git(&["show", ":neighbor"]), "neighbor staged");
        assert_eq!(fs::read_to_string(fixture.0.join("file")).unwrap(), edited);
        assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    }
}

#[test]
fn unstage_selected_deletion_addition_and_mixed_lines_leave_other_staged_lines_intact() {
    for (selection, expected) in [
        (vec![0], "one\nold-a\nnew-a\nnew-b\nfour\nfive\n"),
        (vec![2], "one\nnew-b\nfour\nfive\n"),
        (vec![2, 0], "one\nold-a\nnew-b\nfour\nfive\n"),
    ] {
        let (fixture, runner, repo, _, edited) = line_fixture("\n", true);
        let working = format!("{edited}extra unstaged line\n");
        fs::write(fixture.0.join("file"), &working).unwrap();
        fs::write(fixture.0.join("neighbor"), "keep neighbor edit\n").unwrap();
        let snapshot = repo.snapshot(&runner).unwrap();
        let plan = repo
            .prepare_lines(
                &runner,
                &snapshot,
                index(&snapshot, b"file"),
                true,
                0,
                &selection,
            )
            .unwrap();
        repo.apply_hunk(&runner, &plan).unwrap();
        assert_eq!(index_bytes(&fixture), expected.as_bytes());
        assert_eq!(fixture.git(&["show", ":neighbor"]), "neighbor base");
        assert_eq!(fs::read_to_string(fixture.0.join("file")).unwrap(), working);
        assert_eq!(
            fs::read_to_string(fixture.0.join("neighbor")).unwrap(),
            "keep neighbor edit\n"
        );
    }
}

#[test]
fn selected_lines_rebase_later_hunk_ranges_after_earlier_insertions_and_deletions() {
    for early_insert in [true, false] {
        for staged in [false, true] {
            let fixture = Fixture::new();
            let (runner, repo, base) = fixture.setup("file");
            let early = if early_insert {
                base.replace("line 3\n", "early one\nearly two\nearly three\nline 3\n")
            } else {
                base.replace("line 2\nline 3\n", "")
            };
            let edited = early.replace("line 32\n", "late changed\n");
            fs::write(fixture.0.join("file"), &edited).unwrap();
            if staged {
                fixture.git(&["add", "--", "file"]);
            }
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_lines(
                    &runner,
                    &snapshot,
                    index(&snapshot, b"file"),
                    staged,
                    1,
                    &[0, 1],
                )
                .unwrap();
            let start = if !staged {
                29
            } else if early_insert {
                32
            } else {
                27
            };
            assert!(plan.patch.contains(&format!("@@ -{start},7 +{start},7 @@")));
            repo.apply_hunk(&runner, &plan).unwrap();
            let expected = if staged {
                early
            } else {
                base.replace("line 32\n", "late changed\n")
            };
            assert_eq!(index_bytes(&fixture), expected.as_bytes());
            assert_eq!(fs::read_to_string(fixture.0.join("file")).unwrap(), edited);
        }
    }
}

#[test]
fn selected_lines_preserve_crlf_for_stage_and_reverse_unstage() {
    for staged in [false, true] {
        let (fixture, runner, repo, _, edited) = line_fixture("\r\n", staged);
        let snapshot = repo.snapshot(&runner).unwrap();
        let plan = repo
            .prepare_lines(
                &runner,
                &snapshot,
                index(&snapshot, b"file"),
                staged,
                0,
                &[0, 2],
            )
            .unwrap();
        repo.apply_hunk(&runner, &plan).unwrap();
        let expected = if staged {
            "one\r\nold-a\r\nnew-b\r\nfour\r\nfive\r\n"
        } else {
            "one\r\nold-b\r\nnew-a\r\nfour\r\nfive\r\n"
        };
        assert_eq!(index_bytes(&fixture), expected.as_bytes());
        assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
    }
}

#[test]
fn invalid_selected_line_sets_refuse_without_index_changes() {
    let (fixture, runner, repo, _, _) = line_fixture("\n", false);
    let snapshot = repo.snapshot(&runner).unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    for selection in [vec![], vec![0, 0], vec![4], vec![usize::MAX]] {
        assert!(repo
            .prepare_lines(
                &runner,
                &snapshot,
                index(&snapshot, b"file"),
                false,
                0,
                &selection
            )
            .is_err());
        assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    }
}

#[test]
fn selected_line_plans_refuse_tampering_stale_source_and_unrelated_index_edits() {
    let (fixture, runner, repo, _, edited) = line_fixture("\n", false);
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_lines(
            &runner,
            &snapshot,
            index(&snapshot, b"file"),
            false,
            0,
            &[0, 2],
        )
        .unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    let mut modified = plan.clone();
    modified.patch = modified.patch.replace("+new-a", "+tampered");
    assert!(repo.apply_hunk(&runner, &modified).is_err());
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    fs::write(fixture.0.join("file"), edited.replace("new-a", "external")).unwrap();
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    fs::write(fixture.0.join("file"), &edited).unwrap();
    fs::write(fixture.0.join("neighbor"), "external staged\n").unwrap();
    fixture.git(&["add", "--", "neighbor"]);
    let new_index = fixture.git(&["ls-files", "--stage"]);
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(new_index, fixture.git(&["ls-files", "--stage"]));
    assert_eq!(fs::read_to_string(fixture.0.join("file")).unwrap(), edited);
}

#[test]
fn selected_lines_handle_zero_count_ranges_for_tracked_empty_files() {
    for starting_empty in [true, false] {
        for staged in [false, true] {
            let fixture = Fixture::new();
            let base = if starting_empty {
                ""
            } else {
                "first\nsecond\n"
            };
            let edited = if starting_empty {
                "first\nsecond\n"
            } else {
                ""
            };
            fs::write(fixture.0.join("file"), base).unwrap();
            fixture.git(&["add", "."]);
            fixture.git(&["commit", "-m", "base"]);
            fs::write(fixture.0.join("file"), edited).unwrap();
            if staged {
                fixture.git(&["add", "--", "file"]);
            }
            let runner = GitRunner::default();
            let repo = Repository::open(&runner, &fixture.0).unwrap();
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_lines(
                    &runner,
                    &snapshot,
                    index(&snapshot, b"file"),
                    staged,
                    0,
                    &[0],
                )
                .unwrap();
            repo.apply_hunk(&runner, &plan).unwrap();
            let expected = if starting_empty == staged {
                "second\n"
            } else {
                "first\n"
            };
            assert_eq!(index_bytes(&fixture), expected.as_bytes());
            assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
        }
    }
}

fn eof_fixture(base: &str, edited: &str, staged: bool) -> (Fixture, GitRunner, Repository) {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("file"), base).unwrap();
    fs::write(fixture.0.join("neighbor"), "neighbor base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    fs::write(fixture.0.join("file"), edited).unwrap();
    if staged {
        fixture.git(&["add", "--", "file"]);
    }
    fs::write(fixture.0.join("neighbor"), "neighbor edit\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    (fixture, runner, repo)
}

#[test]
fn selected_eof_lines_preserve_markers_for_chosen_omitted_and_converted_lines() {
    for eol in ["\n", "\r\n"] {
        for old_terminated in [false, true] {
            for new_terminated in [false, true] {
                // Leave at least one side unterminated: ordinary CRLF is covered above.
                if old_terminated && new_terminated {
                    continue;
                }
                let old = format!("old{}", if old_terminated { eol } else { "" });
                let new = format!("new{}", if new_terminated { eol } else { "" });
                let prefix = format!("first{eol}");
                let base = format!("{prefix}{old}");
                let edited = format!("{prefix}{new}");
                for staged in [false, true] {
                    for selection in [vec![0], vec![1], vec![0, 1]] {
                        let (fixture, runner, repo) = eof_fixture(&base, &edited, staged);
                        let snapshot = repo.snapshot(&runner).unwrap();
                        let before = fixture.git(&["ls-files", "--stage"]);
                        let plan = repo.prepare_lines(
                            &runner,
                            &snapshot,
                            index(&snapshot, b"file"),
                            staged,
                            0,
                            &selection,
                        );
                        let keeps_both = if staged {
                            selection == [0]
                        } else {
                            selection == [1]
                        };
                        if keeps_both && !old_terminated {
                            assert!(plan.unwrap_err().message.contains("unterminated line"));
                            assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
                        } else {
                            let plan = plan.unwrap();
                            repo.apply_hunk(&runner, &plan).unwrap();
                            let expected = if selection.len() == 2 {
                                if staged {
                                    base.clone()
                                } else {
                                    edited.clone()
                                }
                            } else if keeps_both {
                                format!("{prefix}{old}{new}")
                            } else {
                                prefix.clone()
                            };
                            assert_eq!(index_bytes(&fixture), expected.as_bytes());
                        }
                        assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
                        assert_eq!(fixture.git(&["show", ":neighbor"]), "neighbor base");
                        assert_eq!(
                            fs::read(fixture.0.join("neighbor")).unwrap(),
                            b"neighbor edit\n"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn selected_lines_preserve_unterminated_context_and_newline_only_changes() {
    for staged in [false, true] {
        for eol in ["\n", "\r\n"] {
            let base = ["one", "old-a", "old-b", "four", "five"].join(eol);
            let edited = ["one", "new-a", "new-b", "four", "five"].join(eol);
            let (fixture, runner, repo) = eof_fixture(&base, &edited, staged);
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_lines(
                    &runner,
                    &snapshot,
                    index(&snapshot, b"file"),
                    staged,
                    0,
                    &[0, 2],
                )
                .unwrap();
            repo.apply_hunk(&runner, &plan).unwrap();
            let expected = if staged {
                ["one", "old-a", "new-b", "four", "five"].join(eol)
            } else {
                ["one", "old-b", "new-a", "four", "five"].join(eol)
            };
            assert_eq!(index_bytes(&fixture), expected.as_bytes());
            assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
        }
        for selection in [vec![0, 1], if staged { vec![0] } else { vec![1] }] {
            let (fixture, runner, repo) = eof_fixture("same\n", "same", staged);
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_lines(
                    &runner,
                    &snapshot,
                    index(&snapshot, b"file"),
                    staged,
                    0,
                    &selection,
                )
                .unwrap();
            repo.apply_hunk(&runner, &plan).unwrap();
            let expected: &[u8] = if selection.len() == 1 {
                b"same\nsame"
            } else if staged {
                b"same\n"
            } else {
                b"same"
            };
            assert_eq!(index_bytes(&fixture), expected);
            assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"same");
        }
    }
}

#[test]
fn selected_eof_lines_handle_tracked_empty_file_ranges() {
    for starting_empty in [false, true] {
        for staged in [false, true] {
            let base = if starting_empty { "" } else { "unterminated" };
            let edited = if starting_empty { "unterminated" } else { "" };
            let (fixture, runner, repo) = eof_fixture(base, edited, staged);
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_lines(
                    &runner,
                    &snapshot,
                    index(&snapshot, b"file"),
                    staged,
                    0,
                    &[0],
                )
                .unwrap();
            repo.apply_hunk(&runner, &plan).unwrap();
            assert_eq!(
                index_bytes(&fixture),
                if staged {
                    base.as_bytes()
                } else {
                    edited.as_bytes()
                }
            );
            assert_eq!(fs::read(fixture.0.join("file")).unwrap(), edited.as_bytes());
        }
    }
}

#[test]
fn partial_add_delete_preserve_exact_index_and_working_bytes() {
    for added in [true, false] {
        for staged in [true, false] {
            for unborn in [true, false] {
                if !added && unborn {
                    continue;
                }
                let fixture = Fixture::new();
                let name = "space 日本.txt";
                if !unborn {
                    fs::write(fixture.0.join("neighbor"), "keep\n").unwrap();
                    if !added {
                        fs::write(fixture.0.join(name), "first\nsecond\nthird").unwrap();
                    }
                    fixture.git(&["add", "."]);
                    fixture.git(&["commit", "-m", "base"]);
                }
                if added {
                    fs::write(fixture.0.join(name), "first\nsecond\nthird").unwrap();
                } else {
                    fs::remove_file(fixture.0.join(name)).unwrap();
                }
                if staged {
                    fixture.git(&["add", "--", name]);
                }
                let runner = GitRunner::default();
                let repo = Repository::open(&runner, &fixture.0).unwrap();
                let snapshot = repo.snapshot(&runner).unwrap();
                let plan = repo
                    .prepare_lines(
                        &runner,
                        &snapshot,
                        index(&snapshot, name.as_bytes()),
                        staged,
                        0,
                        &[1],
                    )
                    .unwrap();
                repo.apply_hunk(&runner, &plan).unwrap();
                let expected = if added == staged {
                    "first\nthird"
                } else {
                    "second\n"
                };
                assert_eq!(
                    Command::new("git")
                        .arg("-C")
                        .arg(&fixture.0)
                        .args(["show", &format!(":{name}")])
                        .output()
                        .unwrap()
                        .stdout,
                    expected.as_bytes()
                );
                if added {
                    assert_eq!(
                        fs::read(fixture.0.join(name)).unwrap(),
                        b"first\nsecond\nthird"
                    );
                } else {
                    assert!(!fixture.0.join(name).exists());
                }
                assert_eq!(repo.snapshot(&runner).unwrap().head, snapshot.head);
            }
        }
    }
}

#[test]
fn whole_added_deleted_hunks_apply_without_touching_worktree() {
    for added in [true, false] {
        for staged in [true, false] {
            let fixture = Fixture::new();
            fs::write(fixture.0.join("neighbor"), "keep\n").unwrap();
            if !added {
                fs::write(fixture.0.join("file"), "one\ntwo\n").unwrap();
            }
            fixture.git(&["add", "."]);
            fixture.git(&["commit", "-m", "base"]);
            if added {
                fs::write(fixture.0.join("file"), "one\ntwo\n").unwrap();
            } else {
                fs::remove_file(fixture.0.join("file")).unwrap();
            }
            if staged {
                fixture.git(&["add", "--", "file"]);
            }
            let runner = GitRunner::default();
            let repo = Repository::open(&runner, &fixture.0).unwrap();
            let snapshot = repo.snapshot(&runner).unwrap();
            let plan = repo
                .prepare_hunk(&runner, &snapshot, index(&snapshot, b"file"), staged, 0)
                .unwrap();
            repo.apply_hunk(&runner, &plan).unwrap();
            assert_eq!(fixture.0.join("file").exists(), added);
            let listed = fixture.git(&["ls-files", "--", "file"]);
            assert_eq!(!listed.is_empty(), added != staged);
        }
    }
}

#[cfg(unix)]
#[test]
fn new_text_executable_mode_stale_content_and_symlink_refusal() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let fixture = Fixture::new();
    let path = fixture.0.join("new");
    fs::write(&path, "one\r\ntwo\r\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_lines(&runner, &snapshot, index(&snapshot, b"new"), false, 0, &[0])
        .unwrap();
    fs::write(&path, "changed\r\ntwo\r\n").unwrap();
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert!(fixture.git(&["ls-files"]).is_empty());
    fs::write(&path, "one\r\ntwo\r\n").unwrap();
    repo.apply_hunk(&runner, &plan).unwrap();
    assert!(fixture.git(&["ls-files", "--stage"]).starts_with("100755"));
    let raw = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["show", ":new"])
        .output()
        .unwrap();
    assert_eq!(raw.stdout, b"one\r\n");
    assert_eq!(fs::read(&path).unwrap(), b"one\r\ntwo\r\n");
    symlink("new", fixture.0.join("link")).unwrap();
    fs::write(fixture.0.join("binary"), b"a\0b").unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    for name in [b"link".as_slice(), b"binary".as_slice()] {
        assert!(repo
            .prepare_lines(&runner, &snapshot, index(&snapshot, name), false, 0, &[0])
            .is_err());
    }
}

#[test]
fn stage_edits_after_staged_rename_preserves_paths_and_other_hunks() {
    for whole in [true, false] {
        let fixture = Fixture::new();
        let (runner, repo, base) = fixture.setup("original space.txt");
        fixture.git(&["mv", "original space.txt", "renamed 日本.txt"]);
        let edited = content(true, true, "\n");
        fs::write(fixture.0.join("renamed 日本.txt"), &edited).unwrap();
        let snapshot = repo.snapshot(&runner).unwrap();
        let file = index(&snapshot, "renamed 日本.txt".as_bytes());
        assert_eq!(snapshot.files[file].index, 'R');
        let plan = if whole {
            repo.prepare_hunk(&runner, &snapshot, file, false, 0)
                .unwrap()
        } else {
            // Each replacement is represented by removal then addition.
            repo.prepare_lines(&runner, &snapshot, file, false, 0, &[0, 1])
                .unwrap()
        };
        repo.apply_hunk(&runner, &plan).unwrap();
        let raw = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .args(["show", ":renamed 日本.txt"])
            .output()
            .unwrap();
        assert!(raw.status.success());
        assert_eq!(raw.stdout, content(true, false, "\n").as_bytes());
        assert!(!fixture.0.join("original space.txt").exists());
        assert_eq!(
            fs::read(fixture.0.join("renamed 日本.txt")).unwrap(),
            edited.as_bytes()
        );
        assert_eq!(
            fixture.git(&["show", "HEAD:original space.txt"]).as_bytes(),
            base.trim_end().as_bytes()
        );
        let snapshot = repo.snapshot(&runner).unwrap();
        assert_eq!(
            snapshot.files[index(&snapshot, "renamed 日本.txt".as_bytes())].index,
            'R'
        );
    }
}

#[test]
fn rename_edit_reviews_refuse_external_rename_and_index_changes() {
    let fixture = Fixture::new();
    let (runner, repo, _) = fixture.setup("old");
    fixture.git(&["mv", "old", "new"]);
    fs::write(fixture.0.join("new"), content(true, true, "\n")).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let plan = repo
        .prepare_hunk(&runner, &snapshot, index(&snapshot, b"new"), false, 0)
        .unwrap();
    fixture.git(&["mv", "new", "other"]);
    let before = fixture.git(&["ls-files", "--stage"]);
    assert!(repo.apply_hunk(&runner, &plan).is_err());
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
}

#[test]
fn partial_rename_unstage_restores_index_path_and_retains_other_edits() {
    for whole in [true, false] {
        let fixture = Fixture::new();
        let (runner, repo, _) = fixture.setup("old space");
        fixture.git(&["mv", "old space", "new 日本"]);
        fs::write(fixture.0.join("new 日本"), content(true, true, "\n")).unwrap();
        fixture.git(&["add", "--", "new 日本"]);
        let snapshot = repo.snapshot(&runner).unwrap();
        let file = index(&snapshot, "new 日本".as_bytes());
        assert_eq!(snapshot.files[file].index, 'R');
        let preview = repo
            .working_patch(&runner, &snapshot.files[file], true)
            .unwrap();
        assert!(preview.contains("rename from"));
        let plan = if whole {
            repo.prepare_hunk(&runner, &snapshot, file, true, 0)
        } else {
            repo.prepare_lines(&runner, &snapshot, file, true, 0, &[0, 1])
        }
        .unwrap();
        assert!(plan.patch.contains("rename from"));
        repo.apply_hunk(&runner, &plan).unwrap();
        let raw = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .args(["show", ":old space"])
            .output()
            .unwrap();
        assert!(raw.status.success());
        assert_eq!(raw.stdout, content(false, true, "\n").as_bytes());
        assert!(!fixture.git(&["ls-files", "--", "new 日本"]).contains("new"));
        assert_eq!(
            fs::read(fixture.0.join("new 日本")).unwrap(),
            content(true, true, "\n").as_bytes()
        );
        assert!(!fixture.0.join("old space").exists());
    }
}
