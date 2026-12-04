use gitdesk_core::*;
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
        loop {
            let path = std::env::temp_dir().join(format!(
                "gitdesk test 日本 {} {} {}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Could not allocate an isolated repository fixture: {error}"),
            }
        }
    }
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args(args)
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().into()
    }
    fn initialized() -> Self {
        let f = Self::new();
        f.git(&["init", "-b", "main"]);
        f.git(&["config", "user.name", "Fixture"]);
        f.git(&["config", "user.email", "fixture@example.invalid"]);
        f
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
#[test]
fn init_unborn_and_nested_open_preserves_files() {
    let f = Fixture::new();
    let path = f.0.join("new repo");
    let repo = init(&GitRunner::default(), &path, "feature/start", true, true).unwrap();
    fs::create_dir(path.join("nested")).unwrap();
    let opened = Repository::open(&GitRunner::default(), &path.join("nested")).unwrap();
    assert_eq!(repo.root, opened.root);
    let status = opened.snapshot(&GitRunner::default()).unwrap();
    assert_eq!(status.branch, "feature/start");
    assert!(status.head.is_none());
    assert_eq!(status.files.len(), 2);
    assert_eq!(
        fs::read_to_string(path.join("README.md")).unwrap(),
        "# New project\n"
    );
    assert_eq!(
        init(&GitRunner::default(), &path, "main", false, false)
            .unwrap_err()
            .kind,
        ErrorKind::DestinationExists
    );
}
#[test]
fn real_status_preserves_mixed_staging_rename_and_unusual_paths() {
    let f = Fixture::initialized();
    fs::write(f.0.join("old name"), "one\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "initial"]);
    let new_name = if cfg!(windows) {
        "日本 new name"
    } else {
        "日本 new\nname"
    };
    f.git(&["mv", "old name", new_name]);
    fs::write(f.0.join(new_name), "two\n").unwrap();
    fs::write(f.0.join("-untracked"), "x").unwrap();
    let snapshot = Repository::open(&GitRunner::default(), &f.0)
        .unwrap()
        .snapshot(&GitRunner::default())
        .unwrap();
    let renamed = snapshot.files.iter().find(|x| x.index == 'R').unwrap();
    assert_eq!(renamed.worktree, 'M');
    assert_eq!(renamed.path, new_name.as_bytes());
    assert_eq!(
        renamed.original_path.as_deref(),
        Some(b"old name".as_slice())
    );
    assert_eq!(snapshot.head.unwrap(), f.git(&["rev-parse", "HEAD"]));
    assert_eq!(snapshot.files.len(), 2);
}
#[test]
fn local_clone_matches_refs_without_checkout_and_refuses_existing_destination() {
    let f = Fixture::initialized();
    fs::write(f.0.join("tracked"), "content").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "seed"]);
    let parent = Fixture::new();
    let path = parent.0.join("clone space");
    let runner = GitRunner::default();
    let clone = clone_repository(
        &runner,
        f.0.to_str().unwrap(),
        &path,
        &Cancellation::default(),
    )
    .unwrap();
    assert!(!clone.root.join("tracked").exists());
    assert_eq!(
        clone.snapshot(&runner).unwrap().head.unwrap(),
        f.git(&["rev-parse", "HEAD"])
    );
    assert_eq!(
        clone_repository(
            &runner,
            f.0.to_str().unwrap(),
            &path,
            &Cancellation::default()
        )
        .unwrap_err()
        .kind,
        ErrorKind::DestinationExists
    );
}
#[test]
fn rejects_option_injection_and_insecure_or_credentialed_urls() {
    for input in [
        "--upload-pack=evil",
        "ext::evil",
        "http://example.org/repo",
        "https://user:secret@example.org/repo",
        "x\ny",
    ] {
        assert!(validate_clone_source(input).is_err(), "{input}");
    }
    for input in [
        "https://example.org/repo",
        "git@example.org:team/repo",
        "/tmp/repo space",
        "ssh://git@example.org/repo",
    ] {
        assert!(validate_clone_source(input).is_ok(), "{input}");
    }
    let f = Fixture::new();
    assert!(init(
        &GitRunner::default(),
        &f.0.join("never"),
        "--help",
        false,
        false
    )
    .is_err());
    assert!(!f.0.join("never").exists());
}
#[test]
fn cancelled_operation_does_not_start_or_remove_lock() {
    let cancel = Cancellation::default();
    cancel.cancel();
    let runner = GitRunner::default();
    assert_eq!(
        runner.run(None, ["--version"], &cancel).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    let f = Fixture::initialized();
    fs::write(f.0.join(".git/index.lock"), "keep").unwrap();
    Repository::open(&runner, &f.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.0.join(".git/index.lock")).unwrap(),
        "keep"
    );
}
#[test]
fn bare_detached_and_linked_worktrees() {
    let runner = GitRunner::default();
    let f = Fixture::initialized();
    f.git(&["commit", "--allow-empty", "-m", "root"]);
    let parent = Fixture::new();
    let linked = parent.0.join("linked");
    f.git(&["worktree", "add", "-b", "other", linked.to_str().unwrap()]);
    let main = Repository::open(&runner, &f.0).unwrap();
    let worktree = Repository::open(&runner, &linked).unwrap();
    assert_eq!(main.common_dir, worktree.common_dir);
    assert_ne!(main.git_dir, worktree.git_dir);
    assert_eq!(worktree.snapshot(&runner).unwrap().branch, "other");
    f.git(&["checkout", "--detach"]);
    assert_eq!(main.snapshot(&runner).unwrap().branch, "(detached)");
    let bare = parent.0.join("bare");
    f.git(&[
        "clone",
        "--bare",
        f.0.to_str().unwrap(),
        bare.to_str().unwrap(),
    ]);
    assert!(
        Repository::open(&runner, &bare)
            .unwrap()
            .snapshot(&runner)
            .unwrap()
            .bare
    );
}
#[test]
fn external_change_is_observable_and_no_repository_error_is_structured() {
    let runner = GitRunner::default();
    let f = Fixture::initialized();
    let repo = Repository::open(&runner, &f.0).unwrap();
    assert!(repo.snapshot(&runner).unwrap().head.is_none());
    f.git(&["commit", "--allow-empty", "-m", "external"]);
    assert_eq!(
        repo.snapshot(&runner).unwrap().head.unwrap(),
        f.git(&["rev-parse", "HEAD"])
    );
    let empty = Fixture::new();
    assert_eq!(
        Repository::open(&runner, &empty.0).unwrap_err().kind,
        ErrorKind::NotRepository
    );
}
#[test]
fn malformed_status_is_rejected_and_oid_length_is_not_assumed() {
    assert!(parse_status(b"1 bad\0").is_err());
    let status =
        parse_status(format!("# branch.oid {}\0# branch.head main\0", "a".repeat(64)).as_bytes())
            .unwrap();
    assert_eq!(status.head.unwrap().len(), 64);
}
#[cfg(unix)]
#[test]
fn non_utf8_paths_remain_opaque() {
    use std::os::unix::ffi::OsStringExt;
    let f = Fixture::initialized();
    fs::write(f.0.join(std::ffi::OsString::from_vec(vec![b'x', 255])), "x").unwrap();
    let status = Repository::open(&GitRunner::default(), &f.0)
        .unwrap()
        .snapshot(&GitRunner::default())
        .unwrap();
    assert_eq!(status.files[0].path, vec![b'x', 255]);
}
#[test]
fn timeout_is_reported() {
    let mut runner = GitRunner::default();
    runner.timeout = std::time::Duration::ZERO;
    assert_eq!(
        runner
            .run(None, ["--version"], &Cancellation::default())
            .unwrap_err()
            .kind,
        ErrorKind::Timeout
    );
}

#[cfg(unix)]
#[test]
fn cancels_running_git_and_its_shell_children() {
    let cancel = Cancellation::default();
    let signal = cancel.clone();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(80));
        signal.cancel();
    });
    let now = std::time::Instant::now();
    // A fixed, test-only Git alias exercises cancellation of a subprocess tree.
    let result = GitRunner::default().run(
        None,
        [
            "-c",
            "alias.gitdesk-test-slow=!sleep 30",
            "gitdesk-test-slow",
        ],
        &cancel,
    );
    worker.join().unwrap();
    assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled);
    assert!(now.elapsed() < std::time::Duration::from_secs(3));
}
#[test]
fn conflict_records_match_native_unmerged_index() {
    let f = Fixture::initialized();
    fs::write(f.0.join("conflict"), "base\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["checkout", "-b", "other"]);
    fs::write(f.0.join("conflict"), "other\n").unwrap();
    f.git(&["commit", "-am", "other"]);
    f.git(&["checkout", "main"]);
    fs::write(f.0.join("conflict"), "main\n").unwrap();
    f.git(&["commit", "-am", "main"]);
    let status = Command::new("git")
        .arg("-C")
        .arg(&f.0)
        .args(["merge", "other"])
        .output()
        .unwrap();
    assert!(!status.status.success());
    let runner = GitRunner::default();
    let snapshot = Repository::open(&runner, &f.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    assert_eq!(snapshot.files.len(), 1);
    assert!(snapshot.files[0].conflicted);
    assert_eq!(snapshot.files[0].path, b"conflict");
    assert_eq!(f.git(&["ls-files", "--unmerged"]).lines().count(), 3);
    let stage_repo = Repository::open(&runner, &f.0).unwrap();
    let stages = stage_repo.conflict_stages(&runner, &snapshot, 0).unwrap();
    assert_eq!(
        stages.iter().map(|s| s.stage).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    for stage in stages {
        assert_eq!(
            f.git(&["rev-parse", &format!(":{}:conflict", stage.stage)]),
            stage.oid
        );
    }
    assert_eq!(stage_repo.snapshot(&runner).unwrap(), snapshot);

    fs::write(f.0.join("neighbor"), "leave untracked").unwrap();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let fresh = repo.snapshot(&runner).unwrap();
    let before = f.git(&["ls-files", "--stage"]);
    assert!(repo
        .change_index(
            &runner,
            &fresh,
            &(0..fresh.files.len()).collect::<Vec<_>>(),
            true
        )
        .is_err());
    assert_eq!(before, f.git(&["ls-files", "--stage"]));
}
#[test]
fn read_only_status_never_executes_repository_fsmonitor() {
    let f = Fixture::initialized();
    let marker = f.0.join("must-not-run");
    let hook = f.0.join("monitor");
    fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.git(&["config", "core.fsmonitor", hook.to_str().unwrap()]);
    let runner = GitRunner::default();
    Repository::open(&runner, &f.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn timeout_includes_descendants_holding_pipes_after_parent_exit() {
    let mut runner = GitRunner::default();
    runner.timeout = std::time::Duration::from_millis(100);
    let started = std::time::Instant::now();
    let error = runner
        .run(
            None,
            [
                "-c",
                "alias.gitdesk-test-background=!sleep 30 &",
                "gitdesk-test-background",
            ],
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Timeout);
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

#[test]
fn clone_progress_is_observed_from_real_git_and_matches_final_ref() {
    use std::sync::{Arc, Mutex};
    let source = Fixture::initialized();
    source.git(&["commit", "--allow-empty", "-m", "seed"]);
    let parent = Fixture::new();
    let path = parent.0.join("progress clone");
    let observed = Arc::new(Mutex::new(Vec::new()));
    let events = observed.clone();
    let callback: ProgressCallback =
        Arc::new(move |progress| events.lock().unwrap().push(progress));
    let runner = GitRunner::default();
    let cloned = clone_repository_with_progress(
        &runner,
        source.0.to_str().unwrap(),
        &path,
        &Cancellation::default(),
        Some(callback),
    )
    .unwrap();
    let progress = observed.lock().unwrap();
    assert!(
        !progress.is_empty(),
        "Git --progress should produce structured object counts for a local transport clone"
    );
    assert!(progress
        .iter()
        .all(|p| p.percent <= 100 && p.completed <= p.total));
    assert_eq!(
        cloned.snapshot(&runner).unwrap().head.unwrap(),
        source.git(&["rev-parse", "HEAD"])
    );
}
#[test]
fn clone_cancelled_before_start_never_reserves_destination() {
    let parent = Fixture::new();
    let path = parent.0.join("cancelled");
    let cancel = Cancellation::default();
    cancel.cancel();
    let error =
        clone_repository(&GitRunner::default(), "/not/a/source", &path, &cancel).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert!(!path.exists());
}
#[cfg(unix)]
#[test]
fn progress_arrives_while_git_is_still_running_and_cancellation_still_works() {
    use std::sync::{mpsc, Arc};
    let (send, receive) = mpsc::channel();
    let cancel = Cancellation::default();
    let worker_cancel = cancel.clone();
    let worker = std::thread::spawn(move || {
        GitRunner::default().run_with_progress(None,
            ["-c", "alias.gitdesk-test-progress=!printf 'Receiving objects: 50%% (1/2)\\r' >&2; sleep 30", "gitdesk-test-progress"],
            &worker_cancel, Some(Arc::new(move |event| { send.send(event).unwrap(); })))
    });
    let progress = receive.recv_timeout(std::time::Duration::from_secs(3));
    cancel.cancel();
    let result = worker.join().unwrap();
    assert_eq!(progress.unwrap().percent, 50);
    assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled);
}

#[test]
fn validated_initial_branch_preference_is_consumed_by_native_init() {
    let parent = Fixture::new();
    let preference = gitdesk_core::preferences::Value::Text("feature/new-default".into());
    gitdesk_core::preferences::validate("git.defaultInitBranch", &preference, "profile").unwrap();
    let gitdesk_core::preferences::Value::Text(branch) = preference else {
        panic!("branch must be a string")
    };
    let runner = GitRunner::default();
    let repo = init(
        &runner,
        &parent.0.join("new default"),
        &branch,
        false,
        false,
    )
    .unwrap();
    assert_eq!(repo.snapshot(&runner).unwrap().branch, branch);
}

#[test]
fn cache_has_stable_generations_expires_and_invalidates_shared_worktrees() {
    use gitdesk_core::coordination::SnapshotCache;
    let f = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let mut cache = SnapshotCache::new(2);
    let (first, changed) = cache.observe(&repo, snapshot.clone());
    assert!(changed);
    let (same, changed) = cache.observe(&repo, snapshot);
    assert!(!changed);
    assert_eq!(first.generation, same.generation);
    assert!(cache
        .get(&repo.root, std::time::Duration::from_secs(1))
        .is_some());
    std::thread::sleep(std::time::Duration::from_millis(2));
    assert!(cache.get(&repo.root, std::time::Duration::ZERO).is_none());
    f.git(&["commit", "--allow-empty", "-m", "external"]);
    let (next, changed) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    assert!(changed);
    assert!(next.generation > same.generation);
    let parent = Fixture::new();
    let linked = parent.0.join("worktree");
    f.git(&[
        "worktree",
        "add",
        "-b",
        "cache-other",
        linked.to_str().unwrap(),
    ]);
    let other = Repository::open(&runner, &linked).unwrap();
    cache.observe(&other, other.snapshot(&runner).unwrap());
    assert_eq!(cache.len(), 2);
    cache.invalidate_common(&repo.common_dir);
    assert!(cache.is_empty());
}
#[cfg(target_os = "linux")]
#[test]
fn native_notifications_detect_worktree_common_dir_and_new_folders() {
    use gitdesk_core::watch::RepositoryWatch;
    let f = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let mut watch = RepositoryWatch::new(&repo.root, &repo.git_dir, &repo.common_dir);
    assert_eq!(watch.backend(), "inotify");
    fs::write(f.0.join("external"), "change").unwrap();
    assert!(watch.changed().unwrap());
    assert!(!watch.changed().unwrap());
    f.git(&["commit", "--allow-empty", "-m", "external commit"]);
    assert!(watch.changed().unwrap());
    fs::create_dir(f.0.join("new folder")).unwrap();
    assert!(watch.changed().unwrap());
    watch.rebuild();
    fs::write(f.0.join("new folder/file"), "x").unwrap();
    assert!(watch.changed().unwrap());
}

#[cfg(unix)]
#[test]
fn safe_status_never_executes_repository_clean_process_or_smudge_filters() {
    let f = Fixture::initialized();
    fs::write(f.0.join(".gitattributes"), "data filter=unsafe\n").unwrap();
    fs::write(f.0.join("data"), "base\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    let marker = f.0.join("must not execute");
    let command = format!("touch '{}'; cat", marker.display());
    f.git(&["config", "filter.unsafe.clean", &command]);
    f.git(&["config", "filter.unsafe.smudge", &command]);
    f.git(&["config", "filter.unsafe.process", &command]);
    f.git(&["config", "filter.unsafe.required", "true"]);
    fs::write(f.0.join("data"), "modified file\n").unwrap();
    let runner = GitRunner::default();
    let snapshot = Repository::open(&runner, &f.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let changed = snapshot
        .files
        .iter()
        .find(|file| file.path == b"data")
        .unwrap();
    assert!(repo
        .working_patch(&runner, changed, false)
        .unwrap()
        .contains("+modified file"));
    assert!(snapshot.filters_disabled);
    assert!(!marker.exists());
    assert!(snapshot.files.iter().any(|file| file.path == b"data"));
}
#[cfg(unix)]
#[test]
fn selected_executable_with_spaces_is_used_and_failed_probe_preserves_previous() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let git = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let wrapper = f.0.join("selected git 日本");
    let marker = f.0.join("selected-used");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprintf used > '{}'\nexec '{}' \"$@\"\n",
            marker.display(),
            git.trim()
        ),
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let runner = GitRunner::default();
    let mut candidate = runner.configuration().unwrap();
    candidate.executable = wrapper.clone();
    let result: Result<()> = runner.reconfigure(candidate, || Ok(()));
    result.unwrap();
    assert!(marker.exists());
    fs::remove_file(&marker).unwrap();
    runner.version().unwrap();
    assert!(marker.exists());
    let previous = runner.configuration().unwrap();
    let invalid = f.0.join("invalid executable");
    fs::write(&invalid, "not executable content").unwrap();
    fs::set_permissions(&invalid, fs::Permissions::from_mode(0o755)).unwrap();
    let mut candidate = previous.clone();
    candidate.executable = invalid;
    let result: Result<()> = runner.reconfigure(candidate, || Ok(()));
    assert!(result.is_err());
    assert_eq!(runner.configuration().unwrap(), previous);
}
#[test]
fn offline_clone_never_creates_destination() {
    let f = Fixture::new();
    let runner = GitRunner::default();
    let mut policy = runner.configuration().unwrap();
    policy.network.offline = true;
    let result: Result<()> = runner.reconfigure(policy, || Ok(()));
    result.unwrap();
    let destination = f.0.join("must not exist");
    let error = clone_repository(
        &runner,
        "https://example.invalid/repo",
        &destination,
        &Cancellation::default(),
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::NetworkDisabled);
    assert!(!destination.exists());
}

#[test]
fn url_specific_insecure_tls_configuration_is_overridden_by_runner() {
    let f = Fixture::initialized();
    f.git(&["config", "http.https://example.invalid/.sslVerify", "false"]);
    f.git(&[
        "config",
        "http.https://example.invalid/.proxySSLVerify",
        "false",
    ]);
    let runner = GitRunner::default();
    let result = runner
        .run(
            Some(&f.0),
            [
                "config",
                "--get-urlmatch",
                "http.sslVerify",
                "https://example.invalid/team/repo",
            ],
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(result, b"true\n");
    let result = runner
        .run(
            Some(&f.0),
            [
                "config",
                "--get-urlmatch",
                "http.proxySSLVerify",
                "https://example.invalid/team/repo",
            ],
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(result, b"true\n");
}
#[cfg(unix)]
#[test]
fn unusual_filter_keys_cannot_bypass_safe_inspection() {
    let f = Fixture::initialized();
    fs::write(f.0.join(".gitattributes"), "data filter=a=b\n").unwrap();
    fs::write(f.0.join("data"), "base\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    let marker = f.0.join("must-not-run");
    f.git(&[
        "config",
        "filter.a=b.clean",
        &format!("touch '{}'; cat", marker.display()),
    ]);
    fs::write(f.0.join("data"), "modified\n").unwrap();
    let runner = GitRunner::default();
    let error = Repository::open(&runner, &f.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::UntrustedConfiguration);
    assert!(!marker.exists());
}

#[test]
fn sha256_capability_and_actual_repository_objects_are_not_fixed_to_sha1() {
    let runner = GitRunner::default();
    let detected = runner.capabilities().unwrap();
    assert!(detected.version.starts_with("git version "));
    if detected.sha256 != Some(true) {
        eprintln!("SHA-256 fixture unavailable: isolated installed-Git probe did not succeed");
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fs::write(fixture.0.join("日本 file"), "content\n").unwrap();
    fixture.git(&["add", "--", "日本 file"]);
    fixture.git(&[
        "-c",
        "core.hooksPath=",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "SHA256 fixture",
    ]);
    let expected = fixture.git(&["rev-parse", "HEAD"]);
    assert_eq!(expected.len(), 64);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert_eq!(snapshot.head.as_deref(), Some(expected.as_str()));
    fs::write(fixture.0.join("日本 file"), "changed\n").unwrap();
    assert_eq!(repo.snapshot(&runner).unwrap().files.len(), 1);
}

#[test]
fn real_reference_inventory_matches_branches_remotes_tags_and_stash_reflog() {
    use gitdesk_core::refs::RefKind;
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("tracked"), "base\n").unwrap();
    fixture.git(&["add", "tracked"]);
    fixture.git(&["commit", "-m", "base"]);
    fixture.git(&["branch", "feature/日本"]);
    fixture.git(&["branch", "feature/nested/second"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    fixture.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    fixture.git(&["tag", "v1"]);
    fixture.git(&["tag", "-a", "release/v2", "-m", "annotated"]);
    fs::write(fixture.0.join("tracked"), "first stash\n").unwrap();
    fixture.git(&["stash", "push", "-m", "first"]);
    fs::write(fixture.0.join("tracked"), "second stash\n").unwrap();
    fixture.git(&["stash", "push", "-m", "second"]);
    fixture.git(&["pack-refs", "--all"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(snapshot.refs_error.is_none(), "{:?}", snapshot.refs_error);
    let refs = &snapshot.references;
    assert_eq!(refs.iter().filter(|r| r.kind == RefKind::Local).count(), 3);
    assert_eq!(refs.iter().filter(|r| r.kind == RefKind::Remote).count(), 2);
    assert_eq!(refs.iter().filter(|r| r.kind == RefKind::Tag).count(), 2);
    assert_eq!(refs.iter().filter(|r| r.kind == RefKind::Stash).count(), 2);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    let current = refs.iter().find(|r| r.current).unwrap();
    assert_eq!(current.name, b"refs/heads/main");
    assert!(current.checked_out);
    assert_eq!(current.oid.as_deref(), Some(head.as_str()));
    let tag = refs
        .iter()
        .find(|r| r.name == b"refs/tags/release/v2")
        .unwrap();
    assert_eq!(tag.object_type, "tag");
    assert_eq!(tag.target_oid.as_deref(), Some(head.as_str()));
    let symbolic = refs
        .iter()
        .find(|r| r.name == b"refs/remotes/origin/HEAD")
        .unwrap();
    assert_eq!(
        symbolic.symbolic_target.as_deref(),
        Some(b"refs/remotes/origin/main".as_slice())
    );
    for index in 0..2 {
        let name = format!("stash@{{{index}}}");
        let reference = refs
            .iter()
            .find(|r| r.short_name() == name.as_bytes())
            .unwrap();
        let expected = fixture.git(&["rev-parse", &name]);
        assert_eq!(reference.oid.as_deref(), Some(expected.as_str()));
    }
    assert_eq!(fixture.git(&["status", "--porcelain"]), "");
}

#[test]
fn external_ref_changes_advance_snapshot_generation_without_changing_head_or_status() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("tracked"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let mut cache = coordination::SnapshotCache::new(2);
    let (first, _) = cache.observe(&repo, before.clone());
    fixture.git(&["tag", "external/tag"]);
    fixture.git(&["update-ref", "refs/remotes/origin/new", "HEAD"]);
    let after = repo.snapshot(&runner).unwrap();
    assert!(after.refs_error.is_none());
    assert_eq!(before.head, after.head);
    assert_eq!(before.files, after.files);
    let (second, changed) = cache.observe(&repo, after.clone());
    assert!(changed && second.generation > first.generation);
    let (same, changed) = cache.observe(&repo, after);
    assert!(!changed);
    assert_eq!(same.generation, second.generation);
    fixture.git(&["tag", "-d", "external/tag"]);
    assert!(!repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .any(|r| r.name == b"refs/tags/external/tag"));
}

#[test]
fn references_handle_unborn_detached_bare_and_other_worktree_checkout() {
    let runner = GitRunner::default();
    let fixture = Fixture::initialized();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let unborn = repo.snapshot(&runner).unwrap();
    assert!(unborn.refs_error.is_none());
    assert_eq!(unborn.references.len(), 1);
    assert!(unborn.references[0].oid.is_none() && unborn.references[0].current);
    fs::write(fixture.0.join("tracked"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    fixture.git(&["branch", "elsewhere"]);
    let other = Fixture::new();
    let path = other.0.join(if cfg!(windows) {
        "linked 日本"
    } else {
        "linked 日本\npath"
    });
    fixture.git(&["worktree", "add", path.to_str().unwrap(), "elsewhere"]);
    let refs = repo.snapshot(&runner).unwrap().references;
    let elsewhere = refs
        .iter()
        .find(|r| r.name == b"refs/heads/elsewhere")
        .unwrap();
    assert!(elsewhere.checked_out && !elsewhere.current);
    fixture.git(&["checkout", "--detach"]);
    let detached = repo.snapshot(&runner).unwrap();
    assert!(detached.refs_error.is_none());
    assert!(detached.references.iter().all(|r| !r.current));
    let bare = Fixture::new();
    bare.git(&["clone", "--bare", fixture.0.to_str().unwrap(), "."]);
    let bare = Repository::open(&runner, &bare.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    assert!(bare.bare && bare.refs_error.is_none());
    assert_eq!(bare.references.len(), 2);
}

#[cfg(unix)]
#[test]
fn non_utf8_reference_bytes_remain_distinct_and_no_raw_names_are_executed() {
    use std::os::unix::ffi::OsStringExt;
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("tracked"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    for suffix in [0xfe, 0xff] {
        let mut name = b"refs/heads/raw/".to_vec();
        name.push(suffix);
        let output = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .arg("update-ref")
            .arg(std::ffi::OsString::from_vec(name))
            .arg("HEAD")
            .output()
            .unwrap();
        assert!(output.status.success());
    }
    let runner = GitRunner::default();
    let snapshot = Repository::open(&runner, &fixture.0)
        .unwrap()
        .snapshot(&runner)
        .unwrap();
    assert!(snapshot.refs_error.is_none());
    assert!(snapshot
        .references
        .iter()
        .any(|r| r.name == b"refs/heads/raw/\xfe"));
    assert!(snapshot
        .references
        .iter()
        .any(|r| r.name == b"refs/heads/raw/\xff"));
}

#[test]
fn history_keeps_ordered_octopus_parents_and_disconnected_roots() {
    let fixture = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    assert!(repo.history(&runner).unwrap().commits.is_empty());
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "first",
    ]);
    let first = fixture.git(&["rev-parse", "HEAD"]);
    let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    let second = fixture.git(&["commit-tree", &tree, "-m", "second root"]);
    let third = fixture.git(&["commit-tree", &tree, "-m", "third root"]);
    let merge = fixture.git(&[
        "commit-tree",
        &tree,
        "-p",
        &first,
        "-p",
        &second,
        "-p",
        &third,
        "-m",
        "Merge 日本",
        "-m",
        "Second paragraph",
    ]);
    fixture.git(&["update-ref", "refs/heads/main", &merge]);
    let fourth = fixture.git(&["commit-tree", &tree, "-m", "disconnected"]);
    fixture.git(&["update-ref", "refs/heads/disconnected", &fourth]);

    let history = repo.history(&runner).unwrap();
    assert!(!history.truncated);
    assert_eq!(history.commits.len(), 5);
    let row = history
        .commits
        .iter()
        .position(|commit| commit.oid == merge)
        .unwrap();
    let commit = &history.commits[row];
    assert_eq!(commit.parents, [first, second, third]);
    assert_eq!(commit.author, "Fixture");
    assert_eq!(commit.message, "Merge 日本\n\nSecond paragraph\n");
    for parent in &commit.parents {
        assert!(history.commits[row + 1..]
            .iter()
            .any(|entry| &entry.oid == parent));
    }
    assert!(history
        .commits
        .iter()
        .any(|commit| commit.oid == fourth && commit.parents.is_empty()));
    assert_eq!(history.commits, repo.history(&runner).unwrap().commits);
}

#[test]
fn history_pages_append_in_order_and_refuse_a_moved_boundary() {
    use std::io::Write;
    use std::process::Stdio;

    let fixture = Fixture::initialized();
    let mut git = std::process::Command::new("git")
        .current_dir(&fixture.0)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = git.stdin.take().unwrap();
    for index in 1..=502 {
        write!(
            input,
            "commit refs/heads/main\nmark :{index}\ncommitter Fixture <fixture@example.invalid> {} +0000\ndata 4\ntest\n",
            1_700_000_000 + index
        )
        .unwrap();
        if index > 1 {
            writeln!(input, "from :{}", index - 1).unwrap();
        }
        writeln!(input).unwrap();
    }
    drop(input);
    assert!(git.wait().unwrap().success());
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let first = repo.history(&runner).unwrap();
    assert_eq!(first.commits.len(), 500);
    let next = first.next_oid.as_deref().unwrap();
    let last = repo.history_page(&runner, 500, Some(next)).unwrap();
    assert_eq!(last.commits.len(), 2);
    assert_eq!(first.commits[499].parents, [last.commits[0].oid.clone()]);
    assert!(!last.truncated);
    assert!(repo.history_page(&runner, 1, Some(next)).is_err());

    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "new tip",
    ]);
    assert!(repo.history_page(&runner, 500, Some(next)).is_err());
}

#[test]
fn changed_paths_keep_direction_and_read_root_and_merge_parents() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("first file"), "one").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "first"]);
    let first = fixture.git(&["rev-parse", "HEAD"]);
    let first_tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    fs::rename(fixture.0.join("first file"), fixture.0.join("second file")).unwrap();
    fixture.git(&["add", "-A"]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "second"]);
    let second = fixture.git(&["rev-parse", "HEAD"]);
    let second_tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    let other_parent = fixture.git(&["commit-tree", &first_tree, "-m", "other parent"]);
    let merge = fixture.git(&[
        "commit-tree",
        &second_tree,
        "-p",
        &second,
        "-p",
        &other_parent,
        "-m",
        "merge",
    ]);

    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let root = repo.changed_paths(&runner, &first, None).unwrap();
    assert_eq!(
        (root[0].status, root[0].path.as_slice()),
        ('A', b"first file".as_slice())
    );
    let forward = repo.changed_paths(&runner, &second, Some(&first)).unwrap();
    assert_eq!(
        forward.iter().map(|file| file.status).collect::<Vec<_>>(),
        ['D', 'A']
    );
    let reverse = repo.changed_paths(&runner, &first, Some(&second)).unwrap();
    assert_eq!(
        reverse.iter().map(|file| file.status).collect::<Vec<_>>(),
        ['A', 'D']
    );
    assert!(repo
        .changed_paths(&runner, &merge, Some(&second))
        .unwrap()
        .is_empty());
    assert_eq!(
        repo.changed_paths(&runner, &merge, Some(&other_parent))
            .unwrap(),
        forward
    );
    assert!(repo
        .changed_paths(&runner, "--output=/tmp/gitdesk", Some(&first))
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), second);
}

#[test]
fn commit_patch_reads_one_literal_path_and_preserves_binary_and_crlf() {
    let fixture = Fixture::initialized();
    fixture.git(&["config", "core.autocrlf", "false"]);
    let special = "[ab] file";
    fs::write(fixture.0.join(special), b"before\r\n").unwrap();
    fs::write(fixture.0.join("a file"), b"neighbor\n").unwrap();
    fs::write(fixture.0.join("binary"), b"original\0").unwrap();
    fixture.git(&["add", "--", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "first"]);
    let first = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join(special), b"after\r\n").unwrap();
    fs::write(fixture.0.join("a file"), b"neighbor updated\n").unwrap();
    fs::write(fixture.0.join("binary"), b"changed\0").unwrap();
    fixture.git(&["add", "--", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "second"]);
    let second = fixture.git(&["rev-parse", "HEAD"]);

    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let changes = repo.changed_paths(&runner, &second, Some(&first)).unwrap();
    let index = changes
        .iter()
        .position(|file| file.path == special.as_bytes())
        .unwrap();
    let patch = repo
        .commit_patch(&runner, &second, Some(&first), index)
        .unwrap();
    assert!(patch.contains("-before\r\n+after\r\n"));
    assert!(!patch.contains("neighbor"));
    let binary = changes
        .iter()
        .position(|file| file.path == b"binary")
        .unwrap();
    assert!(repo
        .commit_patch(&runner, &second, Some(&first), binary)
        .unwrap()
        .contains("Binary files"));
    assert!(repo
        .commit_patch(&runner, &second, Some(&first), 100)
        .is_err());
}

#[test]
fn working_patch_separates_index_and_worktree_for_mixed_changes() {
    let fixture = Fixture::initialized();
    let path = fixture.0.join("[file] mixed");
    fs::write(&path, "base\n").unwrap();
    fixture.git(&["--literal-pathspecs", "add", "--", "[file] mixed"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let unborn = repo.snapshot(&runner).unwrap();
    assert!(repo
        .working_patch(&runner, &unborn.files[0], true)
        .unwrap()
        .contains("+base"));
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "base"]);

    fs::write(&path, "staged\n").unwrap();
    fixture.git(&["--literal-pathspecs", "add", "--", "[file] mixed"]);
    fs::write(&path, "unstaged\n").unwrap();
    fs::write(fixture.0.join("untracked"), "not in patch").unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let file = snapshot
        .files
        .iter()
        .find(|file| file.path == b"[file] mixed")
        .unwrap();
    let index = repo.working_patch(&runner, file, true).unwrap();
    let working = repo.working_patch(&runner, file, false).unwrap();
    assert!(index.contains("-base\n+staged\n"));
    assert!(!index.contains("unstaged"));
    assert!(working.contains("-staged\n+unstaged\n"));
    assert!(!working.contains("not in patch"));
    assert_eq!(snapshot, repo.snapshot(&runner).unwrap());
}

#[test]
fn untracked_previews_are_individual_bounded_and_do_not_stage_files() {
    let fixture = Fixture::initialized();
    fs::create_dir(fixture.0.join("new folder")).unwrap();
    fs::write(fixture.0.join("new folder/[file]"), b"hello\r\n").unwrap();
    fs::write(fixture.0.join("binary"), b"secret\0bytes").unwrap();
    fs::write(fixture.0.join("empty"), b"").unwrap();
    fs::write(fixture.0.join("large"), "line\n".repeat(5001)).unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let preview = |path: &[u8]| {
        let file = snapshot
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap();
        repo.working_patch(&runner, file, false)
    };
    let text = preview(b"new folder/[file]").unwrap();
    assert!(text.contains("+hello\r\n"));
    assert!(!text.contains("secret"));
    assert!(preview(b"binary").unwrap().contains("Binary files"));
    assert!(preview(b"empty").unwrap().contains("new file mode"));
    assert_eq!(preview(b"large").unwrap_err().kind, ErrorKind::OutputLimit);
    assert!(repo
        .working_patch(&runner, &snapshot.files[0], true)
        .is_err());
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    assert_eq!(snapshot, repo.snapshot(&runner).unwrap());
    // Exit code 1 remains an error for ordinary runner calls.
    assert!(runner
        .run(
            Some(&fixture.0),
            ["diff", "--no-index", "--", "/dev/null", "binary"],
            &Cancellation::default()
        )
        .is_err());
}

#[cfg(unix)]
#[test]
fn untracked_symlink_preview_reads_link_and_never_runs_filters() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join(".gitattributes"), "* filter=unsafe\n").unwrap();
    fixture.git(&["config", "filter.unsafe.clean", "touch FILTER_EXECUTED"]);
    fixture.git(&["config", "filter.unsafe.process", "touch FILTER_EXECUTED"]);
    fs::write(fixture.0.join("target"), "private target contents\n").unwrap();
    symlink("target", fixture.0.join("link")).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    for file in &snapshot.files {
        let patch = repo.working_patch(&runner, file, false).unwrap();
        if file.path == b"link" {
            assert!(patch.contains("120000"));
            assert!(patch.contains("+target"));
            assert!(!patch.contains("private target contents"));
        }
    }
    assert!(!fixture.0.join("FILTER_EXECUTED").exists());
}

#[test]
fn whitespace_option_filters_spacing_without_hiding_content_or_mutating_index() {
    let fixture = Fixture::initialized();
    fixture.git(&["config", "core.autocrlf", "false"]);
    let path = fixture.0.join("spaced file");
    fs::write(&path, "one two\nsame\n").unwrap();
    fixture.git(&["add", "--", "spaced file"]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "base"]);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(&path, "one   two \nsame\n").unwrap();
    fixture.git(&["add", "--", "spaced file"]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "spacing"]);
    let target = fixture.git(&["rev-parse", "HEAD"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    assert!(repo
        .commit_patch(&runner, &target, Some(&base), 0)
        .unwrap()
        .contains("@@"));
    assert!(repo
        .commit_patch_with_whitespace(&runner, &target, Some(&base), 0, true)
        .unwrap()
        .is_empty());
    assert!(repo
        .commit_patch_with_whitespace(&runner, &base, None, 0, true)
        .unwrap()
        .contains("+one two"));

    fs::write(&path, "one\ttwo\nsame\n").unwrap();
    fixture.git(&["add", "--", "spaced file"]);
    fs::write(&path, "one two\nchanged\n").unwrap();
    fs::write(fixture.0.join("new file"), "new content\n").unwrap();
    let before = fixture.git(&["ls-files", "--stage"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    let file = snapshot
        .files
        .iter()
        .find(|file| file.path == b"spaced file")
        .unwrap();
    assert!(repo
        .working_patch(&runner, file, true)
        .unwrap()
        .contains("@@"));
    assert!(repo
        .working_patch_with_whitespace(&runner, file, true, true)
        .unwrap()
        .is_empty());
    let filtered = repo
        .working_patch_with_whitespace(&runner, file, false, true)
        .unwrap();
    assert!(filtered.contains("-same\n+changed\n"));
    assert!(!filtered.contains("+one two"));
    let new = snapshot
        .files
        .iter()
        .find(|file| file.path == b"new file")
        .unwrap();
    assert!(repo
        .working_patch_with_whitespace(&runner, new, false, true)
        .unwrap()
        .contains("+new content"));
    assert_eq!(before, fixture.git(&["ls-files", "--stage"]));
    assert_eq!(snapshot, repo.snapshot(&runner).unwrap());
    assert_eq!(target, fixture.git(&["rev-parse", "HEAD"]));
}

fn staging_selection(snapshot: &Snapshot, paths: &[&[u8]]) -> Vec<usize> {
    paths
        .iter()
        .map(|path| {
            snapshot
                .files
                .iter()
                .position(|file| file.path == *path)
                .unwrap()
        })
        .collect()
}

#[test]
fn staging_single_new_file_and_unborn_unstage_preserve_worktree() {
    let fixture = Fixture::initialized();
    for name in ["[a] new", "a new"] {
        fs::write(fixture.0.join(name), name).unwrap();
    }
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &before,
        &staging_selection(&before, &[b"[a] new"]),
        true,
    )
    .unwrap();
    assert_eq!(fixture.git(&["ls-files"]), "[a] new");
    let staged = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &staged,
        &staging_selection(&staged, &[b"[a] new"]),
        false,
    )
    .unwrap();
    assert_eq!(fixture.git(&["ls-files"]), "");
    assert_eq!(fs::read(fixture.0.join("[a] new")).unwrap(), b"[a] new");
    assert_eq!(before, repo.snapshot(&runner).unwrap());
}

#[test]
fn staging_multiple_and_all_separate_mixed_edits_and_leave_head_untouched() {
    let fixture = Fixture::initialized();
    for name in ["one", "two", "neighbor"] {
        fs::write(fixture.0.join(name), "base\n").unwrap();
    }
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "base"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    for name in ["one", "two", "neighbor"] {
        fs::write(fixture.0.join(name), "edit\n").unwrap();
    }
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &before,
        &staging_selection(&before, &[b"one", b"two"]),
        true,
    )
    .unwrap();
    assert_eq!(
        fixture.git(&["diff", "--cached", "--name-only"]),
        "one\ntwo"
    );
    fs::write(fixture.0.join("one"), "later\n").unwrap();
    let mixed = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &mixed,
        &staging_selection(&mixed, &[b"one"]),
        false,
    )
    .unwrap();
    assert_eq!(fixture.git(&["diff", "--cached", "--name-only"]), "two");
    assert_eq!(fs::read(fixture.0.join("one")).unwrap(), b"later\n");
    let fresh = repo.snapshot(&runner).unwrap();
    let pending: Vec<_> = fresh
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.worktree != '.')
        .map(|(i, _)| i)
        .collect();
    repo.change_index(&runner, &fresh, &pending, true).unwrap();
    assert_eq!(
        fixture.git(&["diff", "--cached", "--name-only"]),
        "neighbor\none\ntwo"
    );
    let staged = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &staged,
        &(0..staged.files.len()).collect::<Vec<_>>(),
        false,
    )
    .unwrap();
    assert_eq!(fixture.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(fixture.0.join("neighbor")).unwrap(), b"edit\n");
}

#[test]
fn staging_renames_and_deletions_restore_both_index_paths_when_unstaged() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("old"), "rename contents\n").unwrap();
    fs::write(fixture.0.join("deleted"), "delete contents\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "base"]);
    fs::rename(fixture.0.join("old"), fixture.0.join("new")).unwrap();
    fs::remove_file(fixture.0.join("deleted")).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.change_index(
        &runner,
        &before,
        &(0..before.files.len()).collect::<Vec<_>>(),
        true,
    )
    .unwrap();
    let staged = repo.snapshot(&runner).unwrap();
    assert!(staged.files.iter().any(|file| file.index == 'R'));
    assert!(staged.files.iter().any(|file| file.index == 'D'));
    repo.change_index(
        &runner,
        &staged,
        &(0..staged.files.len()).collect::<Vec<_>>(),
        false,
    )
    .unwrap();
    assert_eq!(fixture.git(&["diff", "--cached", "--name-only"]), "");
    assert!(!fixture.0.join("old").exists());
    assert!(!fixture.0.join("deleted").exists());
    assert_eq!(
        fs::read(fixture.0.join("new")).unwrap(),
        b"rename contents\n"
    );
}

#[test]
fn staging_refuses_stale_invalid_and_locked_operations_without_index_changes() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("one"), "one").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let stale = repo.snapshot(&runner).unwrap();
    fs::write(fixture.0.join("two"), "two").unwrap();
    assert!(repo.change_index(&runner, &stale, &[0], true).is_err());
    let fresh = repo.snapshot(&runner).unwrap();
    assert!(repo.change_index(&runner, &fresh, &[], true).is_err());
    assert!(repo.change_index(&runner, &fresh, &[0, 999], true).is_err());
    assert!(repo.change_index(&runner, &fresh, &[0], false).is_err());
    fs::write(fixture.0.join(".git/index.lock"), "existing lock").unwrap();
    assert_eq!(
        repo.change_index(&runner, &fresh, &[0], true)
            .unwrap_err()
            .kind,
        ErrorKind::Locked
    );
    assert_eq!(
        fs::read(fixture.0.join(".git/index.lock")).unwrap(),
        b"existing lock"
    );
    assert_eq!(fixture.git(&["ls-files"]), "");
}

#[cfg(unix)]
#[test]
fn staging_never_runs_repository_filters_and_preserves_non_utf8_paths() {
    use std::os::unix::ffi::OsStringExt;
    let fixture = Fixture::initialized();
    let name = std::ffi::OsString::from_vec(b"raw-\xff".to_vec());
    fs::write(fixture.0.join(&name), "content").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.change_index(&runner, &before, &[0], true).unwrap();
    let staged = repo.snapshot(&runner).unwrap();
    assert_eq!(staged.files[0].path, b"raw-\xff");
    repo.change_index(&runner, &staged, &[0], false).unwrap();
    fs::write(fixture.0.join(".gitattributes"), "* filter=unsafe\n").unwrap();
    fixture.git(&["config", "filter.unsafe.clean", "touch FILTER_EXECUTED"]);
    let fresh = repo.snapshot(&runner).unwrap();
    assert_eq!(
        repo.change_index(&runner, &fresh, &[0], true)
            .unwrap_err()
            .kind,
        ErrorKind::UntrustedConfiguration
    );
    assert!(!fixture.0.join("FILTER_EXECUTED").exists());
    assert_eq!(fixture.git(&["ls-files"]), "");
}

#[test]
fn reviewed_commit_creates_exact_root_tree_message_and_identity_without_staging_more() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "staged\n").unwrap();
    fixture.git(&["add", "--", "file"]);
    fs::write(fixture.0.join("file"), "unstaged\n").unwrap();
    fs::write(fixture.0.join("new"), "untracked\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo
        .prepare_commit(&runner, "  First commit  ", "Details\r\nSecond line")
        .unwrap();
    assert_eq!(plan.parent, None);
    assert_eq!(plan.message, "First commit\n\nDetails\nSecond line");
    assert_eq!(plan.files, vec![b"file".to_vec()]);
    let index = fixture.git(&["ls-files", "--stage"]);
    let oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(oid, fixture.git(&["rev-parse", "HEAD"]));
    assert_eq!(plan.tree, fixture.git(&["rev-parse", "HEAD^{tree}"]));
    assert_eq!(plan.message, fixture.git(&["log", "-1", "--format=%B"]));
    assert_eq!(
        plan.author,
        fixture.git(&["log", "-1", "--format=%an <%ae>"])
    );
    assert_eq!(
        plan.committer,
        fixture.git(&["log", "-1", "--format=%cn <%ce>"])
    );
    assert_eq!(fixture.git(&["show", "HEAD:file"]), "staged");
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"unstaged\n");
    assert_eq!(fs::read(fixture.0.join("new")).unwrap(), b"untracked\n");
    assert_eq!(index, fixture.git(&["ls-files", "--stage"]));
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
}

#[test]
fn reviewed_commit_appends_one_parent_and_refuses_index_head_and_identity_changes() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "base").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "base"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join("file"), "reviewed").unwrap();
    fixture.git(&["add", "."]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo.prepare_commit(&runner, "Next", "").unwrap();
    fs::write(fixture.0.join("file"), "changed after review").unwrap();
    fixture.git(&["add", "."]);
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    let plan = repo.prepare_commit(&runner, "Next", "").unwrap();
    fixture.git(&["config", "user.name", "Changed author"]);
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    fixture.git(&["config", "user.name", "Fixture"]);
    let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    let external = fixture.git(&["commit-tree", &tree, "-p", &head, "-m", "external"]);
    fixture.git(&["update-ref", "HEAD", &external, &head]);
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(external, fixture.git(&["rev-parse", "HEAD"]));
    fixture.git(&["update-ref", "HEAD", &head, &external]);
    let plan = repo.prepare_commit(&runner, "Next", "").unwrap();
    let oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD^"]));
    assert_eq!(oid, fixture.git(&["rev-parse", "HEAD"]));
    assert_eq!(fixture.git(&["rev-list", "--count", "HEAD"]), "2");
}

#[test]
fn commit_validation_refuses_empty_invalid_messages_signing_and_active_operations() {
    let fixture = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    assert!(repo.prepare_commit(&runner, "Nothing staged", "").is_err());
    fs::write(fixture.0.join("file"), "content").unwrap();
    fixture.git(&["add", "."]);
    for (summary, body) in [
        (" ", ""),
        ("two\nlines", ""),
        ("nul\0", ""),
        ("valid", "nul\0"),
    ] {
        assert!(repo.prepare_commit(&runner, summary, body).is_err());
    }
    assert!(repo.prepare_commit(&runner, &"x".repeat(201), "").is_err());
    assert!(repo
        .prepare_commit(&runner, "valid", &"x".repeat(16001))
        .is_err());
    fixture.git(&["config", "commit.gpgsign", "true"]);
    assert!(repo.prepare_commit(&runner, "Signing", "").is_err());
    fixture.git(&["config", "commit.gpgsign", "false"]);
    fs::write(repo.git_dir.join("CHERRY_PICK_HEAD"), "a".repeat(40)).unwrap();
    assert!(repo
        .prepare_commit(&runner, "Active operation", "")
        .is_err());
    assert!(repo.snapshot(&runner).unwrap().head.is_none());
    assert_eq!(fixture.git(&["show", ":file"]), "content");
}

#[cfg(unix)]
#[test]
fn reviewed_commit_does_not_execute_hooks_or_signing_tools() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "content").unwrap();
    fixture.git(&["add", "."]);
    let hook = fixture.0.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\ntouch HOOK_EXECUTED\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo.prepare_commit(&runner, "Safe commit", "").unwrap();
    repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert!(!fixture.0.join("HOOK_EXECUTED").exists());
    assert_eq!(fixture.git(&["rev-list", "--count", "HEAD"]), "1");
}

#[test]
fn commit_template_loads_effective_local_path_and_strips_configured_comments() {
    let fixture = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    fixture.git(&["config", "commit.template", ""]);
    assert!(repo.commit_template(&runner).unwrap().is_none());
    fs::write(
        fixture.0.join(".git/template"),
        "# help\r\nTemplate title\r\n\r\nTemplate body\r\n# footer help\r\n",
    )
    .unwrap();
    fixture.git(&["config", "commit.template", ".git/template"]);
    let before = repo.snapshot(&runner).unwrap();
    let template = repo.commit_template(&runner).unwrap().unwrap();
    assert_eq!(template.scope, "local");
    assert_eq!(template.text, "Template title\n\nTemplate body");
    fixture.git(&["config", "core.commentString", ";;"]);
    fs::write(
        fixture.0.join(".git/template"),
        ";; help\nTitle\n\n# literal\n",
    )
    .unwrap();
    assert_eq!(
        repo.commit_template(&runner).unwrap().unwrap().text,
        "Title\n\n# literal"
    );
    assert_eq!(before, repo.snapshot(&runner).unwrap());
}

#[test]
fn commit_template_refuses_missing_binary_oversized_and_external_local_files() {
    let fixture = Fixture::initialized();
    let outside = Fixture::new();
    fs::write(outside.0.join("private"), "must not load").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    fixture.git(&[
        "config",
        "commit.template",
        outside.0.join("private").to_str().unwrap(),
    ]);
    assert!(repo.commit_template(&runner).is_err());
    fixture.git(&["config", "commit.template", ".git/template"]);
    assert!(repo.commit_template(&runner).is_err());
    fs::write(fixture.0.join(".git/template"), b"binary\0").unwrap();
    assert!(repo.commit_template(&runner).is_err());
    fs::write(fixture.0.join(".git/template"), b"invalid\xff").unwrap();
    assert!(repo.commit_template(&runner).is_err());
    fs::write(fixture.0.join(".git/template"), "a".repeat(16_385)).unwrap();
    assert!(repo.commit_template(&runner).is_err());
    fixture.git(&["config", "commit.template", ".git"]);
    assert!(repo.commit_template(&runner).is_err());
    assert!(repo.snapshot(&runner).unwrap().head.is_none());
}

#[test]
fn coauthor_validation_prevents_trailer_injection_and_deduplicates_footer() {
    use gitdesk_core::commits::{coauthored_body, CoAuthor};
    let author = |name: &str, email: &str| CoAuthor {
        name: name.into(),
        email: email.into(),
    };
    for invalid in [
        author("", "a@b"),
        author("Name\nInjected: x", "a@b"),
        author("\nName", "a@b"),
        author("Name", "a@b\n"),
        author("Name <x>", "a@b"),
        author("Name", "a@b\nInjected: x"),
        author("Name", "no email"),
        author("Name", "a@@b"),
    ] {
        assert!(coauthored_body("Body", &[invalid]).is_err());
    }
    let authors = [
        author("អ្នកសរសេរ", "name@example.com"),
        author("Duplicate", "NAME@example.com"),
    ];
    let body = coauthored_body(
        "Body\r\n\r\nSigned-off-by: Tester <t@example.com>\r\n",
        &authors,
    )
    .unwrap();
    assert_eq!(
        body,
        "Body\n\nSigned-off-by: Tester <t@example.com>\nCo-authored-by: អ្នកសរសេរ <name@example.com>"
    );
    assert_eq!(coauthored_body(&body, &authors).unwrap(), body);
    assert!(coauthored_body(
        "",
        &(0..21)
            .map(|i| author("Name", &format!("{i}@example.com")))
            .collect::<Vec<_>>()
    )
    .is_err());
    assert!(coauthored_body(&"x".repeat(15999), &[author("Name", "n@example.com")]).is_err());
}

#[test]
fn reviewed_coauthors_survive_exact_commit_without_running_trailer_commands() {
    use gitdesk_core::commits::CoAuthor;
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "content").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&[
        "config",
        "trailer.co-authored-by.command",
        "touch TRAILER_EXECUTED",
    ]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo
        .prepare_coauthored_commit(
            &runner,
            "Coauthored",
            "Description",
            &[CoAuthor {
                name: "Second Author".into(),
                email: "second@example.com".into(),
            }],
        )
        .unwrap();
    assert_eq!(
        plan.message,
        "Coauthored\n\nDescription\n\nCo-authored-by: Second Author <second@example.com>"
    );
    repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(fixture.git(&["log", "-1", "--format=%B"]), plan.message);
    assert_eq!(
        fixture.git(&[
            "log",
            "-1",
            "--format=%(trailers:key=Co-authored-by,valueonly)"
        ]),
        "Second Author <second@example.com>"
    );
    assert!(!fixture.0.join("TRAILER_EXECUTED").exists());
}

#[test]
fn amend_root_message_preserves_author_date_tree_and_recovery_without_extra_parent() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "committed\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--author",
        "Original Author <original@example.com>",
        "--date=2000-01-01T07:00:00+0700",
        "-m",
        "Original",
    ]);
    let old = fixture.git(&["rev-parse", "HEAD"]);
    let author = fixture.git(&["log", "-1", "--format=%an <%ae> %at %ai"]);
    let tree = fixture.git(&["rev-parse", "HEAD^{tree}"]);
    fs::write(fixture.0.join("file"), "unstaged\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let source = repo.amend_source(&runner).unwrap();
    assert_eq!(source.oid, old);
    assert_eq!(source.message, "Original");
    let plan = repo.prepare_amend(&runner, "Corrected", "Details").unwrap();
    assert!(plan.amend);
    assert!(plan.parents.is_empty());
    assert_eq!(plan.parent.as_deref(), Some(old.as_str()));
    let index = fixture.git(&["ls-files", "--stage"]);
    let oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_ne!(oid, old);
    assert_eq!(tree, fixture.git(&["rev-parse", "HEAD^{tree}"]));
    assert_eq!(
        author,
        fixture.git(&["log", "-1", "--format=%an <%ae> %at %ai"])
    );
    assert_eq!(fixture.git(&["log", "-1", "--format=%P"]), "");
    assert_eq!(
        fixture.git(&["log", "-1", "--format=%B"]),
        "Corrected\n\nDetails"
    );
    assert_eq!(index, fixture.git(&["ls-files", "--stage"]));
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"unstaged\n");
    assert_eq!(
        fixture.git(&["rev-parse", &format!("refs/gitdesk/recovery/amend/{old}")]),
        old
    );
    let history = repo.history(&runner).unwrap();
    assert_eq!(history.commits.len(), 1);
    assert_eq!(history.commits[0].oid, oid);
}

#[test]
fn amend_includes_only_reviewed_index_changes_and_keeps_original_parent() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Base"]);
    let parent = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join("file"), "original\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Latest"]);
    let old = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join("file"), "staged amendment\n").unwrap();
    fixture.git(&["add", "."]);
    fs::write(fixture.0.join("file"), "unstaged edit\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo.prepare_amend(&runner, "Latest", "").unwrap();
    let oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(fixture.git(&["rev-parse", "HEAD^"]), parent);
    assert_eq!(fixture.git(&["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(fixture.git(&["show", "HEAD:file"]), "staged amendment");
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"unstaged edit\n"
    );
    assert_eq!(fixture.git(&["diff", "--cached", "--name-only"]), "");
    assert_ne!(oid, old);
}

#[test]
fn amend_preserves_all_ordered_merge_parents() {
    let fixture = Fixture::initialized();
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "Base",
    ]);
    fixture.git(&["checkout", "-b", "other"]);
    fs::write(fixture.0.join("other"), "other").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Other"]);
    fixture.git(&["checkout", "main"]);
    fs::write(fixture.0.join("main"), "main").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Main"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "merge",
        "--no-ff",
        "other",
        "-m",
        "Merge",
    ]);
    let parents = fixture.git(&["log", "-1", "--format=%P"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo
        .prepare_amend(&runner, "Correct merge message", "")
        .unwrap();
    assert_eq!(plan.parents.len(), 2);
    repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(parents, fixture.git(&["log", "-1", "--format=%P"]));
}

#[test]
fn amend_refuses_unborn_noop_stale_reviews_and_recovery_ref_collision() {
    let fixture = Fixture::initialized();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    assert!(repo.prepare_amend(&runner, "None", "").is_err());
    assert!(repo.amend_source(&runner).is_err());
    fs::write(fixture.0.join("file"), "content").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Original"]);
    assert!(repo.prepare_amend(&runner, "Original", "").is_err());
    let plan = repo.prepare_amend(&runner, "Corrected", "").unwrap();
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "External",
    ]);
    let external = fixture.git(&["rev-parse", "HEAD"]);
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(external, fixture.git(&["rev-parse", "HEAD"]));
    let fresh = repo.prepare_amend(&runner, "Updated", "").unwrap();
    let old = fresh.parent.as_deref().unwrap();
    let previous = fixture.git(&["rev-parse", "HEAD^"]);
    let recovery = format!("refs/gitdesk/recovery/amend/{old}");
    fixture.git(&["update-ref", &recovery, &previous]);
    assert!(repo.create_reviewed_commit(&runner, &fresh).is_err());
    assert_eq!(previous, fixture.git(&["rev-parse", &recovery]));
    assert_eq!(external, fixture.git(&["rev-parse", "HEAD"]));
}

fn branch_index(snapshot: &Snapshot, name: &[u8]) -> usize {
    snapshot
        .references
        .iter()
        .position(|reference| reference.name == name)
        .unwrap()
}
fn branch_fixture() -> (Fixture, GitRunner, Repository, String, String) {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Base"]);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join("file"), "next\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Next"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    (fixture, runner, repo, base, head)
}
#[test]
fn branch_creation_uses_exact_commit_without_switching_or_touching_dirty_files() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "local edit\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.create_branch(&runner, &before, "feature/new", &base, false)
        .unwrap();
    assert_eq!(base, fixture.git(&["rev-parse", "refs/heads/feature/new"]));
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    assert_eq!(fixture.git(&["symbolic-ref", "--short", "HEAD"]), "main");
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"local edit\n");
    let after = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_branch(&runner, &after, "feature/new", &base, false)
        .is_err());
    assert!(repo
        .create_branch(&runner, &before, "stale", &base, false)
        .is_err());
    for name in ["--force", "bad name", "@{-1}", "../escape", "HEAD"] {
        assert!(repo
            .create_branch(&runner, &after, name, &base, false)
            .is_err());
    }
    assert!(repo
        .create_branch(&runner, &after, "invalid-start", "HEAD", false)
        .is_err());
    assert_eq!(after, repo.snapshot(&runner).unwrap());
}
#[test]
fn branch_create_and_switch_carries_compatible_local_changes() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "local edit\n").unwrap();
    fs::write(fixture.0.join("new"), "untracked\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = fixture.git(&["ls-files", "--stage"]);
    repo.create_branch(&runner, &before, "feature/switch", &head, true)
        .unwrap();
    assert_eq!(
        fixture.git(&["symbolic-ref", "--short", "HEAD"]),
        "feature/switch"
    );
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"local edit\n");
    assert_eq!(fs::read(fixture.0.join("new")).unwrap(), b"untracked\n");
    assert_eq!(index, fixture.git(&["ls-files", "--stage"]));
}
#[test]
fn branch_switch_and_create_switch_refuse_tracked_overwrites_without_creating_branch() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["branch", "target", &base]);
    fs::write(fixture.0.join("file"), "keep local\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .switch_branch(
            &runner,
            &before,
            branch_index(&before, b"refs/heads/target")
        )
        .is_err());
    assert!(repo
        .create_branch(&runner, &before, "failed-switch", &base, true)
        .is_err());
    assert_eq!(before, repo.snapshot(&runner).unwrap());
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"keep local\n");
}
#[test]
fn branch_switch_refuses_untracked_overwrite_then_succeeds_without_losing_other_files() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fs::write(fixture.0.join("collision"), "tracked target\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Target file"]);
    fixture.git(&["branch", "target"]);
    fixture.git(&["checkout", "-b", "source", &head]);
    fs::write(fixture.0.join("collision"), "untracked local\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .switch_branch(
            &runner,
            &before,
            branch_index(&before, b"refs/heads/target")
        )
        .is_err());
    assert_eq!(
        fs::read(fixture.0.join("collision")).unwrap(),
        b"untracked local\n"
    );
    // Move only the fixture's colliding file, preserving its bytes.
    fs::rename(fixture.0.join("collision"), fixture.0.join("saved-local")).unwrap();
    let fresh = repo.snapshot(&runner).unwrap();
    repo.switch_branch(&runner, &fresh, branch_index(&fresh, b"refs/heads/target"))
        .unwrap();
    assert_eq!(fixture.git(&["symbolic-ref", "--short", "HEAD"]), "target");
    assert_eq!(
        fs::read(fixture.0.join("saved-local")).unwrap(),
        b"untracked local\n"
    );
    assert_eq!(
        fs::read(fixture.0.join("collision")).unwrap(),
        b"tracked target\n"
    );
}
#[test]
fn branch_switch_refuses_other_worktree_and_active_operation() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let other = Fixture::new();
    fixture.git(&["branch", "in-use"]);
    fixture.git(&["worktree", "add", other.0.to_str().unwrap(), "in-use"]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .switch_branch(
            &runner,
            &before,
            branch_index(&before, b"refs/heads/in-use")
        )
        .is_err());
    fs::write(repo.git_dir.join("CHERRY_PICK_HEAD"), &head).unwrap();
    let fresh = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_branch(&runner, &fresh, "during-operation", &head, false)
        .is_err());
    assert_eq!(head, fixture.git(&["rev-parse", "HEAD"]));
}
#[cfg(unix)]
#[test]
fn branch_switch_never_executes_checkout_hooks_or_content_filters() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, _, head) = branch_fixture();
    let hook = repo.git_dir.join("hooks/post-checkout");
    fs::write(&hook, "#!/bin/sh\ntouch HOOK_EXECUTED\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.git(&["config", "filter.unsafe.smudge", "touch FILTER_EXECUTED"]);
    let before = repo.snapshot(&runner).unwrap();
    repo.create_branch(&runner, &before, "safe-ref", &head, false)
        .unwrap();
    let fresh = repo.snapshot(&runner).unwrap();
    assert_eq!(
        repo.switch_branch(
            &runner,
            &fresh,
            branch_index(&fresh, b"refs/heads/safe-ref")
        )
        .unwrap_err()
        .kind,
        ErrorKind::UntrustedConfiguration
    );
    assert!(!fixture.0.join("FILTER_EXECUTED").exists());
    fixture.git(&["config", "--unset", "filter.unsafe.smudge"]);
    let fresh = repo.snapshot(&runner).unwrap();
    repo.switch_branch(
        &runner,
        &fresh,
        branch_index(&fresh, b"refs/heads/safe-ref"),
    )
    .unwrap();
    assert!(!fixture.0.join("HOOK_EXECUTED").exists());
}
#[cfg(unix)]
#[test]
fn branch_switch_resolves_non_utf8_reference_bytes_without_display_name_roundtrip() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let (fixture, runner, repo, _, head) = branch_fixture();
    let name = b"refs/heads/raw-\xff";
    let args = vec![
        std::ffi::OsString::from("update-ref"),
        std::ffi::OsString::from_vec(name.to_vec()),
        head.into(),
    ];
    runner
        .run(Some(&fixture.0), args, &Cancellation::default())
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.switch_branch(&runner, &before, branch_index(&before, name))
        .unwrap();
    let raw = runner
        .run(
            Some(&fixture.0),
            ["symbolic-ref", "HEAD"],
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(
        raw.strip_suffix(b"\n").unwrap(),
        std::ffi::OsStr::from_bytes(name).as_bytes()
    );
    let oid = fixture.git(&["rev-parse", "HEAD"]);
    for alias in ["-", "@", "HEAD"] {
        let full = format!("refs/heads/{alias}");
        fixture.git(&["update-ref", &full, &oid]);
        let fresh = repo.snapshot(&runner).unwrap();
        assert!(repo
            .switch_branch(&runner, &fresh, branch_index(&fresh, full.as_bytes()))
            .is_err());
    }
    let current = runner
        .run(
            Some(&fixture.0),
            ["symbolic-ref", "HEAD"],
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(current, raw);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_external_edits_refresh_diff_with_unchanged_status_and_idle_reads_stay_quiet() {
    use gitdesk_core::{coordination::SnapshotCache, watch::RepositoryWatch};
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "base\n").unwrap();
    fixture.git(&["add", "file"]);
    fixture.git(&["commit", "-m", "base"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let mut watch = RepositoryWatch::new(&repo.root, &repo.git_dir, &repo.common_dir);
    let mut cache = SnapshotCache::new(8);
    let (clean, _) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    assert!(
        !watch.changed().unwrap(),
        "read-only status must not cause its own refresh loop"
    );
    let (idle, changed) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    assert!(!changed);
    assert_eq!(idle.generation, clean.generation);
    fs::write(fixture.0.join("file"), "first edit\n").unwrap();
    assert!(watch.changed().unwrap());
    cache.invalidate_common(&repo.common_dir);
    let (first, _) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    watch.rebuild();
    fs::write(fixture.0.join("file"), "second edit\n").unwrap();
    assert!(watch.changed().unwrap());
    let second_status = repo.snapshot(&runner).unwrap();
    assert_eq!(
        first.snapshot, second_status,
        "status alone cannot detect edits to an already modified file"
    );
    cache.invalidate_common(&repo.common_dir);
    let (second, changed) = cache.observe(&repo, second_status);
    assert!(changed);
    assert!(second.generation > first.generation);
    assert_eq!(second.snapshot.head, first.snapshot.head);
    assert_eq!(second.snapshot.references, first.snapshot.references);
    let patch = repo
        .working_patch(&runner, &second.snapshot.files[0], false)
        .unwrap();
    assert!(patch.contains("+second edit"));
    assert!(!patch.contains("+first edit"));
    fixture.git(&["add", "--", "file"]);
    assert!(watch.changed().unwrap());
    cache.invalidate_common(&repo.common_dir);
    let (staged, _) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    assert_eq!(staged.snapshot.files[0].index, 'M');
    fixture.git(&["restore", "--staged", "--", "file"]);
    assert!(watch.changed().unwrap());
    cache.invalidate_common(&repo.common_dir);
    let (unstaged, _) = cache.observe(&repo, repo.snapshot(&runner).unwrap());
    assert_eq!(unstaged.snapshot.files[0].worktree, 'M');
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"second edit\n");
}

#[test]
fn branch_rename_preserves_dirty_files_oid_upstream_and_current_head() {
    let f = Fixture::initialized();
    fs::write(f.0.join("file"), "base\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["config", "branch.main.remote", "origin"]);
    f.git(&["config", "branch.main.merge", "refs/heads/main"]);
    fs::write(f.0.join("file"), "dirty\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let index = snapshot
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/main")
        .unwrap();
    repo.rename_branch(&runner, &snapshot, index, "feature/renamed")
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, snapshot.head);
    assert_eq!(after.files, snapshot.files);
    assert_eq!(after.branch, "feature/renamed");
    assert_eq!(fs::read(f.0.join("file")).unwrap(), b"dirty\n");
    assert_eq!(
        f.git(&["config", "branch.feature/renamed.remote"]),
        "origin"
    );
    assert_eq!(
        f.git(&["config", "branch.feature/renamed.merge"]),
        "refs/heads/main"
    );
    assert_eq!(
        f.git(&["reflog", "show", "--format=%gs", "feature/renamed"])
            .lines()
            .next()
            .unwrap(),
        "Branch: renamed refs/heads/main to refs/heads/feature/renamed"
    );
    assert!(repo
        .rename_branch(&runner, &snapshot, index, "stale")
        .is_err());
    let index = after.references.iter().position(|r| r.current).unwrap();
    for name in ["feature/renamed", "--force", "bad name", "../bad"] {
        assert!(repo.rename_branch(&runner, &after, index, name).is_err());
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), after);
}

#[test]
fn rename_noncurrent_branch_refuses_other_worktree_and_existing_target() {
    let f = Fixture::initialized();
    fs::write(f.0.join("file"), "base").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["branch", "topic"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let index = snapshot
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/topic")
        .unwrap();
    assert!(repo
        .rename_branch(&runner, &snapshot, index, "main")
        .is_err());
    repo.rename_branch(&runner, &snapshot, index, "topic-renamed")
        .unwrap();
    assert_eq!(f.git(&["branch", "--show-current"]), "main");
    let linked = f.0.join("linked");
    f.git(&["worktree", "add", linked.to_str().unwrap(), "topic-renamed"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    let index = snapshot
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/topic-renamed")
        .unwrap();
    assert!(repo
        .rename_branch(&runner, &snapshot, index, "other")
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), snapshot);
}

#[test]
fn branch_upstream_is_set_and_removed_without_moving_refs_or_working_files() {
    let f = Fixture::initialized();
    let remote = Fixture::new();
    remote.git(&["init", "--bare", "-b", "main"]);
    fs::write(f.0.join("file"), "base\n").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["remote", "add", "origin", remote.0.to_str().unwrap()]);
    f.git(&["push", "origin", "main"]);
    f.git(&["branch", "topic"]);
    f.git(&["push", "origin", "main:topic"]);
    f.git(&["fetch", "origin"]);
    fs::write(f.0.join("file"), "dirty worktree\n").unwrap();

    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let local = branch_index(&before, b"refs/heads/topic");
    let remote_index = branch_index(&before, b"refs/remotes/origin/topic");
    repo.set_branch_upstream(&runner, &before, local, remote_index)
        .unwrap();
    let configured = repo.snapshot(&runner).unwrap();
    assert_eq!(configured.head, before.head);
    assert_eq!(configured.files, before.files);
    assert_eq!(
        configured.references[branch_index(&configured, b"refs/heads/topic")]
            .upstream
            .as_deref(),
        Some(b"refs/remotes/origin/topic".as_slice())
    );
    assert_eq!(f.git(&["config", "--get", "branch.topic.remote"]), "origin");
    assert_eq!(
        f.git(&["config", "--get", "branch.topic.merge"]),
        "refs/heads/topic"
    );
    assert!(
        repo.unset_branch_upstream(&runner, &before, local).is_err(),
        "stale snapshot must not clear a newly configured upstream"
    );

    let local = branch_index(&configured, b"refs/heads/topic");
    repo.unset_branch_upstream(&runner, &configured, local)
        .unwrap();
    let cleared = repo.snapshot(&runner).unwrap();
    assert_eq!(cleared.head, before.head);
    assert_eq!(cleared.files, before.files);
    assert!(
        cleared.references[branch_index(&cleared, b"refs/heads/topic")]
            .upstream
            .is_none()
    );
    assert_eq!(fs::read(f.0.join("file")).unwrap(), b"dirty worktree\n");
}

#[test]
fn branch_upstream_rejects_nonremote_and_stale_reference_selections() {
    let (f, runner, repo, _, _) = branch_fixture();
    f.git(&["branch", "topic"]);
    let before = repo.snapshot(&runner).unwrap();
    let local = branch_index(&before, b"refs/heads/topic");
    assert!(repo
        .set_branch_upstream(&runner, &before, local, local)
        .is_err());
    f.git(&["branch", "outside-change"]);
    assert!(repo.unset_branch_upstream(&runner, &before, local).is_err());
}

#[test]
fn delete_merged_local_branch_requires_confirmation_and_preserves_dirty_index_worktree() {
    let f = Fixture::initialized();
    fs::write(f.0.join("file"), "base").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["branch", "done"]);
    fs::write(f.0.join("file"), "staged").unwrap();
    f.git(&["add", "file"]);
    fs::write(f.0.join("file"), "working").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    let index = snapshot
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/done")
        .unwrap();
    assert!(repo
        .delete_branch(&runner, &snapshot, index, false)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), snapshot);
    repo.delete_branch(&runner, &snapshot, index, true).unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, snapshot.head);
    assert_eq!(after.branch, snapshot.branch);
    assert_eq!(after.files, snapshot.files);
    assert!(!after
        .references
        .iter()
        .any(|r| r.name == b"refs/heads/done"));
    assert_eq!(f.git(&["show", ":file"]), "staged");
    assert_eq!(fs::read(f.0.join("file")).unwrap(), b"working");
}

#[test]
fn delete_refuses_unmerged_current_other_worktree_and_stale_branch() {
    let f = Fixture::initialized();
    fs::write(f.0.join("file"), "base").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "base"]);
    f.git(&["switch", "-c", "topic"]);
    fs::write(f.0.join("file"), "unique").unwrap();
    f.git(&["add", "."]);
    f.git(&["commit", "-m", "unique"]);
    f.git(&["switch", "main"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &f.0).unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    for name in [
        b"refs/heads/main".as_slice(),
        b"refs/heads/topic".as_slice(),
    ] {
        let index = snapshot
            .references
            .iter()
            .position(|r| r.name == name)
            .unwrap();
        assert!(repo.delete_branch(&runner, &snapshot, index, true).is_err());
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), snapshot);
    f.git(&["branch", "linked-branch"]);
    let linked = f.0.join("linked");
    f.git(&["worktree", "add", linked.to_str().unwrap(), "linked-branch"]);
    let snapshot = repo.snapshot(&runner).unwrap();
    let index = snapshot
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/linked-branch")
        .unwrap();
    assert!(repo.delete_branch(&runner, &snapshot, index, true).is_err());
    f.git(&["branch", "external"]);
    assert!(repo.delete_branch(&runner, &snapshot, index, true).is_err());
    assert_eq!(
        f.git(&["rev-parse", "topic"]),
        snapshot
            .references
            .iter()
            .find(|r| r.name == b"refs/heads/topic")
            .unwrap()
            .oid
            .as_ref()
            .unwrap()
            .as_str()
    );
}

#[test]
fn detached_checkout_requires_confirmation_and_preserves_dirty_overwrites() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .checkout_commit(&runner, &before, &base, false)
        .is_err());
    assert!(repo
        .checkout_commit(&runner, &before, "HEAD", true)
        .is_err());
    fs::write(fixture.0.join("file"), "local edit\n").unwrap();
    let dirty = repo.snapshot(&runner).unwrap();
    assert!(repo.checkout_commit(&runner, &dirty, &base, true).is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "local edit\n"
    );
    fs::write(fixture.0.join("file"), "next\n").unwrap();
    let clean = repo.snapshot(&runner).unwrap();
    repo.checkout_commit(&runner, &clean, &base, true).unwrap();
    let detached = repo.snapshot(&runner).unwrap();
    assert_eq!(detached.branch, "(detached)");
    assert_eq!(detached.head.as_deref(), Some(base.as_str()));
    repo.create_branch(&runner, &detached, "keep-detached", &base, true)
        .unwrap();
    assert_eq!(repo.snapshot(&runner).unwrap().branch, "keep-detached");
}

#[test]
fn remote_configuration_roundtrip_stale_handles_and_removal_preserve_work() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, _, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    let url = bare.0.to_str().unwrap();
    let empty = repo.remotes(&runner).unwrap();
    assert!(empty.entries.is_empty());
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url,
        },
    )
    .unwrap();
    let listed = repo.remotes(&runner).unwrap();
    assert_eq!(listed.entries[0].name, "origin");
    assert_eq!(listed.entries[0].url, url);
    assert!(listed.entries[0].editable);
    assert!(repo
        .change_remote(
            &runner,
            &empty.revision,
            RemoteChange::Add { name: "other", url }
        )
        .is_err());
    assert!(repo
        .change_remote(
            &runner,
            &listed.revision,
            RemoteChange::Add {
                name: "origin",
                url
            }
        )
        .is_err());
    let remote = &listed.entries[0];
    fs::write(fixture.0.join("file"), "dirty\n").unwrap();
    let dirty = repo.snapshot(&runner).unwrap();
    repo.change_remote(
        &runner,
        &listed.revision,
        RemoteChange::Edit {
            handle: &remote.handle,
            url: "https://example.test/team/new.git",
        },
    )
    .unwrap();
    let edited = repo.remotes(&runner).unwrap();
    assert_eq!(edited.entries[0].url, "https://example.test/team/new.git");
    assert!(repo
        .change_remote(
            &runner,
            &edited.revision,
            RemoteChange::Remove {
                handle: &remote.handle,
                confirmed: true
            }
        )
        .is_err());
    let handle = &edited.entries[0].handle;
    assert!(repo
        .change_remote(
            &runner,
            &edited.revision,
            RemoteChange::Remove {
                handle,
                confirmed: false
            }
        )
        .is_err());
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    repo.change_remote(
        &runner,
        &edited.revision,
        RemoteChange::Remove {
            handle,
            confirmed: true,
        },
    )
    .unwrap();
    assert!(repo.remotes(&runner).unwrap().entries.is_empty());
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(dirty.head, after.head);
    assert_eq!(dirty.branch, after.branch);
    assert_eq!(dirty.files, after.files);
    assert!(!after
        .references
        .iter()
        .any(|r| r.name.starts_with(b"refs/remotes/origin/")));
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "dirty\n"
    );
}

#[test]
fn remote_configuration_rejects_injection_credentials_and_ambiguous_edits() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, _, _) = branch_fixture();
    let empty = repo.remotes(&runner).unwrap();
    for (name, url) in [
        ("--bad", "/tmp/repo"),
        ("a.b", "/tmp/repo"),
        ("safe", "ext::touch /tmp/marker"),
        ("safe", "https://token@example.test/repo"),
        ("safe", "ssh://user:password@example.test/repo"),
        ("safe", "https://example.test/repo?token=secret"),
        ("safe", "bad\nurl"),
    ] {
        assert!(repo
            .change_remote(&runner, &empty.revision, RemoteChange::Add { name, url })
            .is_err());
    }
    fixture.git(&["remote", "add", "origin", "https://token@example.test/repo"]);
    let hidden = repo.remotes(&runner).unwrap();
    assert!(!hidden.entries[0].url.contains("token@"));
    assert!(!hidden.entries[0].editable);
    fixture.git(&["remote", "set-url", "origin", "https://example.test/repo"]);
    fixture.git(&[
        "remote",
        "set-url",
        "--add",
        "origin",
        "https://example.test/second",
    ]);
    let multiple = repo.remotes(&runner).unwrap();
    assert!(!multiple.entries[0].editable);
    assert!(repo
        .change_remote(
            &runner,
            &multiple.revision,
            RemoteChange::Edit {
                handle: &multiple.entries[0].handle,
                url: "/tmp/other"
            }
        )
        .is_err());
}

#[test]
fn remote_custom_refspec_and_inherited_configuration_are_not_rewritten() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, _, _) = branch_fixture();
    fixture.git(&["remote", "add", "origin", "https://example.test/repo"]);
    fixture.git(&[
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/heads/*",
    ]);
    let custom = repo.remotes(&runner).unwrap();
    assert!(!custom.entries[0].editable);
    assert!(repo
        .change_remote(
            &runner,
            &custom.revision,
            RemoteChange::Remove {
                handle: &custom.entries[0].handle,
                confirmed: true
            }
        )
        .is_err());
    let config = fixture.0.join("included config");
    fs::write(
        &config,
        "[remote \"extra\"]\nurl = https://example.test/extra\n",
    )
    .unwrap();
    fixture.git(&["config", "include.path", config.to_str().unwrap()]);
    let inherited = repo.remotes(&runner).unwrap();
    assert!(inherited.entries.iter().all(|r| !r.editable));
    assert!(repo
        .change_remote(
            &runner,
            &inherited.revision,
            RemoteChange::Add {
                name: "new",
                url: "/tmp/repo"
            }
        )
        .is_err());
}

#[test]
fn fetch_updates_only_selected_tracking_namespace_and_preserves_dirty_files() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    // A second source supplies objects not present in the receiving repository.
    let (source, _, _, _, _) = branch_fixture();
    fs::write(source.0.join("incoming"), vec![b'x'; 256_000]).unwrap();
    source.git(&["add", "incoming"]);
    source.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Incoming"]);
    let incoming = source.git(&["rev-parse", "HEAD"]);
    source.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("+{incoming}:refs/heads/main"),
    ]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["update-ref", "refs/remotes/other/main", &base]);
    fixture.git(&["tag", "keep-tag", &base]);
    fs::write(fixture.0.join("file"), "staged edit\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "unstaged edit\n").unwrap();
    fs::write(fixture.0.join("untracked space 日本"), "keep").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = fixture.git(&["write-tree"]);
    let remote = repo.remotes(&runner).unwrap();
    let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let observed = progress.clone();
    repo.fetch_remote(
        &runner,
        &remote.revision,
        &remote.entries[0].handle,
        &Cancellation::default(),
        Some(std::sync::Arc::new(move |p| {
            observed.lock().unwrap().push(p)
        })),
    )
    .unwrap();
    assert_eq!(
        fixture.git(&["rev-parse", "refs/remotes/origin/main"]),
        incoming
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/remotes/other/main"]), base);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/keep-tag"]), base);
    assert_eq!(fixture.git(&["write-tree"]), index);
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(before.head, after.head);
    assert_eq!(before.branch, after.branch);
    assert_eq!(before.files, after.files);
    assert!(!fixture.0.join(".git/FETCH_HEAD").exists());
    assert!(
        !progress.lock().unwrap().is_empty(),
        "real pack transfer must report numeric progress"
    );
    // Cancel an active pack transfer through the same progress path used by IPC.
    let payload: Vec<u8> = (0..2_000_000u32)
        .flat_map(|n| n.wrapping_mul(2654435761).to_le_bytes())
        .collect();
    fs::write(source.0.join("incoming-large"), payload).unwrap();
    source.git(&["add", "incoming-large"]);
    source.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "Cancellable pack",
    ]);
    source.git(&["push", bare.0.to_str().unwrap(), "HEAD:refs/heads/main"]);
    let cancellation = Cancellation::default();
    let request_cancel = cancellation.clone();
    let result = repo.fetch_remote(
        &runner,
        &remote.revision,
        &remote.entries[0].handle,
        &cancellation,
        Some(std::sync::Arc::new(move |_| request_cancel.cancel())),
    );
    assert!(result.is_err());
    assert!(cancellation.is_cancelled());
    assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(fixture.git(&["write-tree"]), index);
    let cancelled = repo.snapshot(&runner).unwrap();
    assert_eq!(cancelled.head, before.head);
    assert_eq!(cancelled.files, before.files);
}

#[test]
fn fetch_refuses_stale_custom_rewritten_and_precancelled_requests() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, _, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    let remote = repo.remotes(&runner).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .fetch_remote(
            &runner,
            &empty.revision,
            &remote.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .is_err());
    let cancel = Cancellation::default();
    cancel.cancel();
    assert_eq!(
        repo.fetch_remote(
            &runner,
            &remote.revision,
            &remote.entries[0].handle,
            &cancel,
            None
        )
        .unwrap_err()
        .kind,
        ErrorKind::Cancelled
    );
    fixture.git(&["config", "url.ext::bad.insteadOf", bare.0.to_str().unwrap()]);
    assert!(repo
        .fetch_remote(
            &runner,
            &remote.revision,
            &remote.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fixture.git(&["config", "--unset", "url.ext::bad.insteadOf"]);
    fixture.git(&[
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/heads/*",
    ]);
    let custom = repo.remotes(&runner).unwrap();
    assert!(repo
        .fetch_remote(
            &runner,
            &custom.revision,
            &custom.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .is_err());
    let mut policy = runner.configuration().unwrap();
    policy.network.offline = true;
    let applied: Result<()> = runner.reconfigure(policy, || Ok(()));
    applied.unwrap();
    assert_eq!(
        repo.fetch_remote(
            &runner,
            &custom.revision,
            &custom.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .unwrap_err()
        .kind,
        ErrorKind::NetworkDisabled
    );
}

#[test]
fn upstream_tracking_reports_ahead_behind_diverged_synced_and_gone_without_mutation() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["remote", "add", "origin", "/not/contacted"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    let inspect = || {
        let before = repo.snapshot(&runner).unwrap();
        let rows = repo.branch_tracking(&runner, &before).unwrap();
        assert_eq!(repo.snapshot(&runner).unwrap(), before);
        rows.into_iter()
            .find(|r| r.name == b"refs/heads/main")
            .unwrap()
    };
    let ahead = inspect();
    assert_eq!(
        (ahead.ahead, ahead.behind, ahead.gone),
        (Some(1), Some(0), false)
    );
    let stale = repo.snapshot(&runner).unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    assert!(repo.branch_tracking(&runner, &stale).is_err());
    let synced = inspect();
    assert_eq!((synced.ahead, synced.behind), (Some(0), Some(0)));
    fixture.git(&["update-ref", "refs/heads/main", &base]);
    let behind = inspect();
    assert_eq!((behind.ahead, behind.behind), (Some(0), Some(1)));
    let tree = fixture.git(&["rev-parse", &format!("{head}^{{tree}}")]);
    let diverged = fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit-tree",
        &tree,
        "-p",
        &base,
        "-m",
        "Diverged",
    ]);
    fixture.git(&["update-ref", "refs/heads/main", &diverged]);
    let divergent = inspect();
    assert_eq!((divergent.ahead, divergent.behind), (Some(1), Some(1)));
    fixture.git(&["update-ref", "-d", "refs/remotes/origin/main"]);
    let gone = inspect();
    assert_eq!((gone.ahead, gone.behind, gone.gone), (None, None, true));
    fixture.git(&["branch", "--unset-upstream"]);
    let untracked = repo.snapshot(&runner).unwrap();
    assert!(repo
        .branch_tracking(&runner, &untracked)
        .unwrap()
        .is_empty());
}

#[test]
fn upstream_tracking_refuses_incomplete_shallow_history() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["remote", "add", "origin", "/not/contacted"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    fs::write(fixture.0.join(".git/shallow"), format!("{base}\n")).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .branch_tracking(&runner, &before)
        .unwrap_err()
        .message
        .contains("shallow"));
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn session_https_fetch_keeps_secrets_out_of_arguments_and_refuses_changed_destination() {
    use gitdesk_core::remotes::RemoteChange;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, _, _) = branch_fixture();
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: "https://example.invalid/repo",
        },
    )
    .unwrap();
    let wrapper = fixture.0.join(".git/mock-auth-git");
    let marker = fixture.0.join(".git/auth-transport-validated");
    let marker_arg = marker.to_str().unwrap().replace('\'', "'\\''");
    let script = format!(
        r#"#!/bin/sh
for value in "$@"; do
  if [ "$value" = fetch ]; then
    [ "$GITDESK_FETCH_AUTH_HEADER" = "Authorization: Basic dXNlcjpkdW1teQ==" ] || exit 78
    for argument in "$@"; do
      case "$argument" in *dXNlcjpkdW1teQ*|*user:dummy*) exit 79;; esac
    done
    printf okay > '{marker_arg}'
    printf 'fatal: Authentication failed\n' >&2
    exit 128
  fi
done
[ -z "$GITDESK_FETCH_AUTH_HEADER" ] || exit 80
exec /usr/bin/git "$@"
"#
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    let changed: Result<()> = runner.reconfigure(config, || Ok(()));
    changed.unwrap();
    let authenticated = runner
        .with_https_credentials("https://example.invalid/repo", "user", "dummy")
        .unwrap();
    let inventory = repo.remotes(&authenticated).unwrap();
    let before = repo.snapshot(&authenticated).unwrap();
    let error = repo
        .fetch_remote(
            &authenticated,
            &inventory.revision,
            &inventory.entries[0].handle,
            &Cancellation::default(),
            None,
        )
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Authentication);
    assert!(!error.message.contains("dummy"));
    assert!(marker.exists());
    assert_eq!(repo.snapshot(&authenticated).unwrap(), before);
    fs::remove_file(&marker).unwrap();
    fixture.git(&["remote", "set-url", "origin", "https://other.invalid/repo"]);
    let changed = repo.remotes(&authenticated).unwrap();
    assert!(repo
        .fetch_remote(
            &authenticated,
            &changed.revision,
            &changed.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .unwrap_err()
        .message
        .contains("Remote URL changed"));
    assert!(!marker.exists());
    fixture.git(&[
        "remote",
        "set-url",
        "origin",
        "https://example.invalid/repo",
    ]);
    fixture.git(&[
        "config",
        "http.https://example.invalid/repo.followRedirects",
        "true",
    ]);
    let conflicting = repo.remotes(&authenticated).unwrap();
    assert!(repo
        .fetch_remote(
            &authenticated,
            &conflicting.revision,
            &conflicting.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .unwrap_err()
        .message
        .contains("URL-specific HTTP"));
    assert!(!marker.exists());
    fixture.git(&[
        "config",
        "--unset",
        "http.https://example.invalid/repo.followRedirects",
    ]);
    fixture.git(&[
        "config",
        "url.https://other.invalid/.insteadOf",
        "https://example.invalid/",
    ]);
    let rewrite = repo.remotes(&authenticated).unwrap();
    assert!(repo
        .fetch_remote(
            &authenticated,
            &rewrite.revision,
            &rewrite.entries[0].handle,
            &Cancellation::default(),
            None
        )
        .is_err());
    assert!(!marker.exists());
}

#[test]
fn prune_preview_identifies_only_deleted_remote_heads_without_mutating_refs_or_files() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    fixture.git(&["update-ref", "refs/remotes/origin/deleted/日本", &base]);
    fixture.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    fixture.git(&["update-ref", "refs/remotes/other/deleted", &base]);
    fixture.git(&["tag", "keep-tag", &base]);
    fs::write(fixture.0.join("file"), "dirty\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let preview = repo
        .preview_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    assert_eq!(
        preview.candidates,
        vec![(
            "refs/remotes/origin/deleted/日本".as_bytes().to_vec(),
            base.clone()
        )]
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    // A new remote branch must be reconsidered by a fresh preview.
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/deleted/日本"),
    ]);
    assert!(repo
        .preview_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false
        )
        .unwrap()
        .candidates
        .is_empty());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fixture.git(&["remote", "set-url", "origin", "/missing/source"]);
    assert!(repo
        .preview_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false
        )
        .is_err());
}

#[test]
fn confirmed_prune_is_atomic_and_preserves_unrelated_refs_and_dirty_work() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    for name in [
        "refs/remotes/origin/stale-a",
        "refs/remotes/origin/stale-b",
        "refs/remotes/other/keep",
        "refs/tags/keep",
    ] {
        fixture.git(&["update-ref", name, &base]);
    }
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    fixture.git(&["branch", "--set-upstream-to=origin/stale-a"]);
    fs::write(fixture.0.join("file"), "dirty\n").unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = fixture.0.join(".git/hooks/reference-transaction");
        fs::write(&hook, "#!/bin/sh\nprintf ran > .git/prune-hook-ran\n").unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let inventory = repo.remotes(&runner).unwrap();
    let plan = repo
        .prepare_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = fixture.git(&["write-tree"]);
    assert!(repo.apply_prune(&runner, &plan, false).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    let lock = fixture.0.join(".git/refs/remotes/origin/stale-b.lock");
    fs::write(&lock, "keep existing lock").unwrap();
    assert!(repo.apply_prune(&runner, &plan, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fs::read_to_string(&lock).unwrap(), "keep existing lock");
    fs::remove_file(lock).unwrap();
    repo.apply_prune(&runner, &plan, true).unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, before.head);
    assert_eq!(after.files, before.files);
    assert_eq!(fixture.git(&["write-tree"]), index);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "dirty\n"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/remotes/other/keep"]), base);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/keep"]), base);
    assert!(!after
        .references
        .iter()
        .any(|r| r.name.ends_with(b"stale-a") || r.name.ends_with(b"stale-b")));
    assert!(!fixture.0.join(".git/prune-hook-ran").exists());
    assert!(repo.apply_prune(&runner, &plan, true).is_err());
}

#[test]
fn prune_apply_refuses_server_reappearance_local_changes_and_symbolic_targets() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/gone", &base]);
    let inventory = repo.remotes(&runner).unwrap();
    let plan = repo
        .prepare_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/gone"),
    ]);
    assert!(repo.apply_prune(&runner, &plan, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    bare.git(&["update-ref", "-d", "refs/heads/gone"]);
    fixture.git(&["update-ref", "refs/remotes/origin/gone", &head]);
    assert!(repo.apply_prune(&runner, &plan, true).is_err());
    fixture.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/gone",
    ]);
    let symbolic = repo
        .prepare_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    assert!(repo
        .apply_prune(&runner, &symbolic, true)
        .unwrap_err()
        .message
        .contains("symbolic"));
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    fixture.git(&["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"]);
    fixture.git(&["symbolic-ref", "HEAD", "refs/remotes/origin/gone"]);
    let in_use = repo
        .prepare_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    assert!(repo
        .apply_prune(&runner, &in_use, true)
        .unwrap_err()
        .message
        .contains("in use"));
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[cfg(unix)]
#[test]
fn prune_transaction_preserves_raw_non_utf8_reference_identity() {
    use gitdesk_core::remotes::RemoteChange;
    use std::os::unix::ffi::OsStringExt;
    let (fixture, runner, repo, _, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    let name = b"refs/remotes/origin/raw-\xff";
    runner
        .run(
            Some(&fixture.0),
            [
                std::ffi::OsString::from("update-ref"),
                std::ffi::OsString::from_vec(name.to_vec()),
                head.into(),
            ],
            &Cancellation::default(),
        )
        .unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let plan = repo
        .prepare_prune(
            &runner,
            &inventory.revision,
            &inventory.entries[0].handle,
            false,
        )
        .unwrap();
    assert_eq!(plan.preview.candidates[0].0, name);
    repo.apply_prune(&runner, &plan, true).unwrap();
    assert!(!repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .any(|r| r.name == name));
}

#[test]
fn reviewed_fast_forward_requires_confirmation_clean_state_and_exact_upstream() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["switch", "-c", "receiver", &base]);
    fixture.git(&["remote", "add", "origin", "/not/contacted"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo.fast_forward_upstream(&runner, &before, false).is_err());
    fs::write(fixture.0.join("file"), "dirty\n").unwrap();
    let dirty = repo.snapshot(&runner).unwrap();
    assert!(repo.fast_forward_upstream(&runner, &dirty, true).is_err());
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "dirty\n"
    );
    fs::write(fixture.0.join("file"), "base\n").unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    assert!(repo.fast_forward_upstream(&runner, &before, true).is_err());
    fixture.git(&["update-ref", "refs/remotes/origin/main", &head]);
    fs::write(fixture.0.join(".git/MERGE_HEAD"), format!("{head}\n")).unwrap();
    assert!(repo.fast_forward_upstream(&runner, &before, true).is_err());
    fs::remove_file(fixture.0.join(".git/MERGE_HEAD")).unwrap();
    repo.fast_forward_upstream(&runner, &before, true).unwrap();
    assert_eq!(
        repo.snapshot(&runner).unwrap().head.as_deref(),
        Some(head.as_str())
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "next\n"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/main"]), head);
    let tree = fixture.git(&["rev-parse", &format!("{base}^{{tree}}")]);
    let other = fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit-tree",
        &tree,
        "-p",
        &base,
        "-m",
        "Other line",
    ]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &other]);
    let divergent = repo.snapshot(&runner).unwrap();
    assert!(repo
        .fast_forward_upstream(&runner, &divergent, true)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), divergent);
}

#[test]
fn fast_forward_preserves_ignored_files_that_would_be_overwritten() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join(".gitignore"), "cache\n").unwrap();
    fixture.git(&["add", ".gitignore"]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Base"]);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fs::write(fixture.0.join("cache"), "incoming\n").unwrap();
    fixture.git(&["add", "-f", "cache"]);
    fixture.git(&["-c", "commit.gpgsign=false", "commit", "-m", "Incoming"]);
    let target = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["switch", "-c", "receiver", &base]);
    fs::write(fixture.0.join("cache"), "precious ignored data\n").unwrap();
    fixture.git(&["remote", "add", "origin", "/not/contacted"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &target]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(before.files.is_empty());
    assert!(repo.fast_forward_upstream(&runner, &before, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(
        fs::read_to_string(fixture.0.join("cache")).unwrap(),
        "precious ignored data\n"
    );
}

#[test]
fn reviewed_normal_push_preserves_local_state_and_refuses_stale_reviews() {
    use gitdesk_core::remotes::RemoteChange;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/main"),
    ]);
    let empty = repo.remotes(&runner).unwrap();
    repo.change_remote(
        &runner,
        &empty.revision,
        RemoteChange::Add {
            name: "origin",
            url: bare.0.to_str().unwrap(),
        },
    )
    .unwrap();
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["config", "branch.main.remote", "origin"]);
    fixture.git(&["config", "branch.main.merge", "refs/heads/main"]);
    fs::write(fixture.0.join("untracked-precious"), "keep me").unwrap();
    fixture.git(&["config", "push.followTags", "true"]);
    fixture.git(&["config", "push.gpgSign", "true"]);
    fixture.git(&["config", "push.pushOption", "unapproved-option"]);
    fixture.git(&["tag", "must-not-publish", &head]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = fixture.0.join(".git/hooks/pre-push");
        fs::write(
            &hook,
            "#!/bin/sh\nprintf ran > .git/push-hook-ran\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let before = repo.snapshot(&runner).unwrap();
    let plan = repo.prepare_push(&runner).unwrap();
    assert_eq!(plan.source, head);
    assert_eq!(plan.destination, "refs/heads/main");
    assert_eq!(plan.expected_remote, base);
    assert!(repo.apply_push(&runner, &plan, false).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), base);
    // A locally unchanged review still refuses a changed server advertisement.
    fixture.git(&[
        "-c",
        "push.pushOption=",
        "push",
        "--no-verify",
        "--no-signed",
        "--no-follow-tags",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    bare.git(&["update-ref", "refs/heads/main", &base]);
    fixture.git(&["update-ref", "refs/heads/unrelated", &base]);
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    let fresh = repo.prepare_push(&runner).unwrap();
    let local = repo.snapshot(&runner).unwrap();
    let lock = fixture.0.join(".git/refs/remotes/origin/main.lock");
    fs::write(&lock, "existing lock").unwrap();
    let failure = repo.apply_push(&runner, &fresh, true).unwrap_err();
    assert!(failure.message.contains("reached the server"));
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), head);
    assert_eq!(repo.snapshot(&runner).unwrap(), local);
    assert_eq!(fs::read_to_string(&lock).unwrap(), "existing lock");
    fs::remove_file(lock).unwrap();
    // Simulate server reset only in this temporary fixture, then review anew.
    bare.git(&["update-ref", "refs/heads/main", &base]);
    let fresh = repo.prepare_push(&runner).unwrap();
    repo.apply_push(&runner, &fresh, true).unwrap();
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), head);
    let mut expected = local.clone();
    expected
        .references
        .iter_mut()
        .find(|r| r.name == b"refs/remotes/origin/main")
        .unwrap()
        .oid = Some(head.clone());
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after, expected);
    let tracking = repo.branch_tracking(&runner, &after).unwrap();
    assert_eq!(
        tracking
            .iter()
            .find(|t| t.name == b"refs/heads/main")
            .unwrap()
            .ahead,
        Some(0)
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("untracked-precious")).unwrap(),
        "keep me"
    );
    assert_eq!(before.head, local.head);
    assert!(!fixture.0.join(".git/push-hook-ran").exists());
    assert_eq!(
        bare.git(&["for-each-ref", "--format=%(refname)"]),
        "refs/heads/main"
    );
}

#[cfg(unix)]
#[test]
fn push_helper_consent_is_review_bound_and_rejects_changed_global_helpers() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/main"),
    ]);
    fixture.git(&["remote", "add", "origin", "https://example.invalid/repo"]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    let policy = fixture.0.join(".git/helper-policy");
    fs::write(&policy, "fixture-approved").unwrap();
    let marker = fixture.0.join(".git/helper-consent-observed");
    let wrapper = fixture.0.join(".git/push-helper-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys
args=sys.argv[1:]
policy={policy:?}
if '--show-scope' in args and '--list' in args:
    helper=open(policy).read()
    sys.stdout.buffer.write(('global\0credential.helper\n!'+helper+'\0local\0credential.helper\n!repository-must-not-run\0').encode())
    sys.exit(0)
if 'https://example.invalid/repo' in args and ('push' in args or 'ls-remote' in args):
    approved='credential.helper=!fixture-approved' in args
    assert 'credential.helper=!repository-must-not-run' not in args
    assert 'credential.helper=' in args
    open({marker:?},'a').write('approved\n' if approved else 'blocked\n')
    args=[{bare:?} if a=='https://example.invalid/repo' else a for a in args]
    command=args.index('push') if 'push' in args else args.index('ls-remote')
    args[command:command]=['-c','protocol.file.allow=always']
os.execv('/usr/bin/git',['git']+args)
"#,
        policy = policy.to_str().unwrap(),
        marker = marker.to_str().unwrap(),
        bare = bare.0.to_str().unwrap()
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let denied = repo.prepare_push(&runner).unwrap();
    repo.apply_push(&runner, &denied, true).unwrap();
    assert!(fs::read_to_string(&marker)
        .unwrap()
        .lines()
        .all(|l| l == "blocked"));
    bare.git(&["update-ref", "refs/heads/main", &base]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    let allowed = repo.prepare_push_with_helpers(&runner, true).unwrap();
    fs::write(&policy, "changed-after-review").unwrap();
    assert!(repo.apply_push(&runner, &allowed, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), base);
    fs::write(&policy, "fixture-approved").unwrap();
    repo.apply_push(&runner, &allowed, true).unwrap();
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), head);
    assert!(fs::read_to_string(&marker).unwrap().contains("approved"));
}

#[test]
fn pull_fetch_target_uses_upstream_not_origin_and_binds_source_identity() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    assert!(repo.pull_fetch_target(&runner).is_err());
    fixture.git(&["remote", "add", "origin", "/not-contacted/origin"]);
    fixture.git(&["remote", "add", "team", "/not-contacted/team"]);
    fixture.git(&["update-ref", "refs/remotes/team/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=team/main"]);
    let before = repo.snapshot(&runner).unwrap();
    let target = repo.pull_fetch_target(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    assert_eq!(
        target.handle,
        inventory
            .entries
            .iter()
            .find(|r| r.name == "team")
            .unwrap()
            .handle
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    // Fetch changes tracking OIDs without invalidating the source branch identity.
    fixture.git(&["update-ref", "refs/remotes/team/main", &head]);
    assert_eq!(
        target.source_id,
        repo.pull_fetch_target(&runner).unwrap().source_id
    );
    fixture.git(&["branch", "-m", "renamed"]);
    assert_ne!(
        target.source_id,
        repo.pull_fetch_target(&runner).unwrap().source_id
    );
    fixture.git(&["branch", "-m", "main"]);
    fixture.git(&["remote", "set-url", "team", "/not-contacted/changed"]);
    assert_ne!(
        target.source_id,
        repo.pull_fetch_target(&runner).unwrap().source_id
    );
    fixture.git(&[
        "config",
        "remote.team.fetch",
        "+refs/heads/custom:refs/remotes/team/custom",
    ]);
    assert!(repo.pull_fetch_target(&runner).is_err());
}

#[test]
fn pull_pipeline_fetches_before_fast_forward_and_preserves_dirty_work_on_refusal() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/main"),
    ]);
    fixture.git(&["switch", "-c", "receiver", &base]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["config", "branch.receiver.remote", "team"]);
    fixture.git(&["config", "branch.receiver.merge", "refs/heads/main"]);
    fixture.git(&["update-ref", "refs/remotes/team/main", &base]);
    let target = repo.pull_fetch_target(&runner).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let cancelled = Cancellation::default();
    cancelled.cancel();
    assert!(repo
        .fetch_remote(&runner, &target.revision, &target.handle, &cancelled, None)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fs::write(fixture.0.join("file"), "precious local edit\n").unwrap();
    repo.fetch_remote(
        &runner,
        &target.revision,
        &target.handle,
        &Cancellation::default(),
        None,
    )
    .unwrap();
    assert_eq!(
        repo.pull_fetch_target(&runner).unwrap().source_id,
        target.source_id
    );
    let dirty = repo.snapshot(&runner).unwrap();
    assert_eq!(dirty.head, Some(base.clone()));
    assert_eq!(
        dirty
            .references
            .iter()
            .find(|r| r.name == b"refs/remotes/team/main")
            .unwrap()
            .oid,
        Some(head.clone())
    );
    assert!(repo.fast_forward_upstream(&runner, &dirty, true).is_err());
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "precious local edit\n"
    );
    // Restore only this fixture's known file, then use a fresh native review.
    fs::write(fixture.0.join("file"), "base\n").unwrap();
    let clean = repo.snapshot(&runner).unwrap();
    repo.fast_forward_upstream(&runner, &clean, true).unwrap();
    assert_eq!(repo.snapshot(&runner).unwrap().head, Some(head));
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "next\n"
    );
}

#[test]
fn first_publication_review_validates_explicit_remote_name_and_preserves_local_state() {
    use gitdesk_core::remotes::Publication;
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["remote", "add", "team", "/not-contacted/team"]);
    let inventory = repo.remotes(&runner).unwrap();
    let handle = &inventory.entries[0].handle;
    let before = repo.snapshot(&runner).unwrap();
    let prepare = |revision, handle, branch| {
        repo.prepare_publication(
            &runner,
            Publication {
                source_id: None,
                revision,
                handle,
                branch,
                set_upstream: true,
                allow_system_helpers: false,
            },
        )
    };
    let plan = prepare(&inventory.revision, handle, "feature/日本").unwrap();
    assert_eq!(plan.source, head);
    assert_eq!(plan.remote, "team");
    assert_eq!(plan.destination, "refs/heads/feature/日本");
    assert_eq!(
        Repository::publication_details(&plan),
        Some(("feature/日本", true))
    );
    for name in [
        "",
        "../main",
        "feature..x",
        "feature\nname",
        "refs/heads/bad.lock",
    ] {
        assert!(prepare(&inventory.revision, handle, name).is_err());
    }
    assert!(prepare("stale", handle, "new").is_err());
    assert!(prepare(&inventory.revision, "forged", "new").is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    let source_id = repo.push_source_id(&runner).unwrap();
    fixture.git(&["branch", "-m", "changed-source"]);
    assert!(repo
        .prepare_publication(
            &runner,
            Publication {
                source_id: Some(&source_id),
                revision: &inventory.revision,
                handle,
                branch: "new",
                set_upstream: true,
                allow_system_helpers: false
            }
        )
        .is_err());
    fixture.git(&["branch", "-m", "main"]);

    fixture.git(&["update-ref", "refs/remotes/team/existing", &head]);
    assert!(prepare(&inventory.revision, handle, "existing").is_err());
    fixture.git(&["branch", "--set-upstream-to=team/existing"]);
    assert!(prepare(&inventory.revision, handle, "new").is_err());
}

#[test]
fn first_publication_creates_only_selected_branch_and_optionally_sets_upstream() {
    use gitdesk_core::remotes::Publication;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fs::write(fixture.0.join("file"), "precious edit\n").unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let prepare = |name, set_upstream| {
        repo.prepare_publication(
            &runner,
            Publication {
                source_id: None,
                revision: &inventory.revision,
                handle: &inventory.entries[0].handle,
                branch: name,
                set_upstream,
                allow_system_helpers: false,
            },
        )
    };
    let plan = prepare("feature/日本", true).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo.apply_push(&runner, &plan, false).is_err());
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/feature/日本"),
    ]);
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(bare.git(&["rev-parse", "refs/heads/feature/日本"]), base);
    bare.git(&["update-ref", "-d", "refs/heads/feature/日本"]);
    repo.apply_push(&runner, &plan, true).unwrap();
    assert_eq!(bare.git(&["rev-parse", "refs/heads/feature/日本"]), head);
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, before.head);
    assert_eq!(after.files, before.files);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "precious edit\n"
    );
    assert_eq!(fixture.git(&["config", "branch.main.remote"]), "team");
    assert_eq!(
        fixture.git(&["config", "branch.main.merge"]),
        "refs/heads/feature/日本"
    );
    assert_eq!(
        repo.branch_tracking(&runner, &after).unwrap()[0].ahead,
        Some(0)
    );
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    fixture.git(&["switch", "-c", "independent"]);
    let no_upstream = prepare("independent", false).unwrap();
    repo.apply_push(&runner, &no_upstream, true).unwrap();
    assert!(repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .find(|r| r.current)
        .unwrap()
        .upstream
        .is_none());
}

#[cfg(unix)]
#[test]
fn first_publication_refuses_server_branch_created_after_advertisement() {
    use gitdesk_core::remotes::Publication;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/seed"),
    ]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    let marker = fixture.0.join(".git/publication-race-observed");
    let wrapper = fixture.0.join(".git/publication-race-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'push' in args:
    subprocess.run(['/usr/bin/git','-C',{bare:?},'update-ref','refs/heads/race',{base:?}],check=True)
    open({marker:?},'w').write('raced')
os.execv('/usr/bin/git',['git']+args)
"#,
        bare = bare.0.to_str().unwrap(),
        base = base,
        marker = marker.to_str().unwrap()
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let plan = repo
        .prepare_publication(
            &runner,
            Publication {
                source_id: None,
                revision: &inventory.revision,
                handle: &inventory.entries[0].handle,
                branch: "race",
                set_upstream: true,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    assert!(marker.exists());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/race"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert!(!before
        .references
        .iter()
        .any(|r| r.name == b"refs/remotes/team/race"));
    assert!(before
        .references
        .iter()
        .find(|r| r.current)
        .unwrap()
        .upstream
        .is_none());
}

#[test]
fn selected_branch_push_uses_selected_oid_without_checkout_and_rejects_stale_source() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/main"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    fixture.git(&["switch", "-c", "other", &base]);
    fs::write(fixture.0.join("file"), "precious current-worktree edit\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/heads/main")
        .unwrap();
    assert!(repo
        .prepare_branch_push(&runner, &before, usize::MAX, false)
        .is_err());
    let remote_index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/remotes/origin/main")
        .unwrap();
    assert!(repo
        .prepare_branch_push(&runner, &before, remote_index, false)
        .is_err());
    let plan = repo
        .prepare_branch_push(&runner, &before, index, false)
        .unwrap();
    assert_eq!(plan.source, head);
    assert_eq!(plan.local_branch, "main");
    fixture.git(&["update-ref", "refs/heads/main", &base]);
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    fixture.git(&["update-ref", "refs/heads/main", &head]);
    repo.apply_push(&runner, &plan, true).unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, before.head);
    assert_eq!(after.branch, "other");
    assert_eq!(after.files, before.files);
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), head);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "precious current-worktree edit\n"
    );
}

#[test]
fn remote_delete_preview_preserves_state_and_refuses_changed_server_or_default_target() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/topic"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["update-ref", "refs/remotes/origin/topic", &head]);
    fs::write(fixture.0.join("file"), "dirty preserved\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/remotes/origin/topic")
        .unwrap();
    let plan = repo
        .prepare_remote_delete(&runner, &before, index, false)
        .unwrap();
    assert_eq!(plan.destination, "refs/heads/topic");
    assert_eq!(plan.oid, head);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert!(repo
        .prepare_remote_delete(&runner, &before, usize::MAX, false)
        .is_err());
    bare.git(&["update-ref", "refs/heads/topic", &base]);
    assert!(repo
        .prepare_remote_delete(&runner, &before, index, false)
        .is_err());
    bare.git(&["update-ref", "refs/heads/topic", &head]);
    fixture.git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/topic",
    ]);
    let default = repo.snapshot(&runner).unwrap();
    let index = default
        .references
        .iter()
        .position(|r| r.name == b"refs/remotes/origin/topic")
        .unwrap();
    assert!(repo
        .prepare_remote_delete(&runner, &default, index, false)
        .is_err());
}

#[test]
fn remote_delete_requires_confirmation_and_preserves_local_branches_upstreams_and_locks() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/topic"),
        &format!("{base}:refs/heads/keep"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["update-ref", "refs/remotes/origin/topic", &head]);
    fixture.git(&["update-ref", "refs/remotes/origin/keep", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/topic"]);
    fs::write(fixture.0.join("file"), "dirty preserved\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/remotes/origin/topic")
        .unwrap();
    let plan = repo
        .prepare_remote_delete(&runner, &before, index, false)
        .unwrap();
    assert!(repo.apply_remote_delete(&runner, &plan, false).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/topic"]), head);
    let lock = fixture.0.join(".git/refs/remotes/origin/topic.lock");
    fs::write(&lock, "precious lock").unwrap();
    let failure = repo.apply_remote_delete(&runner, &plan, true).unwrap_err();
    assert!(failure.message.contains("tracking cleanup failed"));
    assert_eq!(
        bare.git(&["for-each-ref", "--format=%(refname)"]),
        "refs/heads/keep"
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fs::read_to_string(&lock).unwrap(), "precious lock");
    fs::remove_file(lock).unwrap();
    bare.git(&["update-ref", "refs/heads/topic", &head]);
    let fresh = repo
        .prepare_remote_delete(&runner, &before, index, false)
        .unwrap();
    repo.apply_remote_delete(&runner, &fresh, true).unwrap();
    let mut expected = before.clone();
    expected
        .references
        .retain(|r| r.name != b"refs/remotes/origin/topic");
    assert_eq!(repo.snapshot(&runner).unwrap(), expected);
    assert_eq!(
        fixture.git(&["config", "branch.main.merge"]),
        "refs/heads/topic"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "dirty preserved\n"
    );
    assert!(repo.apply_remote_delete(&runner, &fresh, true).is_err());
}

#[cfg(unix)]
#[test]
fn remote_delete_lease_preserves_competing_server_commit() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/topic"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["update-ref", "refs/remotes/origin/topic", &head]);
    let wrapper = fixture.0.join(".git/delete-race-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'push' in args:
    subprocess.run(['/usr/bin/git','-C',{bare:?},'update-ref','refs/heads/topic',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#,
        bare = bare.0.to_str().unwrap(),
        base = base
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/remotes/origin/topic")
        .unwrap();
    let plan = repo
        .prepare_remote_delete(&runner, &before, index, false)
        .unwrap();
    assert!(repo.apply_remote_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/topic"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_push_preserves_annotated_object_and_only_publishes_selected_tag() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release/日本",
        "-m",
        "Preserved annotation",
        &head,
    ]);
    fixture.git(&["tag", "keep-local", &base]);
    fs::write(fixture.0.join("file"), "dirty keep\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == "refs/tags/release/日本".as_bytes())
        .unwrap();
    let destination = || TagDestination {
        revision: &inventory.revision,
        handle: &inventory.entries[0].handle,
        allow_system_helpers: false,
    };
    let plan = repo
        .prepare_tag_push(&runner, &before, index, destination())
        .unwrap();
    assert_eq!(plan.object_type, "tag");
    assert!(!plan.already_published);
    assert_ne!(plan.oid, head);
    assert!(repo.apply_tag_push(&runner, &plan, false).is_err());
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
    repo.apply_tag_push(&runner, &plan, true).unwrap();
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release/日本"]), plan.oid);
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release/日本^{}"]), head);
    assert_eq!(
        bare.git(&["cat-file", "tag", &plan.oid]),
        fixture.git(&["cat-file", "tag", &plan.oid])
    );
    assert_eq!(
        bare.git(&["for-each-ref", "--format=%(refname)"]),
        "refs/tags/release/日本"
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    let same = repo
        .prepare_tag_push(&runner, &before, index, destination())
        .unwrap();
    assert!(same.already_published);
    assert!(repo.apply_tag_push(&runner, &same, true).is_err());
    assert!(repo
        .prepare_tag_push(&runner, &before, usize::MAX, destination())
        .is_err());
}

#[test]
fn tag_push_refuses_moved_local_tag_conflicting_server_tag_and_wrong_selection() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/seed"),
    ]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["tag", "release", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let destination = || TagDestination {
        revision: &inventory.revision,
        handle: &inventory.entries[0].handle,
        allow_system_helpers: false,
    };
    let plan = repo
        .prepare_tag_push(&runner, &before, index, destination())
        .unwrap();
    assert_eq!(plan.object_type, "commit");
    fixture.git(&["update-ref", "refs/tags/release", &base]);
    assert!(repo.apply_tag_push(&runner, &plan, true).is_err());
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    bare.git(&["update-ref", "refs/tags/release", &base]);
    assert!(repo
        .prepare_tag_push(&runner, &before, index, destination())
        .is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), base);
    assert!(repo
        .prepare_tag_push(&runner, &before, 0, destination())
        .is_err());
    assert!(repo
        .prepare_tag_push(
            &runner,
            &before,
            index,
            TagDestination {
                revision: "stale",
                handle: &inventory.entries[0].handle,
                allow_system_helpers: false
            }
        )
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn tag_push_create_only_lease_preserves_concurrent_remote_tag() {
    use gitdesk_core::remotes::TagDestination;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/heads/seed"),
    ]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["tag", "release", &head]);
    let wrapper = fixture.0.join(".git/tag-race-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'push' in args:
    subprocess.run(['/usr/bin/git','-C',{bare:?},'update-ref','refs/tags/release',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#,
        bare = bare.0.to_str().unwrap(),
        base = base
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let plan = repo
        .prepare_tag_push(
            &runner,
            &before,
            index,
            TagDestination {
                revision: &inventory.revision,
                handle: &inventory.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    assert!(repo.apply_tag_push(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn lightweight_tag_creation_uses_selected_commit_and_preserves_dirty_index_and_worktree() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "staged bytes\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "unstaged precious bytes\n").unwrap();
    fixture.git(&["config", "tag.gpgSign", "true"]);
    let before = repo.snapshot(&runner).unwrap();
    let index = fs::read(fixture.0.join(".git/index")).unwrap();
    repo.create_lightweight_tag(&runner, &before, "release/日本", &base)
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, Some(head));
    assert_eq!(after.files, before.files);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release/日本"]), base);
    assert_eq!(
        fixture.git(&["cat-file", "-t", "refs/tags/release/日本"]),
        "commit"
    );
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "unstaged precious bytes\n"
    );
    assert!(repo
        .create_lightweight_tag(&runner, &after, "release/日本", &base)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), after);
}

#[test]
fn lightweight_tag_refusals_preserve_refs_index_and_existing_locks() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    for name in ["", "--bad", "../release", "a..b", "a.lock", "bad\nname"] {
        assert!(repo
            .create_lightweight_tag(&runner, &before, name, &base)
            .is_err());
    }
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    assert!(repo
        .create_lightweight_tag(&runner, &before, "bad-object", &blob)
        .is_err());
    assert!(repo
        .create_lightweight_tag(&runner, &before, "short", &base[..8])
        .is_err());
    fs::create_dir_all(fixture.0.join(".git/refs/tags")).unwrap();
    let lock = fixture.0.join(".git/refs/tags/locked.lock");
    fs::write(&lock, "keep lock").unwrap();
    assert!(repo
        .create_lightweight_tag(&runner, &before, "locked", &base)
        .is_err());
    assert_eq!(fs::read_to_string(lock).unwrap(), "keep lock");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fixture.git(&["branch", "external"]);
    assert!(repo
        .create_lightweight_tag(&runner, &before, "stale", &base)
        .is_err());
}

#[cfg(unix)]
#[test]
fn lightweight_tag_create_only_transaction_preserves_a_competing_ref() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let wrapper = fixture.0.join(".git/tag-create-race-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'update-ref' in args and '--stdin' in args:
    subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/race',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#,
        root = fixture.0.to_str().unwrap(),
        base = base
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_lightweight_tag(&runner, &before, "race", &head)
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/race"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap().head, before.head);
    assert_eq!(repo.snapshot(&runner).unwrap().files, before.files);
}

#[test]
fn annotated_tag_creation_preserves_message_identity_source_and_dirty_work_without_signing() {
    use gitdesk_core::TagAnnotation;
    let (fixture, runner, repo, base, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "precious work\n").unwrap();
    fixture.git(&["config", "tag.gpgSign", "true"]);
    fixture.git(&["config", "tag.forceSignAnnotated", "true"]);
    fixture.git(&["config", "gpg.program", "/must-not-execute"]);
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    assert_eq!(identity, "Fixture <fixture@example.invalid>");
    let message = "Release 日本\n\n# Keep this line\n  keep spaces  \n\n";
    repo.create_annotated_tag(
        &runner,
        &before,
        "release/annotated",
        &base,
        TagAnnotation {
            message,
            identity: &identity,
        },
    )
    .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, Some(head));
    assert_eq!(after.files, before.files);
    let tag = after
        .references
        .iter()
        .find(|r| r.name == b"refs/tags/release/annotated")
        .unwrap();
    assert_eq!(tag.object_type, "tag");
    assert_eq!(tag.target_oid.as_deref(), Some(base.as_str()));
    let raw = runner
        .run(
            Some(&fixture.0),
            ["cat-file", "tag", tag.oid.as_deref().unwrap()],
            &Cancellation::default(),
        )
        .unwrap();
    assert!(raw.ends_with(message.as_bytes()));
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "precious work\n"
    );
}

#[test]
fn annotated_tag_rejects_invalid_message_identity_and_objects_without_changes() {
    use gitdesk_core::TagAnnotation;
    let (fixture, runner, repo, base, _) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    for message in ["", "   ", "bad\0body"] {
        assert!(repo
            .create_annotated_tag(
                &runner,
                &before,
                "new",
                &base,
                TagAnnotation {
                    message,
                    identity: &identity
                }
            )
            .is_err());
    }
    let long = "x".repeat(16_001);
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "new",
            &base,
            TagAnnotation {
                message: &long,
                identity: &identity
            }
        )
        .is_err());
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "new",
            &blob,
            TagAnnotation {
                message: "note",
                identity: &identity
            }
        )
        .is_err());
    fixture.git(&["config", "user.name", "Changed name"]);
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "new",
            &base,
            TagAnnotation {
                message: "note",
                identity: &identity
            }
        )
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn annotated_tag_race_does_not_replace_competing_local_tag() {
    use gitdesk_core::TagAnnotation;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let wrapper = fixture.0.join(".git/annotation-race-git");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'tag' in args:
    subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/race',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#,
        root = fixture.0.to_str().unwrap(),
        base = base
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "race",
            &head,
            TagAnnotation {
                message: "note",
                identity: &identity
            }
        )
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/race"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap().head, before.head);
}

#[test]
fn newly_created_annotation_publishes_exact_object_without_changing_worktree() {
    use gitdesk_core::{remotes::TagDestination, TagAnnotation};
    let (fixture, runner, repo, base, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fs::write(fixture.0.join("file"), "keep dirty\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    repo.create_annotated_tag(
        &runner,
        &before,
        "release",
        &base,
        TagAnnotation {
            message: "Reviewed release\n\nDetails 日本",
            identity: &identity,
        },
    )
    .unwrap();
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
    let local = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = local
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let plan = repo
        .prepare_tag_push(
            &runner,
            &local,
            index,
            TagDestination {
                revision: &inventory.revision,
                handle: &inventory.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    repo.apply_tag_push(&runner, &plan, true).unwrap();
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), plan.oid);
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release^{}"]), base);
    assert_eq!(
        bare.git(&["cat-file", "tag", &plan.oid]),
        fixture.git(&["cat-file", "tag", &plan.oid])
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), local);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "keep dirty\n"
    );
}

#[test]
fn local_tag_delete_preserves_remote_tag_commits_head_index_and_dirty_work() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Preserve object",
        &base,
    ]);
    fixture.git(&["tag", "keep", &head]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        "refs/tags/release:refs/tags/release",
    ]);
    fs::write(fixture.0.join("file"), "precious dirty\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index_bytes = fs::read(fixture.0.join(".git/index")).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let oid = before.references[index].oid.clone().unwrap();
    assert!(repo
        .delete_local_tag(&runner, &before, index, false)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    repo.delete_local_tag(&runner, &before, index, true)
        .unwrap();
    let mut expected = before.clone();
    expected
        .references
        .retain(|r| r.name != b"refs/tags/release");
    assert_eq!(repo.snapshot(&runner).unwrap(), expected);
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), oid);
    assert_eq!(fixture.git(&["cat-file", "-t", &oid]), "tag");
    assert_eq!(fixture.git(&["cat-file", "-t", &base]), "commit");
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), index_bytes);
    assert_eq!(
        fs::read_to_string(fixture.0.join("file")).unwrap(),
        "precious dirty\n"
    );
    assert!(repo
        .delete_local_tag(&runner, &before, index, true)
        .is_err());
}

#[cfg(unix)]
#[test]
fn local_tag_delete_refuses_alias_locks_stale_selection_and_competing_oid() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fixture.git(&["symbolic-ref", "refs/tags/alias", "refs/heads/main"]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let alias = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/alias")
        .unwrap();
    assert!(repo
        .delete_local_tag(&runner, &before, alias, true)
        .is_err());
    assert!(repo
        .delete_local_tag(&runner, &before, usize::MAX, true)
        .is_err());
    let lock = fixture.0.join(".git/refs/tags/release.lock");
    fs::write(&lock, "keep lock").unwrap();
    assert!(repo
        .delete_local_tag(&runner, &before, index, true)
        .is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "keep lock");
    fs::remove_file(lock).unwrap();
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    assert!(repo
        .delete_local_tag(&runner, &before, index, true)
        .is_err());
    let wrapper = fixture.0.join(".git/local-tag-delete-race");
    let script = format!(
        r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'update-ref' in args and '--stdin' in args:
    subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/release',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#,
        root = fixture.0.to_str().unwrap(),
        base = base
    );
    fs::write(&wrapper, script).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let fresh = repo.snapshot(&runner).unwrap();
    let index = fresh
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    assert!(repo.delete_local_tag(&runner, &fresh, index, true).is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap().head, fresh.head);
}

#[cfg(unix)]
#[test]
fn local_tag_delete_preserves_lossy_lookalike_reference() {
    use std::os::unix::ffi::OsStringExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let name = b"refs/tags/release-\xff".to_vec();
    assert!(Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .arg("update-ref")
        .arg(std::ffi::OsString::from_vec(name.clone()))
        .arg(&base)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap()
        .success());
    fixture.git(&["tag", "release-�", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == name)
        .unwrap();
    repo.delete_local_tag(&runner, &before, index, true)
        .unwrap();
    let mut expected = before.clone();
    expected.references.retain(|r| r.name != name);
    assert_eq!(repo.snapshot(&runner).unwrap(), expected);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release-�"]), head);
}

#[test]
fn remote_tag_delete_uses_server_annotation_and_preserves_local_data_and_other_refs() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release/日本",
        "-m",
        "Server annotation",
        &base,
    ]);
    let server_oid = fixture.git(&["rev-parse", "refs/tags/release/日本"]);
    fixture.git(&[
        "push",
        "team",
        "refs/tags/release/日本",
        &format!("{head}:refs/heads/keep"),
        &format!("{head}:refs/tags/keep"),
    ]);
    fixture.git(&["update-ref", "refs/tags/release/日本", &head]);
    fs::write(fixture.0.join("file"), "staged keep\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "working keep\n").unwrap();
    let index_bytes = fs::read(repo.git_dir.join("index")).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == "refs/tags/release/日本".as_bytes())
        .unwrap();
    let destination = || TagDestination {
        revision: &inventory.revision,
        handle: &inventory.entries[0].handle,
        allow_system_helpers: false,
    };
    let plan = repo
        .prepare_remote_tag_delete(&runner, &before, index, destination())
        .unwrap();
    assert_eq!(plan.oid, server_oid);
    assert_eq!(plan.local_oid.as_deref(), Some(head.as_str()));
    assert_ne!(Some(&plan.oid), plan.local_oid.as_ref());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert!(repo.apply_remote_tag_delete(&runner, &plan, false).is_err());
    assert_eq!(
        bare.git(&["rev-parse", "refs/tags/release/日本"]),
        server_oid
    );
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(
        bare.git(&["for-each-ref", "--format=%(refname)"]),
        "refs/heads/keep\nrefs/tags/keep"
    );
    assert_eq!(bare.git(&["cat-file", "-t", &server_oid]), "tag");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release/日本"]), head);
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), index_bytes);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"working keep\n");
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert!(repo
        .prepare_remote_tag_delete(&runner, &before, index, destination())
        .is_err());
}

#[test]
fn remote_tag_delete_refuses_stale_local_server_configuration_and_invalid_selections() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["tag", "release", &head]);
    fixture.git(&["push", "team", "refs/tags/release"]);
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let destination = || TagDestination {
        revision: &inventory.revision,
        handle: &inventory.entries[0].handle,
        allow_system_helpers: false,
    };
    assert!(repo
        .prepare_remote_tag_delete(&runner, &before, usize::MAX, destination())
        .is_err());
    assert!(repo
        .prepare_remote_tag_delete(&runner, &before, 0, destination())
        .is_err());
    assert!(repo
        .prepare_remote_tag_delete(
            &runner,
            &before,
            index,
            TagDestination {
                revision: "stale",
                ..destination()
            }
        )
        .is_err());
    assert!(repo
        .prepare_remote_tag_delete(
            &runner,
            &before,
            index,
            TagDestination {
                handle: "invented",
                ..destination()
            }
        )
        .is_err());
    let plan = repo
        .prepare_remote_tag_delete(&runner, &before, index, destination())
        .unwrap();
    fixture.git(&["update-ref", "refs/tags/release", &base]);
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    bare.git(&["update-ref", "refs/tags/release", &base]);
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), base);
    bare.git(&["update-ref", "refs/tags/release", &head]);
    fixture.git(&["config", "remote.team.pushurl", "/different destination"]);
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn remote_tag_delete_exact_lease_preserves_concurrent_server_retargeting() {
    use gitdesk_core::remotes::TagDestination;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["tag", "release", &head]);
    fixture.git(&["push", "team", "refs/tags/release"]);
    let wrapper = fixture.0.join(".git/tag-delete-race-git");
    fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'push' in args:
    subprocess.run(['/usr/bin/git','-C',{bare:?},'update-ref','refs/tags/release',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#, bare=bare.0.to_str().unwrap(), base=base)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let plan = repo
        .prepare_remote_tag_delete(
            &runner,
            &before,
            index,
            TagDestination {
                revision: &inventory.revision,
                handle: &inventory.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn remote_tag_delete_targets_only_selected_remote_and_respects_offline_policy() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, _, head) = branch_fixture();
    let first = Fixture::new();
    let second = Fixture::new();
    first.git(&["init", "--bare"]);
    second.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "first", first.0.to_str().unwrap()]);
    fixture.git(&["remote", "add", "second", second.0.to_str().unwrap()]);
    fixture.git(&["tag", "release", &head]);
    fixture.git(&["push", "first", "refs/tags/release"]);
    fixture.git(&["push", "second", "refs/tags/release"]);
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.remotes(&runner).unwrap();
    let remote = inventory
        .entries
        .iter()
        .find(|r| r.name == "second")
        .unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let destination = || TagDestination {
        revision: &inventory.revision,
        handle: &remote.handle,
        allow_system_helpers: false,
    };
    let plan = repo
        .prepare_remote_tag_delete(&runner, &before, index, destination())
        .unwrap();
    let mut policy = runner.configuration().unwrap();
    policy.network.offline = true;
    runner
        .reconfigure(policy.clone(), || Ok::<(), GitError>(()))
        .unwrap();
    assert!(repo
        .prepare_remote_tag_delete(&runner, &before, index, destination())
        .is_err());
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert_eq!(second.git(&["rev-parse", "refs/tags/release"]), head);
    policy.network.offline = false;
    runner
        .reconfigure(policy, || Ok::<(), GitError>(()))
        .unwrap();
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(first.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(second.git(&["for-each-ref", "--format=%(refname)"]), "");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn remote_tag_inventory_deletes_remote_only_annotation_without_fetch_or_local_changes() {
    use gitdesk_core::remotes::TagDestination;
    let (source, _, _, _, head) = branch_fixture();
    let (fixture, runner, repo, _, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    source.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release/日本",
        "-m",
        "Server-only annotation",
        &head,
    ]);
    source.git(&[
        "push",
        bare.0.to_str().unwrap(),
        "refs/tags/release/日本",
        &format!("{head}:refs/heads/keep"),
    ]);
    let server_oid = bare.git(&["rev-parse", "refs/tags/release/日本"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fs::write(fixture.0.join("file"), "staged keep\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "dirty keep\n").unwrap();
    let index_bytes = fs::read(repo.git_dir.join("index")).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let remotes = repo.remotes(&runner).unwrap();
    let config = fs::read(repo.common_dir.join("config")).unwrap();
    let fetch_head = repo.git_dir.join("FETCH_HEAD");
    assert!(!fetch_head.exists());
    let inventory = repo
        .remote_tags(
            &runner,
            &before,
            TagDestination {
                revision: &remotes.revision,
                handle: &remotes.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    assert_eq!(inventory.entries.len(), 1);
    assert_eq!(inventory.entries[0].oid, server_oid);
    assert!(inventory.entries[0].local_oid.is_none());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert!(!Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["cat-file", "-e", &server_oid])
        .output()
        .unwrap()
        .status
        .success());
    let plan = repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .unwrap();
    assert!(plan.local_oid.is_none());
    assert_eq!(plan.oid, server_oid);
    assert!(repo.apply_remote_tag_delete(&runner, &plan, false).is_err());
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(
        bare.git(&["for-each-ref", "--format=%(refname)"]),
        "refs/heads/keep"
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), index_bytes);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"dirty keep\n");
    assert_eq!(fs::read(repo.common_dir.join("config")).unwrap(), config);
    assert!(!fetch_head.exists());
    assert!(repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .is_err());
}

#[test]
fn remote_tag_inventory_reports_local_matches_and_differences_and_rejects_stale_choices() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["tag", "same", &head]);
    fixture.git(&["tag", "different", &base]);
    fixture.git(&[
        "push",
        "team",
        "refs/tags/same",
        "refs/tags/different",
        &format!("{head}:refs/tags/remote-only"),
    ]);
    fixture.git(&["update-ref", "refs/tags/different", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let remotes = repo.remotes(&runner).unwrap();
    let destination = || TagDestination {
        revision: &remotes.revision,
        handle: &remotes.entries[0].handle,
        allow_system_helpers: false,
    };
    let inventory = repo.remote_tags(&runner, &before, destination()).unwrap();
    assert_eq!(inventory.entries.len(), 3);
    assert_eq!(inventory.entries[0].name, "refs/tags/different");
    assert_eq!(
        inventory.entries[0].local_oid.as_deref(),
        Some(head.as_str())
    );
    assert_eq!(inventory.entries[0].oid, base);
    assert!(inventory.entries[1].local_oid.is_none());
    assert_eq!(
        inventory.entries[2].oid,
        inventory.entries[2].local_oid.clone().unwrap()
    );
    assert!(repo
        .prepare_inventory_tag_delete(&runner, &inventory, usize::MAX)
        .is_err());
    bare.git(&["update-ref", "refs/tags/remote-only", &base]);
    assert!(repo
        .prepare_inventory_tag_delete(&runner, &inventory, 1)
        .is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/remote-only"]), base);
    fixture.git(&["branch", "new-local", &head]);
    assert!(repo
        .prepare_inventory_tag_delete(&runner, &inventory, 2)
        .is_err());
    assert!(repo.remote_tags(&runner, &before, destination()).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/same"]), head);
}

#[test]
fn remote_tag_inventory_supports_unborn_empty_then_remote_only_refs_and_offline_refusal() {
    use gitdesk_core::remotes::TagDestination;
    let fixture = Fixture::new();
    fixture.git(&["init"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(before.head.is_none());
    let remotes = repo.remotes(&runner).unwrap();
    let destination = || TagDestination {
        revision: &remotes.revision,
        handle: &remotes.entries[0].handle,
        allow_system_helpers: false,
    };
    assert!(repo
        .remote_tags(&runner, &before, destination())
        .unwrap()
        .entries
        .is_empty());
    let (source, _, _, _, head) = branch_fixture();
    source.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/tags/release"),
    ]);
    let inventory = repo.remote_tags(&runner, &before, destination()).unwrap();
    let plan = repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .unwrap();
    let mut config = runner.configuration().unwrap();
    config.network.offline = true;
    runner
        .reconfigure(config.clone(), || Ok::<(), GitError>(()))
        .unwrap();
    assert!(repo.remote_tags(&runner, &before, destination()).is_err());
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    config.network.offline = false;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert!(!repo.git_dir.join("index").exists());
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
}

#[cfg(unix)]
#[test]
fn remote_only_tag_inventory_lease_rejects_retargeting_between_review_and_push() {
    use gitdesk_core::remotes::TagDestination;
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    fixture.git(&["push", "team", &format!("{head}:refs/tags/release")]);
    let wrapper = fixture.0.join(".git/server-only-race-git");
    fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'push' in args:
    subprocess.run(['/usr/bin/git','-C',{bare:?},'update-ref','refs/tags/release',{base:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#, bare=bare.0.to_str().unwrap(), base=base)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let remotes = repo.remotes(&runner).unwrap();
    let inventory = repo
        .remote_tags(
            &runner,
            &before,
            TagDestination {
                revision: &remotes.revision,
                handle: &remotes.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    let plan = repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .unwrap();
    assert!(plan.local_oid.is_none());
    assert!(repo.apply_remote_tag_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release"]), base);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn remote_tag_inventory_is_bound_to_selected_server_and_configuration_revision() {
    use gitdesk_core::remotes::TagDestination;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let first = Fixture::new();
    let second = Fixture::new();
    first.git(&["init", "--bare"]);
    second.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "one", first.0.to_str().unwrap()]);
    fixture.git(&["remote", "add", "two", second.0.to_str().unwrap()]);
    fixture.git(&["push", "one", &format!("{head}:refs/tags/release")]);
    fixture.git(&["push", "two", &format!("{base}:refs/tags/release")]);
    let before = repo.snapshot(&runner).unwrap();
    let remotes = repo.remotes(&runner).unwrap();
    let remote = remotes.entries.iter().find(|r| r.name == "two").unwrap();
    let inventory = repo
        .remote_tags(
            &runner,
            &before,
            TagDestination {
                revision: &remotes.revision,
                handle: &remote.handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    assert_eq!(inventory.entries[0].oid, base);
    fixture.git(&["remote", "set-url", "two", first.0.to_str().unwrap()]);
    assert!(repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .is_err());
    fixture.git(&["remote", "set-url", "two", second.0.to_str().unwrap()]);
    let plan = repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .unwrap();
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(second.git(&["for-each-ref", "--format=%(refname)"]), "");
    assert_eq!(first.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn remote_only_tag_inventory_and_deletion_support_sha256_object_ids() {
    use gitdesk_core::remotes::TagDestination;
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!("SHA-256 remote tag fixture unavailable: installed-Git probe did not succeed");
        return;
    }
    let source = Fixture::new();
    let local = Fixture::new();
    let bare = Fixture::new();
    source.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    local.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    bare.git(&["init", "--bare", "--object-format=sha256", "--template="]);
    source.git(&["config", "user.name", "Fixture"]);
    source.git(&["config", "user.email", "fixture@example.invalid"]);
    source.git(&[
        "-c",
        "core.hooksPath=",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "sha256 source",
    ]);
    let head = source.git(&["rev-parse", "HEAD"]);
    assert_eq!(head.len(), 64);
    source.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{head}:refs/tags/release"),
    ]);
    local.git(&["remote", "add", "team", bare.0.to_str().unwrap()]);
    let repo = Repository::open(&runner, &local.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let remotes = repo.remotes(&runner).unwrap();
    let inventory = repo
        .remote_tags(
            &runner,
            &before,
            TagDestination {
                revision: &remotes.revision,
                handle: &remotes.entries[0].handle,
                allow_system_helpers: false,
            },
        )
        .unwrap();
    assert_eq!(inventory.entries[0].oid, head);
    let plan = repo
        .prepare_inventory_tag_delete(&runner, &inventory, 0)
        .unwrap();
    repo.apply_remote_tag_delete(&runner, &plan, true).unwrap();
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_commit_target_peels_lightweight_annotated_and_nested_annotations_read_only() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["tag", "light", &base]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release/日本",
        "-m",
        "Annotation preserved",
        &base,
    ]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "nested",
        "-m",
        "Nested annotation",
        "refs/tags/release/日本",
    ]);
    fs::write(fixture.0.join("file"), "dirty bytes\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    for name in [
        "refs/tags/light",
        "refs/tags/release/日本",
        "refs/tags/nested",
    ] {
        let index = before
            .references
            .iter()
            .position(|r| r.name == name.as_bytes())
            .unwrap();
        let target = repo.tag_commit_target(&runner, &before, index).unwrap();
        assert_eq!(target.commit_oid, base);
        assert_eq!(target.tag_oid, fixture.git(&["rev-parse", name]));
        assert_eq!(target.name, name.as_bytes());
        assert_eq!(repo.snapshot(&runner).unwrap(), before);
    }
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"dirty bytes\n");
}

#[test]
fn branch_from_tag_preserves_tag_objects_index_and_work_without_switching() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Keep annotation",
        &base,
    ]);
    let tag_oid = fixture.git(&["rev-parse", "refs/tags/release"]);
    let tag_bytes = fixture.git(&["cat-file", "tag", &tag_oid]);
    fs::write(fixture.0.join("file"), "staged keep\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "working keep\n").unwrap();
    let index_bytes = fs::read(repo.git_dir.join("index")).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    repo.create_branch_from_tag(&runner, &target, "inspect/release", false)
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head.as_deref(), Some(head.as_str()));
    assert_eq!(after.branch, before.branch);
    assert_eq!(after.files, before.files);
    assert_eq!(after.references.len(), before.references.len() + 1);
    assert_eq!(
        fixture.git(&["rev-parse", "refs/heads/inspect/release"]),
        base
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), tag_oid);
    assert_eq!(fixture.git(&["cat-file", "tag", &tag_oid]), tag_bytes);
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), index_bytes);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"working keep\n");
}

#[test]
fn tag_checkout_requires_confirmation_and_refuses_dirty_overwrites_and_existing_locks() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Release",
        &base,
    ]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert!(repo.checkout_tag(&runner, &target, false).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    let lock = repo.git_dir.join("index.lock");
    fs::write(&lock, "owned by another process").unwrap();
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        "owned by another process"
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fs::remove_file(&lock).unwrap();
    fs::write(fixture.0.join("file"), "dirty must stay\n").unwrap();
    let dirty = repo.snapshot(&runner).unwrap();
    let dirty_index = dirty
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo
        .tag_commit_target(&runner, &dirty, dirty_index)
        .unwrap();
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert!(repo
        .create_branch_from_tag(&runner, &target, "refused-switch", true)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), dirty);
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"dirty must stay\n"
    );
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    fs::write(fixture.0.join("file"), "next\n").unwrap();
    let clean = repo.snapshot(&runner).unwrap();
    let target = repo.tag_commit_target(&runner, &clean, index).unwrap();
    repo.checkout_tag(&runner, &target, true).unwrap();
    let detached = repo.snapshot(&runner).unwrap();
    assert_eq!(detached.branch, "(detached)");
    assert_eq!(detached.head.as_deref(), Some(base.as_str()));
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"base\n");
    assert_eq!(
        fixture.git(&["rev-parse", &format!("refs/heads/{}", before.branch)]),
        head
    );
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release"]),
        target.tag_oid
    );
}

#[test]
fn branch_and_switch_from_tag_keeps_compatible_staged_work_and_creates_no_upstream() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["tag", "release", &head]);
    fs::write(fixture.0.join("extra"), "staged data\n").unwrap();
    fixture.git(&["add", "extra"]);
    fs::write(fixture.0.join("file"), "compatible dirty\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    repo.create_branch_from_tag(&runner, &target, "inspect/release", true)
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.branch, "inspect/release");
    assert_eq!(after.head, before.head);
    assert_eq!(after.files, before.files);
    assert_eq!(fixture.git(&["show", ":extra"]), "staged data");
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"compatible dirty\n"
    );
    let reference = after
        .references
        .iter()
        .find(|r| r.name == b"refs/heads/inspect/release")
        .unwrap();
    assert!(reference.upstream.is_none());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
}

#[test]
fn tag_targets_refuse_noncommit_symbolic_stale_and_forged_selections() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    fixture.git(&["tag", "blob", &blob]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "annotated-blob",
        "-m",
        "Not a commit",
        &blob,
    ]);
    fixture.git(&["symbolic-ref", "refs/tags/alias", "refs/tags/release"]);
    let before = repo.snapshot(&runner).unwrap();
    for name in [
        "refs/tags/blob",
        "refs/tags/annotated-blob",
        "refs/tags/alias",
    ] {
        let index = before
            .references
            .iter()
            .position(|r| r.name == name.as_bytes())
            .unwrap();
        assert!(repo.tag_commit_target(&runner, &before, index).is_err());
    }
    assert!(repo
        .tag_commit_target(&runner, &before, usize::MAX)
        .is_err());
    let branch_index = before
        .references
        .iter()
        .position(|r| r.kind == refs::RefKind::Local)
        .unwrap();
    assert!(repo
        .tag_commit_target(&runner, &before, branch_index)
        .is_err());
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let mut target = repo.tag_commit_target(&runner, &before, index).unwrap();
    target.commit_oid = head.clone();
    assert!(repo
        .create_branch_from_tag(&runner, &target, "forged", false)
        .is_err());
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    let moved = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_branch_from_tag(&runner, &target, "stale", false)
        .is_err());
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), moved);
}

#[cfg(unix)]
#[test]
fn tag_branch_race_keeps_reviewed_commit_and_competing_tag_then_requires_review() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let wrapper = fixture.0.join(".git/tag-branch-race-git");
    fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'update-ref' in args and '--stdin' in args:
    subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/release',{head:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#, root=fixture.0.to_str().unwrap(), head=head)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert!(repo
        .create_branch_from_tag(&runner, &target, "reviewed-source", false)
        .is_err());
    assert!(!repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .any(|r| r.name == b"refs/heads/reviewed-source"));
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[cfg(unix)]
#[test]
fn tag_commit_target_preserves_distinct_byte_names_and_unicode_lookalikes() {
    use std::os::unix::ffi::OsStringExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let raw = b"refs/tags/release-\xff";
    let out = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .arg("update-ref")
        .arg(std::ffi::OsString::from_vec(raw.to_vec()))
        .arg(&base)
        .output()
        .unwrap();
    assert!(out.status.success());
    fixture.git(&["tag", "release-\u{fffd}", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == raw)
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert_eq!(target.name, raw);
    assert_eq!(target.commit_oid, base);
    repo.create_branch_from_tag(&runner, &target, "byte-source", false)
        .unwrap();
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/byte-source"]), base);
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release-\u{fffd}"]),
        head
    );
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(
        after
            .references
            .iter()
            .find(|r| r.name == raw)
            .unwrap()
            .oid
            .as_deref(),
        Some(base.as_str())
    );
}

#[test]
fn tag_target_operations_refuse_active_operations_filters_and_existing_branches() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert!(repo
        .create_branch_from_tag(&runner, &target, &before.branch, false)
        .is_err());
    for name in ["--force", "bad name", "bad..ref"] {
        assert!(repo
            .create_branch_from_tag(&runner, &target, name, false)
            .is_err());
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fs::write(repo.git_dir.join("MERGE_HEAD"), format!("{head}\n")).unwrap();
    assert!(repo.tag_commit_target(&runner, &before, index).is_err());
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert!(repo
        .create_branch_from_tag(&runner, &target, "during-merge", false)
        .is_err());
    fs::remove_file(repo.git_dir.join("MERGE_HEAD")).unwrap();
    let marker = fixture.0.join("filter-must-not-run");
    fixture.git(&[
        "config",
        "filter.untrusted.smudge",
        &format!("touch {}", marker.to_str().unwrap()),
    ]);
    fs::write(fixture.0.join(".gitattributes"), "file filter=untrusted\n").unwrap();
    let filtered = repo.snapshot(&runner).unwrap();
    let index = filtered
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &filtered, index).unwrap();
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert!(repo
        .create_branch_from_tag(&runner, &target, "filtered-switch", true)
        .is_err());
    assert!(!marker.exists());
    assert_eq!(repo.snapshot(&runner).unwrap(), filtered);
    repo.create_branch_from_tag(&runner, &target, "no-checkout-safe", false)
        .unwrap();
    assert!(!marker.exists());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn tag_checkout_refuses_to_replace_an_untracked_file() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fixture.git(&["rm", "file"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "Remove file in current branch",
    ]);
    fs::write(fixture.0.join("file"), "untracked data must stay\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert!(repo.checkout_tag(&runner, &target, true).is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"untracked data must stay\n"
    );
}

#[test]
fn tag_branch_and_detached_checkout_support_actual_sha256_sources() {
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!("SHA-256 tag target fixture unavailable: installed-Git probe did not succeed");
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "SHA256 source",
    ]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "SHA256 annotation",
        &head,
    ]);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &before, index).unwrap();
    assert_eq!(target.commit_oid.len(), 64);
    assert_eq!(target.tag_oid.len(), 64);
    repo.create_branch_from_tag(&runner, &target, "from-sha256-tag", false)
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    let index = after
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let target = repo.tag_commit_target(&runner, &after, index).unwrap();
    repo.checkout_tag(&runner, &target, true).unwrap();
    let detached = repo.snapshot(&runner).unwrap();
    assert_eq!(detached.head.as_deref(), Some(head.as_str()));
    assert_eq!(detached.branch, "(detached)");
    assert_eq!(
        fixture.git(&["rev-parse", "refs/heads/from-sha256-tag"]),
        head
    );
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release"]),
        target.tag_oid
    );
}

#[test]
fn tag_details_preserve_annotation_tagger_and_untrusted_text_without_worktree_changes() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    let message = "Release 日本\r\n\n<script>untrusted text</script>\n";
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release/日本",
        "--cleanup=verbatim",
        "-m",
        message,
        &base,
    ]);
    fs::write(fixture.0.join("file"), "staged keep\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "working keep\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index_bytes = fs::read(repo.git_dir.join("index")).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == "refs/tags/release/日本".as_bytes())
        .unwrap();
    let details = repo.tag_details(&runner, &before, index).unwrap();
    assert_eq!(details.target_oid, base);
    assert_eq!(details.target_type, "commit");
    assert_eq!(details.object_type, "tag");
    let annotation = details.annotation.unwrap();
    assert_eq!(annotation.message, message);
    assert_eq!(annotation.name, "release/日本");
    assert!(annotation.tagger.unwrap().identity.contains('@'));
    assert!(!annotation.lossy);
    assert!(!annotation.signature_present);
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), index_bytes);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"working keep\n");
}

#[test]
fn tag_details_support_lightweight_blob_and_nested_targets_without_reading_blob_content() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    fixture.git(&["tag", "light", &base]);
    fixture.git(&["tag", "blob", &blob]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "inner",
        "-m",
        "Inner annotation",
        &base,
    ]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "outer",
        "-m",
        "Outer annotation",
        "refs/tags/inner",
    ]);
    let before = repo.snapshot(&runner).unwrap();
    for (name, oid, kind) in [
        ("refs/tags/light", base.as_str(), "commit"),
        ("refs/tags/blob", blob.as_str(), "blob"),
        ("refs/tags/outer", base.as_str(), "commit"),
    ] {
        let index = before
            .references
            .iter()
            .position(|r| r.name == name.as_bytes())
            .unwrap();
        let details = repo.tag_details(&runner, &before, index).unwrap();
        assert_eq!(details.target_oid, oid);
        assert_eq!(details.target_type, kind);
        if name.ends_with("outer") {
            let a = details.annotation.unwrap();
            assert_eq!(a.object_type, "tag");
            assert_eq!(a.message, "Outer annotation\n");
        } else {
            assert!(details.annotation.is_none());
        }
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_details_refuse_stale_symbolic_wrong_selection_and_oversized_annotations() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fixture.git(&["symbolic-ref", "refs/tags/alias", "refs/tags/release"]);
    let message_file = fixture.0.join(".git/large-annotation");
    fs::write(&message_file, "x".repeat(256 * 1024)).unwrap();
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "large",
        "-F",
        message_file.to_str().unwrap(),
    ]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo.tag_details(&runner, &before, usize::MAX).is_err());
    let branch = before
        .references
        .iter()
        .position(|r| r.kind == refs::RefKind::Local)
        .unwrap();
    assert!(repo.tag_details(&runner, &before, branch).is_err());
    let alias = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/alias")
        .unwrap();
    assert!(repo.tag_details(&runner, &before, alias).is_err());
    let large = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/large")
        .unwrap();
    assert_eq!(
        repo.tag_details(&runner, &before, large).unwrap_err().kind,
        ErrorKind::OutputLimit
    );
    let release = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    assert!(repo.tag_details(&runner, &before, release).is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
}

#[test]
fn tag_details_distinguish_signature_presence_without_verifying_and_allow_operation_inspection() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let message = "Review me\n\n-----BEGIN PGP SIGNATURE-----\nnot cryptographic proof\n-----END PGP SIGNATURE-----\n";
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "--cleanup=verbatim",
        "-m",
        message,
        &base,
    ]);
    fs::write(repo.git_dir.join("MERGE_HEAD"), format!("{head}\n")).unwrap();
    let marker = fixture.0.join("verifier-must-not-run");
    fixture.git(&[
        "config",
        "gpg.program",
        &format!("touch {}", marker.to_str().unwrap()),
    ]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let annotation = repo
        .tag_details(&runner, &before, index)
        .unwrap()
        .annotation
        .unwrap();
    assert!(annotation.signature_present);
    assert_eq!(annotation.message, message);
    assert!(!marker.exists());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn tag_details_inspection_blocks_transport_and_preserves_competing_ref_during_read() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Annotation",
        &base,
    ]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let wrapper = fixture.0.join(".git/tag-inspection-race-git");
    fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if '--no-replace-objects' in args and 'cat-file' in args:
    assert os.environ.get('GIT_NO_LAZY_FETCH')=='1'
    assert os.environ.get('GIT_ALLOW_PROTOCOL')==''
    if 'tag' in args:
        subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/release',{head:?}],check=True)
os.execv('/usr/bin/git',['git']+args)
"#, root=fixture.0.to_str().unwrap(), head=head)).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    assert!(repo.tag_details(&runner, &before, index).is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
}

#[test]
fn tag_details_read_original_objects_despite_replacement_refs_and_work_offline() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Original annotation",
        &base,
    ]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "other",
        "-m",
        "Replacement annotation",
        &head,
    ]);
    let original = fixture.git(&["rev-parse", "refs/tags/release"]);
    let replacement = fixture.git(&["rev-parse", "refs/tags/other"]);
    fixture.git(&["replace", &original, &replacement]);
    let mut config = runner.configuration().unwrap();
    config.network.offline = true;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let details = repo.tag_details(&runner, &before, index).unwrap();
    assert_eq!(details.target_oid, base);
    assert_eq!(details.annotation.unwrap().message, "Original annotation\n");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn tag_details_keep_non_utf8_message_bytes_read_only_and_select_distinct_byte_names() {
    use std::{io::Write, os::unix::ffi::OsStringExt, process::Stdio};
    let (fixture, runner, repo, base, head) = branch_fixture();
    let mut raw = format!("object {base}\ntype commit\ntag raw-name\ntagger Fixture <fixture@example.invalid> 1700000000 +0700\n\nByte ").into_bytes();
    raw.extend([255, 0, b'\n']);
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["hash-object", "-t", "tag", "-w", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&raw).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let oid = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let name = b"refs/tags/release-\xff";
    assert!(Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .arg("update-ref")
        .arg(std::ffi::OsString::from_vec(name.to_vec()))
        .arg(&oid)
        .status()
        .unwrap()
        .success());
    fixture.git(&["tag", "release-\u{fffd}", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == name)
        .unwrap();
    let details = repo.tag_details(&runner, &before, index).unwrap();
    assert_eq!(details.name, name);
    assert_eq!(details.oid, oid);
    assert_eq!(details.target_oid, base);
    let annotation = details.annotation.unwrap();
    assert!(annotation.lossy);
    assert!(annotation.message.contains('\u{fffd}'));
    assert!(annotation.message.contains('\0'));
    let original = runner
        .run(
            Some(&fixture.0),
            ["--no-replace-objects", "cat-file", "tag", &oid],
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(original, raw);
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release-\u{fffd}"]),
        head
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_details_read_actual_sha256_annotation_objects() {
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!("SHA-256 tag details fixture unavailable: installed-Git probe did not succeed");
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "SHA256 source",
    ]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "SHA256 annotation",
        &head,
    ]);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let details = repo.tag_details(&runner, &before, index).unwrap();
    assert_eq!(details.oid.len(), 64);
    assert_eq!(details.target_oid, head);
    assert_eq!(details.annotation.unwrap().message, "SHA256 annotation\n");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_details_missing_promisor_objects_never_fetch_or_modify_fetch_head() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    // Build an annotation while the target exists, then remove only this fixture's loose object.
    fs::write(
        fixture.0.join("temporary-blob"),
        "unique blob content for missing-object fixture\n",
    )
    .unwrap();
    let blob = fixture.git(&["hash-object", "-w", "temporary-blob"]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "release",
        "-m",
        "Missing target",
        &blob,
    ]);
    fixture.git(&[
        "config",
        "remote.promised.url",
        "/does-not-exist/promisor-fixture",
    ]);
    fixture.git(&["config", "remote.promised.promisor", "true"]);
    fixture.git(&["config", "extensions.partialClone", "promised"]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let fetch_head = repo.git_dir.join("FETCH_HEAD");
    fs::write(&fetch_head, "keep existing fetch metadata\n").unwrap();
    fs::remove_file(
        repo.common_dir
            .join("objects")
            .join(&blob[..2])
            .join(&blob[2..]),
    )
    .unwrap();
    assert!(repo.tag_details(&runner, &before, index).is_err());
    assert_eq!(
        fs::read_to_string(&fetch_head).unwrap(),
        "keep existing fetch metadata\n"
    );
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert!(!repo
        .common_dir
        .join("objects")
        .join(&blob[..2])
        .join(&blob[2..])
        .exists());
}

#[test]
fn annotate_lightweight_tag_preserves_commit_remote_index_work_and_disables_signing_tools() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["tag", "release/日本", &base]);
    fixture.git(&["tag", "keep", &head]);
    fixture.git(&["push", bare.0.to_str().unwrap(), "refs/tags/release/日本"]);
    let marker = fixture.0.join("signing-must-not-run");
    fixture.git(&["config", "tag.gpgSign", "true"]);
    fixture.git(&["config", "tag.forceSignAnnotated", "true"]);
    fixture.git(&[
        "config",
        "gpg.program",
        &format!("touch {}", marker.to_str().unwrap()),
    ]);
    fs::write(fixture.0.join("file"), "staged keep\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "working keep\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index_bytes = fs::read(repo.git_dir.join("index")).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == "refs/tags/release/日本".as_bytes())
        .unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let message = "Reviewed 日本\r\n\nKeep trailing spaces  ";
    let annotation = || TagAnnotation {
        message,
        identity: &identity,
    };
    assert!(repo
        .annotate_lightweight_tag(&runner, &before, index, annotation(), false)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    repo.annotate_lightweight_tag(&runner, &before, index, annotation(), true)
        .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, before.head);
    assert_eq!(after.branch, before.branch);
    assert_eq!(after.files, before.files);
    assert_eq!(after.references.len(), before.references.len());
    let details = repo.tag_details(&runner, &after, index).unwrap();
    assert_eq!(details.object_type, "tag");
    assert_eq!(details.target_oid, base);
    assert_ne!(details.oid, base);
    let body = details.annotation.unwrap();
    assert_eq!(body.message, format!("{message}\n"));
    assert_eq!(body.tagger.unwrap().identity, identity);
    assert!(!body.signature_present);
    assert_eq!(bare.git(&["rev-parse", "refs/tags/release/日本"]), base);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/keep"]), head);
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), index_bytes);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"working keep\n");
    assert!(!marker.exists());
}

#[test]
fn annotate_lightweight_tag_refuses_existing_annotations_invalid_text_identity_and_stale_state() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "already",
        "-m",
        "-----BEGIN PGP SIGNATURE-----\nnot proof",
        &head,
    ]);
    fixture.git(&["symbolic-ref", "refs/tags/alias", "refs/tags/release"]);
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    for name in [b"refs/tags/already".as_slice(), b"refs/tags/alias"] {
        let other = before
            .references
            .iter()
            .position(|r| r.name == name)
            .unwrap();
        assert!(repo
            .annotate_lightweight_tag(
                &runner,
                &before,
                other,
                TagAnnotation {
                    message: "new",
                    identity: &identity
                },
                true
            )
            .is_err());
    }
    for message in [
        "".to_owned(),
        " ".to_owned(),
        "nul\0text".to_owned(),
        "x".repeat(16001),
    ] {
        assert!(repo
            .annotate_lightweight_tag(
                &runner,
                &before,
                index,
                TagAnnotation {
                    message: &message,
                    identity: &identity
                },
                true
            )
            .is_err());
    }
    assert!(repo
        .annotate_lightweight_tag(
            &runner,
            &before,
            usize::MAX,
            TagAnnotation {
                message: "new",
                identity: &identity
            },
            true
        )
        .is_err());
    assert!(repo
        .annotate_lightweight_tag(
            &runner,
            &before,
            index,
            TagAnnotation {
                message: "new",
                identity: "Other <other@example.invalid>"
            },
            true
        )
        .is_err());
    fixture.git(&["config", "user.name", "Changed identity"]);
    assert!(repo
        .annotate_lightweight_tag(
            &runner,
            &before,
            index,
            TagAnnotation {
                message: "new",
                identity: &identity
            },
            true
        )
        .is_err());
    let new_identity = repo.tagger_identity(&runner).unwrap();
    fixture.git(&["update-ref", "refs/tags/release", &head]);
    assert!(repo
        .annotate_lightweight_tag(
            &runner,
            &before,
            index,
            TagAnnotation {
                message: "new",
                identity: &new_identity
            },
            true
        )
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(fixture.git(&["cat-file", "-t", "refs/tags/already"]), "tag");
}

#[test]
fn annotate_lightweight_tag_preserves_existing_ref_lock_and_can_retry_clean_refusal() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let lock = repo.common_dir.join("refs/tags/release.lock");
    fs::write(&lock, "owned elsewhere").unwrap();
    assert!(repo
        .annotate_lightweight_tag(
            &runner,
            &before,
            index,
            TagAnnotation {
                message: "reviewed",
                identity: &identity
            },
            true
        )
        .is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "owned elsewhere");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fs::remove_file(&lock).unwrap();
    repo.annotate_lightweight_tag(
        &runner,
        &before,
        index,
        TagAnnotation {
            message: "reviewed",
            identity: &identity,
        },
        true,
    )
    .unwrap();
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release^{}"]), base);
}

#[cfg(unix)]
#[test]
fn annotate_lightweight_tag_compare_and_swap_preserves_competing_direct_and_symbolic_refs() {
    use std::os::unix::fs::PermissionsExt;
    for symbolic in [false, true] {
        let (fixture, runner, repo, base, head) = branch_fixture();
        fixture.git(&["tag", "release", &base]);
        fixture.git(&["tag", "alias-target", &base]);
        let before = repo.snapshot(&runner).unwrap();
        let index = before
            .references
            .iter()
            .position(|r| r.name == b"refs/tags/release")
            .unwrap();
        let identity = repo.tagger_identity(&runner).unwrap();
        let wrapper = fixture.0.join(".git/annotation-race-git");
        fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'update-ref' in args and '--stdin' in args:
    mutation=['symbolic-ref','refs/tags/release','refs/tags/alias-target'] if {symbolic} else ['update-ref','refs/tags/release',{head:?}]
    subprocess.run(['/usr/bin/git','-C',{root:?}]+mutation,check=True)
os.execv('/usr/bin/git',['git']+args)
"#, symbolic=if symbolic {"True"} else {"False"}, head=head, root=fixture.0.to_str().unwrap())).unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
        let mut config = runner.configuration().unwrap();
        config.executable = wrapper;
        runner
            .reconfigure(config, || Ok::<(), GitError>(()))
            .unwrap();
        assert!(repo
            .annotate_lightweight_tag(
                &runner,
                &before,
                index,
                TagAnnotation {
                    message: "reviewed annotation",
                    identity: &identity
                },
                true
            )
            .is_err());
        if symbolic {
            assert_eq!(
                fixture.git(&["symbolic-ref", "refs/tags/release"]),
                "refs/tags/alias-target"
            );
        } else {
            assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
        }
        assert_eq!(fixture.git(&["rev-parse", "refs/tags/alias-target"]), base);
    }
}

#[cfg(unix)]
#[test]
fn annotate_lightweight_tag_preserves_non_utf8_ref_selection_and_unicode_neighbor() {
    use std::os::unix::ffi::OsStringExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let name = b"refs/tags/release-\xff";
    assert!(Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .arg("update-ref")
        .arg(std::ffi::OsString::from_vec(name.to_vec()))
        .arg(&base)
        .status()
        .unwrap()
        .success());
    fixture.git(&["tag", "release-\u{fffd}", &head]);
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == name)
        .unwrap();
    repo.annotate_lightweight_tag(
        &runner,
        &before,
        index,
        TagAnnotation {
            message: "Byte-safe annotation",
            identity: &identity,
        },
        true,
    )
    .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    let details = repo.tag_details(&runner, &after, index).unwrap();
    assert_eq!(details.name, name);
    assert_eq!(details.target_oid, base);
    assert!(details.annotation.unwrap().lossy);
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release-\u{fffd}"]),
        head
    );
}

#[test]
fn annotate_lightweight_tag_supports_actual_sha256_objects() {
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!(
            "SHA-256 tag annotation fixture unavailable: installed-Git probe did not succeed"
        );
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "SHA256 source",
    ]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["tag", "release", &head]);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    repo.annotate_lightweight_tag(
        &runner,
        &before,
        index,
        TagAnnotation {
            message: "SHA256 annotation",
            identity: &identity,
        },
        true,
    )
    .unwrap();
    let after = repo.snapshot(&runner).unwrap();
    let details = repo.tag_details(&runner, &after, index).unwrap();
    assert_eq!(details.oid.len(), 64);
    assert_eq!(details.target_oid, head);
    assert_eq!(details.annotation.unwrap().message, "SHA256 annotation\n");
}

#[cfg(unix)]
#[test]
fn annotate_lightweight_tag_holds_git_ref_lock_while_revalidating_the_source() {
    use std::os::unix::fs::PermissionsExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .references
        .iter()
        .position(|r| r.name == b"refs/tags/release")
        .unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    let wrapper = fixture.0.join(".git/annotation-held-lock-git");
    let marker = fixture.0.join(".git/annotation-lock-observed");
    fs::write(&wrapper, format!(r#"#!/usr/bin/python3
import os,sys,subprocess
args=sys.argv[1:]
if 'status' in args and os.path.exists({lock:?}):
    result=subprocess.run(['/usr/bin/git','-C',{root:?},'update-ref','refs/tags/release',{head:?}],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    assert result.returncode != 0
    open({marker:?},'w').write('competing writer refused while prepared')
os.execv('/usr/bin/git',['git']+args)
"#, lock=repo.common_dir.join("refs/tags/release.lock").to_str().unwrap(), root=fixture.0.to_str().unwrap(), head=head, marker=marker.to_str().unwrap())).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
    repo.annotate_lightweight_tag(
        &runner,
        &before,
        index,
        TagAnnotation {
            message: "reviewed annotation",
            identity: &identity,
        },
        true,
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        "competing writer refused while prepared"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release^{}"]), base);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert!(!repo.common_dir.join("refs/tags/release.lock").exists());
}

#[cfg(unix)]
fn install_ref_audit_wrapper(
    fixture: &Fixture,
    runner: &GitRunner,
    condition: &str,
    mutation: &str,
) {
    use std::os::unix::fs::PermissionsExt;
    let wrapper = fixture.0.join(".git/ref-audit-git");
    let mutation = mutation
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect::<String>();
    fs::write(&wrapper, format!("#!/usr/bin/python3\nimport os,sys,subprocess\nargs=sys.argv[1:]\nif {condition}:\n{mutation}os.execv('/usr/bin/git',['git']+args)\n")).unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).unwrap();
    let mut config = runner.configuration().unwrap();
    config.executable = wrapper;
    runner
        .reconfigure(config, || Ok::<(), GitError>(()))
        .unwrap();
}

#[cfg(unix)]
#[test]
fn audit_local_tag_delete_preserves_same_oid_symbolic_substitution() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fixture.git(&["tag", "keep", &base]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/tags/release','refs/tags/keep'],check=True)", fixture.0.to_str().unwrap()));
    let before = repo.snapshot(&runner).unwrap();
    let index = branch_index(&before, b"refs/tags/release");
    assert!(repo
        .delete_local_tag(&runner, &before, index, true)
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/tags/release"]),
        "refs/tags/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/keep"]), base);
}

#[cfg(unix)]
#[test]
fn audit_lightweight_creation_preserves_competing_dangling_symbolic_ref() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/tags/new-tag','refs/tags/missing'],check=True)", fixture.0.to_str().unwrap()));
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_lightweight_tag(&runner, &before, "new-tag", &head)
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/tags/new-tag"]),
        "refs/tags/missing"
    );
}

#[cfg(unix)]
#[test]
fn audit_prune_aborts_whole_batch_after_symbolic_substitution() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["branch", "keep", &base]);
    fixture.git(&["update-ref", "refs/remotes/origin/a", &base]);
    fixture.git(&["update-ref", "refs/remotes/origin/b", &base]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/remotes/origin/a','refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    let remotes = repo.remotes(&runner).unwrap();
    let plan = repo
        .prepare_prune(
            &runner,
            &remotes.revision,
            &remotes.entries[0].handle,
            false,
        )
        .unwrap();
    assert_eq!(plan.preview.candidates.len(), 2);
    assert!(repo.apply_prune(&runner, &plan, true).is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/remotes/origin/a"]),
        "refs/heads/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/remotes/origin/b"]), base);
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), base);
}

#[cfg(unix)]
#[test]
fn audit_remote_delete_preserves_symbolic_tracking_replacement_after_server_success() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/topic"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["branch", "keep", &base]);
    fixture.git(&["update-ref", "refs/remotes/origin/topic", &base]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/remotes/origin/topic','refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    let before = repo.snapshot(&runner).unwrap();
    let index = branch_index(&before, b"refs/remotes/origin/topic");
    let plan = repo
        .prepare_remote_delete(&runner, &before, index, false)
        .unwrap();
    assert!(repo.apply_remote_delete(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["for-each-ref", "--format=%(refname)"]), "");
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/remotes/origin/topic"]),
        "refs/heads/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), base);
}

#[cfg(unix)]
#[test]
fn audit_push_preserves_symbolic_tracking_replacement_after_server_success() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let bare = Fixture::new();
    bare.git(&["init", "--bare"]);
    fixture.git(&[
        "push",
        bare.0.to_str().unwrap(),
        &format!("{base}:refs/heads/main"),
    ]);
    fixture.git(&["remote", "add", "origin", bare.0.to_str().unwrap()]);
    fixture.git(&["branch", "keep", &base]);
    fixture.git(&["update-ref", "refs/remotes/origin/main", &base]);
    fixture.git(&["branch", "--set-upstream-to=origin/main"]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/remotes/origin/main','refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    let plan = repo.prepare_push(&runner).unwrap();
    assert!(repo.apply_push(&runner, &plan, true).is_err());
    assert_eq!(bare.git(&["rev-parse", "refs/heads/main"]), head);
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/remotes/origin/main"]),
        "refs/heads/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), base);
}

#[cfg(unix)]
#[test]
fn audit_commit_publication_never_dereferences_competing_branch_alias() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["branch", "keep", &head]);
    fs::write(fixture.0.join("file"), "staged review\n").unwrap();
    fixture.git(&["add", "file"]);
    let branch = repo.snapshot(&runner).unwrap().branch;
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and 'GitDesk: commit' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref',{:?},'refs/heads/keep'],check=True)", fixture.0.to_str().unwrap(), format!("refs/heads/{branch}")));
    let plan = repo.prepare_commit(&runner, "Reviewed", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", &format!("refs/heads/{branch}")]),
        "refs/heads/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), head);
    assert_eq!(fixture.git(&["show", ":file"]), "staged review");
}

#[cfg(unix)]
#[test]
fn audit_commit_publication_refuses_same_oid_head_redirection() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["branch", "keep", &head]);
    fs::write(fixture.0.join("file"), "staged review\n").unwrap();
    fixture.git(&["add", "file"]);
    let branch = repo.snapshot(&runner).unwrap().branch;
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and 'GitDesk: commit' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','HEAD','refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    let plan = repo.prepare_commit(&runner, "Reviewed", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(fixture.git(&["symbolic-ref", "HEAD"]), "refs/heads/keep");
    assert_eq!(
        fixture.git(&["rev-parse", &format!("refs/heads/{branch}")]),
        head
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), head);
}

#[cfg(unix)]
#[test]
fn audit_amend_never_accepts_symbolic_recovery_ref_as_a_saved_commit() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["branch", "keep", &head]);
    let recovery = format!("refs/gitdesk/recovery/amend/{head}");
    install_ref_audit_wrapper(&fixture, &runner, &format!("'update-ref' in args and ({recovery:?} in args or 'GitDesk: amend' in args)"), &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref',{recovery:?},'refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    let plan = repo.prepare_amend(&runner, "Reviewed amend", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(fixture.git(&["symbolic-ref", &recovery]), "refs/heads/keep");
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), head);
}

#[cfg(unix)]
#[test]
fn audit_amend_recovery_and_publication_abort_atomically_on_external_work_changes() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let recovery = format!("refs/gitdesk/recovery/amend/{head}");
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'update-ref' in args and 'GitDesk: amend' in args",
        &format!(
            "open({:?},'w').write('external data must stay\\n')",
            fixture.0.join("external-change").to_str().unwrap()
        ),
    );
    let plan = repo.prepare_amend(&runner, "Reviewed amend", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        fixture.git(&["for-each-ref", "--format=%(refname)", &recovery]),
        ""
    );
    assert_eq!(
        fs::read(fixture.0.join("external-change")).unwrap(),
        b"external data must stay\n"
    );
}

#[cfg(unix)]
#[test]
fn audit_amend_preserves_competing_dangling_recovery_symref() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let recovery = format!("refs/gitdesk/recovery/amend/{head}");
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and 'GitDesk: amend' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref',{recovery:?},'refs/heads/missing-recovery'],check=True)", fixture.0.to_str().unwrap()));
    let plan = repo.prepare_amend(&runner, "Reviewed amend", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        fixture.git(&["symbolic-ref", &recovery]),
        "refs/heads/missing-recovery"
    );
}

#[cfg(unix)]
#[test]
fn audit_unborn_commit_preserves_competing_dangling_branch_alias() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("file"), "initial staged\n").unwrap();
    fixture.git(&["add", "file"]);
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let branch_ref = fixture.git(&["symbolic-ref", "HEAD"]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and 'GitDesk: commit' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref',{branch_ref:?},'refs/heads/missing-initial'],check=True)", fixture.0.to_str().unwrap()));
    let plan = repo.prepare_commit(&runner, "Initial", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", &branch_ref]),
        "refs/heads/missing-initial"
    );
    assert_eq!(fixture.git(&["show", ":file"]), "initial staged");
}

#[cfg(unix)]
#[test]
fn audit_commit_revalidates_same_status_staged_content_under_prepared_locks() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "reviewed staged\n").unwrap();
    fixture.git(&["add", "file"]);
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and 'GitDesk: commit' in args", &format!("open({:?},'w').write('external staged data\\n')\nsubprocess.run(['/usr/bin/git','-C',{:?},'add','--','file'],check=True)", fixture.0.join("file").to_str().unwrap(), fixture.0.to_str().unwrap()));
    let plan = repo.prepare_commit(&runner, "Reviewed", "").unwrap();
    assert!(repo.create_reviewed_commit(&runner, &plan).is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fixture.git(&["show", ":file"]), "external staged data");
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"external staged data\n"
    );
}

#[cfg(unix)]
#[test]
fn audit_commit_holds_head_lock_through_source_revalidation() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["branch", "keep", &head]);
    fs::write(fixture.0.join("file"), "reviewed staged\n").unwrap();
    fixture.git(&["add", "file"]);
    let branch = fixture.git(&["symbolic-ref", "HEAD"]);
    let marker = fixture.0.join(".git/head-lock-observed");
    install_ref_audit_wrapper(&fixture, &runner, &format!("'status' in args and os.path.exists({:?})", repo.git_dir.join("HEAD.lock").to_str().unwrap()), &format!("result=subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','HEAD','refs/heads/keep'],stdout=subprocess.PIPE,stderr=subprocess.PIPE)\nassert result.returncode != 0\nopen({:?},'w').write('HEAD stayed locked')", fixture.0.to_str().unwrap(), marker.to_str().unwrap()));
    let plan = repo.prepare_commit(&runner, "Reviewed", "").unwrap();
    let new_oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_ne!(new_oid, head);
    assert_eq!(fixture.git(&["symbolic-ref", "HEAD"]), branch);
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), head);
    assert_eq!(fs::read_to_string(marker).unwrap(), "HEAD stayed locked");
    assert!(!repo.git_dir.join("HEAD.lock").exists());
}

#[test]
fn audit_amend_accepts_an_existing_direct_recovery_ref_without_changing_it() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let recovery = format!("refs/gitdesk/recovery/amend/{head}");
    fixture.git(&["update-ref", &recovery, &head]);
    let plan = repo.prepare_amend(&runner, "Reviewed amend", "").unwrap();
    let new_oid = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_ne!(new_oid, head);
    assert_eq!(fixture.git(&["rev-parse", &recovery]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), new_oid);
}

#[test]
fn audit_atomic_commit_and_amend_recovery_support_sha256() {
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!(
            "SHA-256 atomic publication fixture unavailable: installed-Git probe did not succeed"
        );
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fs::write(fixture.0.join("file"), "SHA256 staged\n").unwrap();
    fixture.git(&["add", "file"]);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let plan = repo.prepare_commit(&runner, "SHA256 commit", "").unwrap();
    let initial = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(initial.len(), 64);
    let plan = repo.prepare_amend(&runner, "SHA256 amended", "").unwrap();
    let amended = repo.create_reviewed_commit(&runner, &plan).unwrap();
    assert_eq!(amended.len(), 64);
    assert_ne!(initial, amended);
    assert_eq!(
        fixture.git(&[
            "rev-parse",
            &format!("refs/gitdesk/recovery/amend/{initial}")
        ]),
        initial
    );
    assert_eq!(fixture.git(&["log", "-1", "--format=%s"]), "SHA256 amended");
    assert_eq!(fixture.git(&["show", "HEAD:file"]), "SHA256 staged");
}

#[cfg(unix)]
#[test]
fn audit_branch_creation_preserves_competing_dangling_symbolic_ref() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/heads/new-tag','refs/heads/missing'],check=True)", fixture.0.to_str().unwrap()));
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_branch(&runner, &before, "new-tag", &head, false)
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/heads/new-tag"]),
        "refs/heads/missing"
    );
}

#[cfg(unix)]
#[test]
fn audit_annotated_creation_preserves_competing_dangling_symbolic_ref() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/tags/new-tag','refs/tags/missing'],check=True)", fixture.0.to_str().unwrap()));
    let before = repo.snapshot(&runner).unwrap();
    let identity = repo.tagger_identity(&runner).unwrap();
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "new-tag",
            &head,
            gitdesk_core::TagAnnotation {
                message: "annotation",
                identity: &identity
            }
        )
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/tags/new-tag"]),
        "refs/tags/missing"
    );
}

#[cfg(unix)]
#[test]
fn annotated_creation_preserves_competing_direct_destination() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let identity = repo.tagger_identity(&runner).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'update-ref','refs/tags/racing',{:?}],check=True)", fixture.0.to_str().unwrap(), base));
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "racing",
            &head,
            gitdesk_core::TagAnnotation {
                message: "reviewed",
                identity: &identity
            }
        )
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/racing"]), base);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[cfg(unix)]
#[test]
fn annotated_creation_revalidates_identity_before_publication() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let identity = repo.tagger_identity(&runner).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'config','user.name','External Writer'],check=True)", fixture.0.to_str().unwrap()));
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "identity-race",
            &head,
            gitdesk_core::TagAnnotation {
                message: "reviewed",
                identity: &identity
            }
        )
        .is_err());
    assert!(!repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .any(|r| r.name == b"refs/tags/identity-race"));
    assert_eq!(fixture.git(&["config", "user.name"]), "External Writer");
}

#[cfg(unix)]
#[test]
fn annotated_creation_revalidates_active_operation_before_publication() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    let identity = repo.tagger_identity(&runner).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'update-ref' in args and '--stdin' in args",
        &format!(
            "open({:?},'w').write({:?})",
            fixture.0.join(".git/MERGE_HEAD").to_str().unwrap(),
            format!("{head}\n")
        ),
    );
    assert!(repo
        .create_annotated_tag(
            &runner,
            &before,
            "operation-race",
            &head,
            gitdesk_core::TagAnnotation {
                message: "reviewed",
                identity: &identity
            }
        )
        .is_err());
    assert!(!repo
        .snapshot(&runner)
        .unwrap()
        .references
        .iter()
        .any(|r| r.name == b"refs/tags/operation-race"));
    assert!(fixture.0.join(".git/MERGE_HEAD").exists());
}

#[cfg(unix)]
#[test]
fn branch_deletion_preserves_same_oid_symbolic_substitution() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["branch", "done", &base]);
    fixture.git(&["branch", "keep", &base]);
    let before = repo.snapshot(&runner).unwrap();
    let index = branch_index(&before, b"refs/heads/done");
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/heads/done','refs/heads/keep'],check=True)", fixture.0.to_str().unwrap()));
    assert!(repo.delete_branch(&runner, &before, index, true).is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/heads/done"]),
        "refs/heads/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/keep"]), base);
}

#[test]
fn branch_deletion_retains_saved_configuration_and_removes_reflog() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["branch", "done", &base]);
    fixture.git(&["config", "branch.done.description", "keep this setting"]);
    let before = repo.snapshot(&runner).unwrap();
    repo.delete_branch(
        &runner,
        &before,
        branch_index(&before, b"refs/heads/done"),
        true,
    )
    .unwrap();
    assert_eq!(
        fixture.git(&["config", "branch.done.description"]),
        "keep this setting"
    );
    assert!(!fixture.0.join(".git/logs/refs/heads/done").exists());
}

#[cfg(unix)]
#[test]
fn branch_rename_reports_changed_source_without_rolling_back_external_commit() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["branch", "topic", &base]);
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(&fixture, &runner, "'branch' in args and '--move' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'update-ref','refs/heads/topic',{:?}],check=True)", fixture.0.to_str().unwrap(), head));
    assert!(repo
        .rename_branch(
            &runner,
            &before,
            branch_index(&before, b"refs/heads/topic"),
            "renamed"
        )
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/renamed"]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn branch_rename_refuses_dangling_symbolic_destination() {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["branch", "topic", &base]);
    fixture.git(&[
        "symbolic-ref",
        "refs/heads/destination",
        "refs/heads/missing",
    ]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .rename_branch(
            &runner,
            &before,
            branch_index(&before, b"refs/heads/topic"),
            "destination"
        )
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/heads/destination"]),
        "refs/heads/missing"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/topic"]), base);
}

#[test]
fn create_switch_refuses_dangling_destination_without_changing_head() {
    let (fixture, runner, repo, _, head) = branch_fixture();
    fixture.git(&["symbolic-ref", "refs/heads/new", "refs/heads/missing"]);
    let before = repo.snapshot(&runner).unwrap();
    assert!(repo
        .create_branch(&runner, &before, "new", &head, true)
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/heads/new"]),
        "refs/heads/missing"
    );
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[cfg(unix)]
#[test]
fn create_switch_reports_external_reference_changes_without_rollback() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'switch' in args and '--create' in args",
        &format!(
            "subprocess.run(['/usr/bin/git','-C',{:?},'branch','external',{:?}],check=True)",
            fixture.0.to_str().unwrap(),
            base
        ),
    );
    assert!(repo
        .create_branch(&runner, &before, "new", &head, true)
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/external"]), base);
    assert_eq!(fixture.git(&["symbolic-ref", "HEAD"]), "refs/heads/new");
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[cfg(unix)]
#[test]
fn switch_reports_retargeted_branch_without_rolling_back_external_commit() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["branch", "topic", &base]);
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(&fixture, &runner, "'switch' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'update-ref','refs/heads/topic',{:?}],check=True)", fixture.0.to_str().unwrap(), head));
    assert!(repo
        .switch_branch(&runner, &before, branch_index(&before, b"refs/heads/topic"))
        .is_err());
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/topic"]), head);
    assert_eq!(fixture.git(&["symbolic-ref", "HEAD"]), "refs/heads/topic");
}

#[cfg(unix)]
#[test]
fn detached_checkout_reports_external_ref_creation_without_rollback() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'switch' in args and '--detach' in args",
        &format!(
            "subprocess.run(['/usr/bin/git','-C',{:?},'branch','external',{:?}],check=True)",
            fixture.0.to_str().unwrap(),
            head
        ),
    );
    assert!(repo.checkout_commit(&runner, &before, &base, true).is_err());
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), base);
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/external"]), head);
}

#[cfg(unix)]
#[test]
fn failed_checkout_reports_external_changes_and_preserves_dirty_files() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fs::write(fixture.0.join("file"), "keep local\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'switch' in args and '--detach' in args",
        &format!(
            "subprocess.run(['/usr/bin/git','-C',{:?},'branch','external',{:?}],check=True)",
            fixture.0.to_str().unwrap(),
            head
        ),
    );
    let error = repo
        .checkout_commit(&runner, &before, &base, true)
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidInput);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"keep local\n");
    assert_eq!(fixture.git(&["rev-parse", "refs/heads/external"]), head);
}

#[test]
fn lightweight_tag_movement_requires_consent_and_preserves_other_state() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "move-me", &base]);
    fs::write(fixture.0.join("file"), "keep local\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = branch_index(&before, b"refs/tags/move-me");
    assert!(repo
        .move_lightweight_tag(&runner, &before, index, &head, false)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    repo.move_lightweight_tag(&runner, &before, index, &head, true)
        .unwrap();
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/move-me"]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"keep local\n");
    assert!(repo
        .move_lightweight_tag(&runner, &before, index, &base, true)
        .is_err());
}

#[cfg(unix)]
#[test]
fn lightweight_tag_movement_preserves_symbolic_substitution() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "move-me", &base]);
    fixture.git(&["tag", "keep", &base]);
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(&fixture, &runner, "'update-ref' in args and '--stdin' in args", &format!("subprocess.run(['/usr/bin/git','-C',{:?},'symbolic-ref','refs/tags/move-me','refs/tags/keep'],check=True)", fixture.0.to_str().unwrap()));
    assert!(repo
        .move_lightweight_tag(
            &runner,
            &before,
            branch_index(&before, b"refs/tags/move-me"),
            &head,
            true
        )
        .is_err());
    assert_eq!(
        fixture.git(&["symbolic-ref", "refs/tags/move-me"]),
        "refs/tags/keep"
    );
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/keep"]), base);
}

#[test]
fn tag_movement_refuses_annotations_invalid_targets_and_noop_without_changes() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "plain", &base]);
    fixture.git(&[
        "-c",
        "tag.gpgSign=false",
        "tag",
        "-a",
        "--no-sign",
        "annotated",
        "-m",
        "retain metadata",
        &base,
    ]);
    let annotated = fixture.git(&["cat-file", "tag", "refs/tags/annotated"]);
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    let before = repo.snapshot(&runner).unwrap();
    let plain = branch_index(&before, b"refs/tags/plain");
    for target in [
        &base,
        &blob,
        "HEAD",
        "--force",
        &"0".repeat(40),
        &"f".repeat(40),
    ] {
        assert!(repo
            .move_lightweight_tag(&runner, &before, plain, target, true)
            .is_err());
        assert_eq!(repo.snapshot(&runner).unwrap(), before);
    }
    assert!(repo
        .move_lightweight_tag(
            &runner,
            &before,
            branch_index(&before, b"refs/tags/annotated"),
            &head,
            true
        )
        .is_err());
    assert_eq!(
        fixture.git(&["cat-file", "tag", "refs/tags/annotated"]),
        annotated
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn tag_movement_preserves_existing_lock_and_retries_after_owner_removes_it() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let before = repo.snapshot(&runner).unwrap();
    let index = branch_index(&before, b"refs/tags/release");
    let lock = fixture.0.join(".git/refs/tags/release.lock");
    fs::write(&lock, "external owner").unwrap();
    assert!(repo
        .move_lightweight_tag(&runner, &before, index, &head, true)
        .is_err());
    assert_eq!(fs::read(&lock).unwrap(), b"external owner");
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fs::remove_file(lock).unwrap(); // Test acts as the external lock owner.
    repo.move_lightweight_tag(&runner, &before, index, &head, true)
        .unwrap();
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
}

#[test]
fn tag_movement_supports_actual_sha256_objects() {
    let runner = GitRunner::default();
    if runner.capabilities().unwrap().sha256 != Some(true) {
        eprintln!("SHA-256 movement fixture unavailable: installed Git probe did not succeed");
        return;
    }
    let fixture = Fixture::new();
    fixture.git(&[
        "init",
        "--object-format=sha256",
        "--template=",
        "-b",
        "main",
    ]);
    fixture.git(&["config", "user.name", "Fixture"]);
    fixture.git(&["config", "user.email", "fixture@example.invalid"]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "base",
    ]);
    let base = fixture.git(&["rev-parse", "HEAD"]);
    fixture.git(&["tag", "release", &base]);
    fixture.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "next",
    ]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    assert_eq!(head.len(), 64);
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    let before = repo.snapshot(&runner).unwrap();
    repo.move_lightweight_tag(
        &runner,
        &before,
        branch_index(&before, b"refs/tags/release"),
        &head,
        true,
    )
    .unwrap();
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn commit_target_preview_is_exact_local_readonly_and_rejects_noncommit_input() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    let preview = repo.commit_target_preview(&runner, &head).unwrap();
    assert_eq!(preview.0, head);
    assert_eq!(
        preview.1,
        fixture.git(&["show", "-s", "--format=%an <%ae>", &head])
    );
    assert_eq!(
        preview.2,
        fixture.git(&["show", "-s", "--format=%s", &head])
    );
    let blob = fixture.git(&["rev-parse", "HEAD:file"]);
    for invalid in ["HEAD", "--all", &blob, &"0".repeat(40)] {
        assert!(repo.commit_target_preview(&runner, invalid).is_err());
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    fixture.git(&["replace", &head, &base]);
    assert_eq!(repo.commit_target_preview(&runner, &head).unwrap(), preview);
}

#[cfg(unix)]
#[test]
fn tag_movement_preserves_non_utf8_name_and_unicode_neighbor() {
    use std::os::unix::ffi::OsStringExt;
    let (fixture, runner, repo, base, head) = branch_fixture();
    let name = b"refs/tags/release-\xff";
    assert!(Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .arg("update-ref")
        .arg(std::ffi::OsString::from_vec(name.to_vec()))
        .arg(&base)
        .status()
        .unwrap()
        .success());
    fixture.git(&["tag", "release-\u{fffd}", &base]);
    let before = repo.snapshot(&runner).unwrap();
    repo.move_lightweight_tag(&runner, &before, branch_index(&before, name), &head, true)
        .unwrap();
    let mut wanted = before.clone();
    wanted.references[branch_index(&before, name)].oid = Some(head);
    assert_eq!(repo.snapshot(&runner).unwrap(), wanted);
    assert_eq!(
        fixture.git(&["rev-parse", "refs/tags/release-\u{fffd}"]),
        base
    );
}

#[cfg(unix)]
#[test]
fn tag_movement_interrupted_after_prepare_does_not_publish_or_remove_git_lock() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'update-ref' in args and '--stdin' in args",
        r#"child=subprocess.Popen(['/usr/bin/git']+args,stdin=subprocess.PIPE,stdout=subprocess.PIPE)
data=b''
while not data.endswith(b'prepare\x00'):
    value=sys.stdin.buffer.read(1)
    if not value: os._exit(90)
    data+=value
child.stdin.write(data)
child.stdin.flush()
assert child.stdout.readline()==b'start: ok\n'
assert child.stdout.readline()==b'prepare: ok\n'
child.kill()
child.wait()
os._exit(91)"#,
    );
    assert!(repo
        .move_lightweight_tag(
            &runner,
            &before,
            branch_index(&before, b"refs/tags/release"),
            &head,
            true
        )
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), base);
    assert!(fixture.0.join(".git/refs/tags/release.lock").exists());
}

#[cfg(unix)]
#[test]
fn tag_movement_lost_commit_ack_preserves_published_target_and_requires_review() {
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["tag", "release", &base]);
    fs::write(fixture.0.join("file"), "keep local\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    install_ref_audit_wrapper(
        &fixture,
        &runner,
        "'update-ref' in args and '--stdin' in args",
        r#"child=subprocess.Popen(['/usr/bin/git']+args,stdin=subprocess.PIPE,stdout=subprocess.PIPE)
data=b''
while not data.endswith(b'prepare\x00'):
    value=sys.stdin.buffer.read(1)
    if not value: os._exit(90)
    data+=value
child.stdin.write(data)
child.stdin.flush()
assert child.stdout.readline()==b'start: ok\n'
assert child.stdout.readline()==b'prepare: ok\n'
sys.stdout.buffer.write(b'start: ok\nprepare: ok\n')
sys.stdout.buffer.flush()
command=b''
while not command.endswith(b'\x00'):
    value=sys.stdin.buffer.read(1)
    if not value: os._exit(92)
    command+=value
assert command==b'commit\x00'
child.stdin.write(command)
child.stdin.flush()
assert child.stdout.readline()==b'commit: ok\n'
child.stdin.close()
assert child.wait()==0
os._exit(93)"#,
    );
    let error = repo
        .move_lightweight_tag(
            &runner,
            &before,
            branch_index(&before, b"refs/tags/release"),
            &head,
            true,
        )
        .unwrap_err();
    assert!(error.message.contains("completion was not confirmed"));
    assert_eq!(fixture.git(&["rev-parse", "refs/tags/release"]), head);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"keep local\n");
    assert!(!fixture.0.join(".git/refs/tags/release.lock").exists());
    let mut wanted = before.clone();
    wanted.references[branch_index(&before, b"refs/tags/release")].oid = Some(head.clone());
    assert_eq!(repo.snapshot(&runner).unwrap(), wanted);
    assert!(repo
        .move_lightweight_tag(
            &runner,
            &before,
            branch_index(&before, b"refs/tags/release"),
            &head,
            true
        )
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), wanted);
}

#[test]
fn operation_markers_survive_reopen_and_advance_snapshot_generation() {
    let (fixture, runner, repo, _, _) = branch_fixture();
    let before = repo.snapshot(&runner).unwrap();
    assert!(before.operations.is_empty());
    let mut cache = gitdesk_core::coordination::SnapshotCache::new(4);
    let (initial, _) = cache.observe(&repo, before.clone());
    for (marker, state, directory) in [
        ("MERGE_HEAD", "merge", false),
        ("CHERRY_PICK_HEAD", "cherry_pick", false),
        ("REVERT_HEAD", "revert", false),
        ("rebase-merge", "rebase", true),
        ("rebase-apply", "rebase_or_am", true),
        ("sequencer", "sequencer", true),
    ] {
        let path = fixture.0.join(".git").join(marker);
        if directory {
            fs::create_dir(&path).unwrap();
        } else {
            fs::write(&path, "marker\n").unwrap();
        }
        let reopened = Repository::open(&runner, &fixture.0).unwrap();
        let state_snapshot = reopened.snapshot(&runner).unwrap();
        assert_eq!(state_snapshot.operations, vec![state.to_owned()]);
        assert_eq!(state_snapshot.head, before.head);
        assert_eq!(state_snapshot.files, before.files);
        let (observed, _) = cache.observe(&repo, state_snapshot);
        assert!(observed.generation > initial.generation);
        if directory {
            fs::remove_dir(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
}

#[test]
fn apply_backend_and_sequencer_detection_is_conservative() {
    let (fixture, runner, repo, _, _) = branch_fixture();
    let apply = fixture.0.join(".git/rebase-apply");
    fs::create_dir(&apply).unwrap();
    assert_eq!(repo.operation_states().unwrap(), vec!["rebase_or_am"]);
    for (marker, label) in [("rebasing", "rebase"), ("applying", "am")] {
        fs::write(apply.join(marker), "").unwrap();
        assert_eq!(repo.snapshot(&runner).unwrap().operations, vec![label]);
        fs::remove_file(apply.join(marker)).unwrap();
    }
    fs::write(apply.join("rebasing"), "").unwrap();
    fs::write(apply.join("applying"), "").unwrap();
    assert_eq!(repo.operation_states().unwrap(), vec!["unknown"]);
    fs::remove_dir_all(apply).unwrap();
    fs::create_dir(fixture.0.join(".git/sequencer")).unwrap();
    fs::write(fixture.0.join(".git/CHERRY_PICK_HEAD"), "marker").unwrap();
    assert_eq!(repo.operation_states().unwrap(), vec!["cherry_pick"]);
}

#[cfg(unix)]
#[test]
fn operation_marker_symlinks_and_wrong_types_are_not_followed() {
    use std::os::unix::fs::symlink;
    let (fixture, _, repo, _, _) = branch_fixture();
    let external = Fixture::new();
    fs::write(external.0.join("sensitive"), "unchanged").unwrap();
    symlink(
        external.0.join("sensitive"),
        fixture.0.join(".git/MERGE_HEAD"),
    )
    .unwrap();
    assert_eq!(repo.operation_states().unwrap(), vec!["unknown"]);
    assert_eq!(
        fs::read(external.0.join("sensitive")).unwrap(),
        b"unchanged"
    );
    fs::remove_file(fixture.0.join(".git/MERGE_HEAD")).unwrap();
    fs::write(fixture.0.join(".git/rebase-apply"), "not a directory").unwrap();
    assert_eq!(repo.operation_states().unwrap(), vec!["unknown"]);
}

#[test]
fn real_conflicted_operations_survive_reopen_and_clear_after_git_abort() {
    for (args, label, abort) in [
        (vec!["merge", "other"], "merge", "merge"),
        (vec!["cherry-pick", "other"], "cherry_pick", "cherry-pick"),
        (vec!["revert", "--no-edit", "other"], "revert", "revert"),
        (vec!["rebase", "other"], "rebase", "rebase"),
        (vec!["rebase", "--apply", "other"], "rebase", "rebase"),
    ] {
        let fixture = Fixture::initialized();
        fs::write(fixture.0.join("conflict"), "base\n").unwrap();
        fixture.git(&["add", "."]);
        fixture.git(&["commit", "-m", "base"]);
        fixture.git(&["checkout", "-b", "other"]);
        fs::write(fixture.0.join("conflict"), "other\n").unwrap();
        fixture.git(&["commit", "-am", "other"]);
        fixture.git(&["checkout", "main"]);
        fs::write(fixture.0.join("conflict"), "main\n").unwrap();
        fixture.git(&["commit", "-am", "main"]);
        let runner = GitRunner::default();
        let repo = Repository::open(&runner, &fixture.0).unwrap();
        let before = repo.snapshot(&runner).unwrap();
        let output = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success(), "operation should conflict");
        let reopened = Repository::open(&runner, &fixture.0).unwrap();
        let during = reopened.snapshot(&runner).unwrap();
        assert!(
            during.operations.contains(&label.to_owned()),
            "{:?}",
            during.operations
        );
        assert!(during.files.iter().any(|file| file.conflicted));
        assert_eq!(fixture.git(&["ls-files", "--unmerged"]).lines().count(), 3);
        fixture.git(&[abort, "--abort"]);
        assert_eq!(
            Repository::open(&runner, &fixture.0)
                .unwrap()
                .snapshot(&runner)
                .unwrap(),
            before
        );
    }
}

#[test]
fn conflict_stage_content_is_bounded_exact_and_refuses_changed_stage() {
    use std::io::Write;
    use std::process::Stdio;
    for (bytes, kind) in [
        (b"hello\r\n".to_vec(), "text"),
        (vec![], "text"),
        (b"binary\0data".to_vec(), "binary"),
        (vec![255], "binary"),
        (vec![b'x'; 128 * 1024 + 1], "large"),
    ] {
        let (fixture, runner, repo, _, _) = branch_fixture();
        fs::write(fixture.0.join("payload"), &bytes).unwrap();
        let oid = fixture.git(&["hash-object", "-w", "payload"]);
        fixture.git(&["update-index", "--force-remove", "file"]);
        let mut child = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .args(["update-index", "--index-info"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                format!("100644 {oid} 1\tfile\n100644 {oid} 2\tfile\n100644 {oid} 3\tfile\n")
                    .as_bytes(),
            )
            .unwrap();
        assert!(child.wait().unwrap().success());
        let before = repo.snapshot(&runner).unwrap();
        let index = before
            .files
            .iter()
            .position(|file| file.path == b"file")
            .unwrap();
        let content = repo
            .conflict_stage_content(&runner, &before, index, 2, &oid)
            .unwrap();
        assert_eq!(content.0, kind);
        assert_eq!(content.1, Some(bytes.len()));
        if kind == "text" {
            assert_eq!(content.2.unwrap().as_bytes(), bytes);
        } else {
            assert!(content.2.is_none());
        }
        assert!(repo
            .conflict_stage_content(&runner, &before, index, 0, &oid)
            .is_err());
        assert!(repo
            .conflict_stage_content(&runner, &before, index, 2, &"0".repeat(40))
            .is_err());
        assert_eq!(repo.snapshot(&runner).unwrap(), before);
        fixture.git(&["add", "file"]);
        assert!(repo
            .conflict_stage_content(&runner, &before, index, 2, &oid)
            .is_err());
    }
}

#[test]
fn conflict_stage_missing_sides_symlink_and_submodule_are_inspected_without_writes() {
    use std::io::Write;
    use std::process::Stdio;
    let (fixture, runner, repo, _, head) = branch_fixture();
    fs::write(fixture.0.join("link-payload"), "../../outside-target").unwrap();
    let link = fixture.git(&["hash-object", "-w", "link-payload"]);
    fs::write(fixture.0.join("text-payload"), "different bytes\n").unwrap();
    let text = fixture.git(&["hash-object", "-w", "text-payload"]);
    let install = |rows: &[(u8, &str, &str)]| {
        fixture.git(&["update-index", "--force-remove", "file"]);
        let mut child = Command::new("git")
            .arg("-C")
            .arg(&fixture.0)
            .args(["update-index", "--index-info"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let input = rows
            .iter()
            .map(|(stage, mode, oid)| format!("{mode} {oid} {stage}\tfile\n"))
            .collect::<String>();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
    };
    // Add/add has no common ancestor entry; a deletion can omit either side.
    for rows in [
        vec![(2, "100644", link.as_str()), (3, "100644", text.as_str())],
        vec![(1, "100644", link.as_str()), (2, "100644", text.as_str())],
        vec![(1, "100644", link.as_str()), (3, "100644", text.as_str())],
    ] {
        install(&rows);
        let before = repo.snapshot(&runner).unwrap();
        let index = before
            .files
            .iter()
            .position(|file| file.path == b"file")
            .unwrap();
        let stages = repo.conflict_stages(&runner, &before, index).unwrap();
        assert_eq!(
            stages.iter().map(|stage| stage.stage).collect::<Vec<_>>(),
            rows.iter().map(|row| row.0).collect::<Vec<_>>()
        );
        for absent in (1..=3).filter(|number| !rows.iter().any(|row| row.0 == *number)) {
            assert!(repo
                .conflict_stage_content(&runner, &before, index, absent, &link)
                .is_err());
        }
        assert_eq!(repo.snapshot(&runner).unwrap(), before);
    }
    install(&[
        (1, "120000", &link),
        (2, "120000", &link),
        (3, "120000", &text),
    ]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    assert_eq!(
        repo.conflict_stage_content(&runner, &before, index, 2, &link)
            .unwrap()
            .2
            .as_deref(),
        Some("../../outside-target")
    );
    install(&[
        (1, "120000", &link),
        (2, "120000", &text),
        (3, "120000", &text),
    ]);
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(
        before, after,
        "porcelain status alone does not fingerprint stages"
    );
    assert!(repo
        .conflict_stage_content(&runner, &before, index, 2, &link)
        .is_err());
    install(&[
        (1, "160000", &head),
        (2, "160000", &head),
        (3, "160000", &head),
    ]);
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    assert_eq!(
        repo.conflict_stage_content(&runner, &before, index, 2, &head)
            .unwrap(),
        ("submodule".into(), None, None)
    );
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"next\n");
}

#[cfg(unix)]
fn resolution_fixture() -> (Fixture, GitRunner, Repository) {
    use std::io::Write;
    use std::process::Stdio;
    let (fixture, runner, repo, _, head) = branch_fixture();
    let oid = fixture.git(&["rev-parse", &format!("{head}:file")]);
    fixture.git(&["update-index", "--force-remove", "file"]);
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["update-index", "--index-info"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            format!("100644 {oid} 1\tfile\n100644 {oid} 2\tfile\n100644 {oid} 3\tfile\n")
                .as_bytes(),
        )
        .unwrap();
    assert!(child.wait().unwrap().success());
    (fixture, runner, repo)
}

#[cfg(unix)]
#[test]
fn reviewed_resolution_stages_exact_text_and_preserves_other_index_work_and_refs() {
    let (fixture, runner, repo) = resolution_fixture();
    fs::write(fixture.0.join("neighbor"), "staged neighbor\n").unwrap();
    fixture.git(&["add", "neighbor"]);
    fs::write(fixture.0.join("file"), "resolved\r\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    let neighbor = fixture.git(&["rev-parse", ":neighbor"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    let review = repo.resolution_review(&runner, &before, index).unwrap();
    assert_eq!(review.text, "resolved\r\n");
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, false)
        .is_err());
    assert_eq!(repo.snapshot(&runner).unwrap(), before);
    repo.mark_conflict_resolved(&runner, &before, index, &review, true)
        .unwrap();
    assert_eq!(fixture.git(&["rev-parse", ":file"]), review.raw_oid);
    assert_eq!(fixture.git(&["rev-parse", ":neighbor"]), neighbor);
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"resolved\r\n");
    assert!(!fixture.0.join(".git/index.lock").exists());
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, true)
        .is_err());
}

#[cfg(unix)]
#[test]
fn resolution_review_refuses_markers_stale_bytes_hardlinks_locks_and_inspects_symlinks() {
    let (fixture, runner, repo) = resolution_fixture();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    fs::write(
        fixture.0.join("file"),
        "<<<<<<< ours\n=======\n>>>>>>> theirs\n",
    )
    .unwrap();
    let snapshot = repo.snapshot(&runner).unwrap();
    assert!(repo.resolution_review(&runner, &snapshot, index).is_err());
    fs::write(fixture.0.join("file"), "resolved\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let review = repo.resolution_review(&runner, &before, index).unwrap();
    let initial = fs::read(fixture.0.join(".git/index")).unwrap();
    fs::write(fixture.0.join("file"), "external edit\n").unwrap();
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, true)
        .is_err());
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), initial);
    fs::write(fixture.0.join("file"), "resolved\n").unwrap();
    let lock = fixture.0.join(".git/index.lock");
    fs::write(&lock, "external owner").unwrap();
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, true)
        .is_err());
    assert_eq!(fs::read(&lock).unwrap(), b"external owner");
    fs::remove_file(lock).unwrap();
    fs::hard_link(fixture.0.join("file"), fixture.0.join("hardlink")).unwrap();
    assert!(repo
        .resolution_review(&runner, &repo.snapshot(&runner).unwrap(), index)
        .is_err());
    fs::remove_file(fixture.0.join("hardlink")).unwrap();
    fs::remove_file(fixture.0.join("file")).unwrap();
    std::os::unix::fs::symlink("neighbor", fixture.0.join("file")).unwrap();
    let symlink_review = repo
        .resolution_review(&runner, &repo.snapshot(&runner).unwrap(), index)
        .unwrap();
    assert_eq!(symlink_review.kind, "symlink");
    assert_eq!(symlink_review.text, "neighbor");
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), initial);
}

#[cfg(unix)]
#[test]
fn resolution_index_lock_excludes_external_git_writer_and_preserves_original_on_failure() {
    let (fixture, runner, repo) = resolution_fixture();
    fs::write(fixture.0.join("file"), "resolved\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    let review = repo.resolution_review(&runner, &before, index).unwrap();
    let original = fs::read(fixture.0.join(".git/index")).unwrap();
    install_ref_audit_wrapper(&fixture,&runner,"'update-index' in args",&format!("assert subprocess.run(['/usr/bin/git','-C',{:?},'add','--','file']).returncode != 0\nos._exit(91)",fixture.0.to_str().unwrap()));
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, true)
        .is_err());
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), original);
    assert!(!fixture.0.join(".git/index.lock").exists());
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"resolved\n");
}

#[cfg(unix)]
#[test]
fn resolution_saved_binary_symlink_and_deletion_preserve_work_and_other_entries() {
    for kind in ["binary", "symlink", "delete"] {
        let (fixture, runner, repo) = resolution_fixture();
        fs::write(fixture.0.join("neighbor"), "keep neighbor").unwrap();
        fixture.git(&["add", "neighbor"]);
        let neighbor = fixture.git(&["rev-parse", ":neighbor"]);
        if kind == "binary" {
            fs::write(fixture.0.join("file"), b"\xff\0binary").unwrap();
        } else {
            fs::remove_file(fixture.0.join("file")).unwrap();
            if kind == "symlink" {
                std::os::unix::fs::symlink("../../external-target", fixture.0.join("file"))
                    .unwrap();
            }
        }
        let before = repo.snapshot(&runner).unwrap();
        let index = before
            .files
            .iter()
            .position(|file| file.path == b"file")
            .unwrap();
        let review = repo.resolution_review(&runner, &before, index).unwrap();
        assert_eq!(review.kind, kind);
        repo.mark_conflict_resolved(&runner, &before, index, &review, true)
            .unwrap();
        assert_eq!(fixture.git(&["rev-parse", ":neighbor"]), neighbor);
        assert!(!repo
            .snapshot(&runner)
            .unwrap()
            .files
            .iter()
            .any(|file| file.path == b"file" && file.conflicted));
        if kind == "delete" {
            assert!(!fixture.0.join("file").exists());
            assert!(fixture
                .git(&["ls-files", "--stage", "--", "file"])
                .is_empty());
        } else {
            assert_eq!(fixture.git(&["rev-parse", ":file"]), review.staged_oid);
            if kind == "binary" {
                assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"\xff\0binary");
            } else {
                assert_eq!(
                    fs::read_link(fixture.0.join("file")).unwrap(),
                    std::path::Path::new("../../external-target")
                );
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn resolution_gitlink_choice_stages_only_the_reviewed_pointer() {
    use std::{io::Write, process::Stdio};
    let (fixture, runner, repo, base, head) = branch_fixture();
    fixture.git(&["update-index", "--force-remove", "file"]);
    let mut child = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["update-index", "--index-info"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            format!("160000 {base} 1\tfile\n160000 {base} 2\tfile\n160000 {head} 3\tfile\n")
                .as_bytes(),
        )
        .unwrap();
    assert!(child.wait().unwrap().success());
    let before = repo.snapshot(&runner).unwrap();
    let index = before
        .files
        .iter()
        .position(|file| file.path == b"file")
        .unwrap();
    assert!(repo
        .resolution_gitlink_review(&runner, &before, index, 0)
        .is_err());
    let review = repo
        .resolution_gitlink_review(&runner, &before, index, 3)
        .unwrap();
    assert_eq!(review.staged_oid, head);
    repo.mark_conflict_resolved(&runner, &before, index, &review, true)
        .unwrap();
    assert!(fixture
        .git(&["ls-files", "--stage", "--", "file"])
        .starts_with(&format!("160000 {head} 0")));
    assert_eq!(fs::read(fixture.0.join("file")).unwrap(), b"next\n");
    assert!(repo
        .mark_conflict_resolved(&runner, &before, index, &review, true)
        .is_err());
}

#[cfg(unix)]
#[test]
fn resolution_real_rename_rename_handles_each_reviewed_path_without_committing() {
    let fixture = Fixture::initialized();
    fs::write(fixture.0.join("original"), "base\n").unwrap();
    fixture.git(&["add", "."]);
    fixture.git(&["commit", "-m", "base"]);
    fixture.git(&["branch", "other"]);
    fixture.git(&["mv", "original", "left"]);
    fixture.git(&["commit", "-m", "ours rename"]);
    fixture.git(&["checkout", "other"]);
    fixture.git(&["mv", "original", "right"]);
    fixture.git(&["commit", "-m", "theirs rename"]);
    fixture.git(&["checkout", "main"]);
    let head = fixture.git(&["rev-parse", "HEAD"]);
    assert!(!Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["merge", "other"])
        .output()
        .unwrap()
        .status
        .success());
    fs::remove_file(fixture.0.join("right")).unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &fixture.0).unwrap();
    while let Some(file) = repo
        .snapshot(&runner)
        .unwrap()
        .files
        .into_iter()
        .find(|file| file.conflicted)
    {
        let before = repo.snapshot(&runner).unwrap();
        let index = before
            .files
            .iter()
            .position(|value| value.path == file.path)
            .unwrap();
        let review = repo.resolution_review(&runner, &before, index).unwrap();
        repo.mark_conflict_resolved(&runner, &before, index, &review, true)
            .unwrap();
    }
    assert_eq!(fixture.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fixture.git(&["ls-files"]), "left");
    assert_eq!(fs::read(fixture.0.join("left")).unwrap(), b"base\n");
    assert!(fixture.0.join(".git/MERGE_HEAD").exists());
}

#[cfg(unix)]
fn reopen_fixture() -> (Fixture, GitRunner, Repository, String) {
    let (fixture, runner, repo, base, _) = branch_fixture();
    fixture.git(&["checkout", "-b", "other", &base]);
    fs::write(fixture.0.join("file"), "other change\n").unwrap();
    fixture.git(&["add", "file"]);
    fixture.git(&["commit", "-m", "Other change"]);
    fixture.git(&["checkout", "main"]);
    let merge = Command::new("git")
        .arg("-C")
        .arg(&fixture.0)
        .args(["merge", "other"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    let original_stages = fixture.git(&["ls-files", "--unmerged", "--", "file"]);
    assert_eq!(original_stages.lines().count(), 3);
    fs::write(fixture.0.join("file"), "resolved\r\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let index = before.files.iter().position(|f| f.path == b"file").unwrap();
    let review = repo.resolution_review(&runner, &before, index).unwrap();
    repo.mark_conflict_resolved(&runner, &before, index, &review, true)
        .unwrap();
    assert!(fixture.git(&["ls-files", "--unmerged"]).is_empty());
    (fixture, runner, repo, original_stages)
}
#[cfg(unix)]
#[test]
fn reopen_conflict_restores_stages_and_retains_staged_blob_without_touching_work() {
    let (fixture, runner, repo, original_stages) = reopen_fixture();
    fs::write(fixture.0.join("neighbor"), "keep staged\n").unwrap();
    fixture.git(&["add", "neighbor"]);
    let neighbor = fixture.git(&["rev-parse", ":neighbor"]);
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.reopen_inventory(&runner, &before).unwrap();
    assert_eq!(inventory.entries.len(), 1);
    let review = repo
        .reopen_review(&runner, &before, &inventory.fingerprint, 0)
        .unwrap();
    let previous = fixture.git(&["rev-parse", ":file"]);
    // A newer saved result is also preserved: reopening never checks files out.
    fs::write(fixture.0.join("file"), "newer saved resolution\n").unwrap();
    let before = repo.snapshot(&runner).unwrap();
    let review = repo
        .reopen_review(&runner, &before, &review.fingerprint, 0)
        .unwrap();
    assert!(repo
        .reopen_conflict(&runner, &before, 0, &review, false)
        .is_err());
    repo.reopen_conflict(&runner, &before, 0, &review, true)
        .unwrap();
    assert_eq!(
        fixture.git(&["ls-files", "--unmerged", "--", "file"]),
        original_stages
    );
    assert_eq!(
        fixture.git(&["rev-parse", "MERGE_HEAD"]),
        fixture.git(&["rev-parse", "other"])
    );
    assert_eq!(
        fixture.git(&["rev-parse", review.recovery_ref.as_ref().unwrap()]),
        previous
    );
    assert_eq!(
        fs::read(fixture.0.join("file")).unwrap(),
        b"newer saved resolution\n"
    );
    assert_eq!(fixture.git(&["rev-parse", ":neighbor"]), neighbor);
    let after = repo.snapshot(&runner).unwrap();
    assert_eq!(after.head, before.head);
    assert_eq!(after.references, before.references);
    assert_eq!(after.operations, before.operations);
    assert!(after
        .files
        .iter()
        .any(|f| f.path == b"file" && f.conflicted));
    assert!(repo
        .reopen_conflict(&runner, &before, 0, &review, true)
        .is_err());
    assert!(!fixture.0.join(".git/index.lock").exists());
}
#[cfg(unix)]
#[test]
fn reopen_conflict_refuses_stale_index_foreign_lock_and_symbolic_recovery_ref() {
    let (fixture, runner, repo, _) = reopen_fixture();
    let before = repo.snapshot(&runner).unwrap();
    let inventory = repo.reopen_inventory(&runner, &before).unwrap();
    let review = repo
        .reopen_review(&runner, &before, &inventory.fingerprint, 0)
        .unwrap();
    let original = fs::read(fixture.0.join(".git/index")).unwrap();
    fs::write(fixture.0.join(".git/index.lock"), b"foreign").unwrap();
    assert!(repo
        .reopen_conflict(&runner, &before, 0, &review, true)
        .is_err());
    assert_eq!(
        fs::read(fixture.0.join(".git/index.lock")).unwrap(),
        b"foreign"
    );
    fs::remove_file(fixture.0.join(".git/index.lock")).unwrap();
    fixture.git(&[
        "symbolic-ref",
        review.recovery_ref.as_ref().unwrap(),
        "refs/heads/main",
    ]);
    assert!(repo
        .reopen_conflict(&runner, &before, 0, &review, true)
        .is_err());
    assert_eq!(fs::read(fixture.0.join(".git/index")).unwrap(), original);
    fixture.git(&[
        "symbolic-ref",
        "--delete",
        review.recovery_ref.as_ref().unwrap(),
    ]);
    fs::write(fixture.0.join("file"), "different staged\r\n").unwrap();
    fixture.git(&["add", "file"]);
    assert!(repo
        .reopen_conflict(&runner, &before, 0, &review, true)
        .is_err());
    assert_eq!(fixture.git(&["show", ":file"]), "different staged");
}
#[cfg(unix)]
#[test]
fn reopen_conflict_inventory_survives_reopen_and_includes_clean_and_deleted_results() {
    for delete in [false, true] {
        let (fixture, runner, repo) = resolution_fixture();
        let head = fixture.git(&["rev-parse", "HEAD"]);
        fs::write(fixture.0.join(".git/MERGE_HEAD"), format!("{head}\n")).unwrap();
        if delete {
            fs::remove_file(fixture.0.join("file")).unwrap();
        } else {
            let original = fixture.git(&["show", "HEAD:file"]);
            fs::write(fixture.0.join("file"), format!("{original}\n")).unwrap();
        }
        let before = repo.snapshot(&runner).unwrap();
        let index = before.files.iter().position(|f| f.path == b"file").unwrap();
        let saved = repo.resolution_review(&runner, &before, index).unwrap();
        repo.mark_conflict_resolved(&runner, &before, index, &saved, true)
            .unwrap();
        let repo = Repository::open(&runner, &fixture.0).unwrap();
        let before = repo.snapshot(&runner).unwrap();
        if !delete {
            assert!(!before.files.iter().any(|f| f.path == b"file"));
        }
        let inventory = repo.reopen_inventory(&runner, &before).unwrap();
        assert_eq!(inventory.entries.len(), 1);
        let review = repo
            .reopen_review(&runner, &before, &inventory.fingerprint, 0)
            .unwrap();
        assert_eq!(review.current.is_none(), delete);
        repo.reopen_conflict(&runner, &before, 0, &review, true)
            .unwrap();
        assert_eq!(fixture.0.join("file").exists(), !delete);
        fs::remove_file(fixture.0.join(".git/MERGE_HEAD")).unwrap();
        let current = repo.snapshot(&runner).unwrap();
        assert!(repo.reopen_inventory(&runner, &current).is_err());
    }
}
