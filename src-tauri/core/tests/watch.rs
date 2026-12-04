use gitdesk_core::watch::RepositoryWatch;
use std::{
    fs,
    time::{Duration, Instant},
};
#[test]
fn reading_repository_diffs_does_not_trigger_watcher_changes() {
    use gitdesk_core::{GitRunner, Repository};
    use std::process::Command;
    let root = std::env::temp_dir().join(format!("gitdesk-watch-read-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    assert!(Command::new("git")
        .args(["init", "-q"])
        .arg(&root)
        .status()
        .unwrap()
        .success());
    fs::write(root.join("file"), "content\n").unwrap();
    let runner = GitRunner::default();
    let repo = Repository::open(&runner, &root).unwrap();
    let mut watch = RepositoryWatch::new(&repo.root, &repo.git_dir, &repo.common_dir);
    for _ in 0..5 {
        let snapshot = repo.snapshot(&runner).unwrap();
        repo.working_patch_with_whitespace(&runner, &snapshot.files[0], false, false)
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !watch.changed().unwrap(),
            "read-only inspection generated a change event"
        );
    }
    drop(watch);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn watcher_recovers_missing_root_and_detects_atomic_nested_and_deleted_files() {
    let root = std::env::temp_dir().join(format!("gitdesk-watch-recovery-{}", std::process::id()));
    assert!(!root.exists());
    let mut watch = RepositoryWatch::new(&root, &root, &root);
    assert!(watch.limited());
    fs::create_dir(&root).unwrap();
    watch.rebuild();
    if watch.backend() == "periodic" {
        panic!("Expected a native backend on supported platforms");
    }
    fn changed(watch: &mut RepositoryWatch) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if watch.changed().unwrap() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "native change notification missing"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fs::create_dir(root.join("nested")).unwrap();
    changed(&mut watch);
    watch.rebuild();
    fs::write(root.join("nested/file"), "one").unwrap();
    changed(&mut watch);
    watch.rebuild();
    fs::write(root.join("nested/temp"), "two").unwrap();
    fs::rename(root.join("nested/temp"), root.join("nested/file")).unwrap();
    changed(&mut watch);
    watch.rebuild();
    fs::write(root.join("nested/file"), "three").unwrap();
    changed(&mut watch);
    watch.rebuild();
    fs::remove_file(root.join("nested/file")).unwrap();
    changed(&mut watch);
    #[cfg(target_os = "linux")]
    {
        fs::remove_dir(root.join("nested")).unwrap();
        changed(&mut watch);
        assert!(watch.limited(), "deleted watch must trigger fallback");
        fs::create_dir(root.join("nested")).unwrap();
        watch.rebuild();
        assert!(!watch.limited());
        fs::write(root.join("nested/recovered"), "ok").unwrap();
        changed(&mut watch);
    }
    drop(watch);
    fs::remove_dir_all(root).unwrap();
}
