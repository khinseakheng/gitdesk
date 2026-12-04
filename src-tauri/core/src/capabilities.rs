use crate::{Cancellation, GitRunner};
use crate::{ErrorKind, GitError, Result};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone)]
pub struct GitCapabilities {
    pub version: String,
    /// None means the isolated probe failed, not that support was disproved.
    pub sha256: Option<bool>,
}

struct ProbeDirectory(PathBuf);
impl Drop for ProbeDirectory {
    fn drop(&mut self) {
        // Only remove the unique directory created by this probe.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl GitRunner {
    pub fn capabilities(&self) -> Result<GitCapabilities> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut runner = self.frozen()?;
        runner.timeout = Duration::from_secs(10);
        let version = runner.version()?;
        let detected = GitVersion::parse(&version)?;
        if !detected.supported() {
            return Ok(GitCapabilities {
                version,
                sha256: None,
            });
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "gitdesk-probe-{}-{nonce}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        if std::fs::create_dir(&path).is_err() {
            return Ok(GitCapabilities {
                version,
                sha256: None,
            });
        }
        let directory = ProbeDirectory(path);
        let cancel = Cancellation::default();
        let sha256 = runner
            .run(
                Some(&directory.0),
                ["init", "--bare", "--object-format=sha256", "--template="],
                &cancel,
            )
            .and_then(|_| {
                runner.run(
                    Some(&directory.0),
                    ["rev-parse", "--show-object-format"],
                    &cancel,
                )
            })
            .ok()
            .map(|output| output == b"sha256\n" || output == b"sha256\r\n");
        Ok(GitCapabilities { version, sha256 })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}
pub const MINIMUM_VERSION: GitVersion = GitVersion {
    major: 2,
    minor: 31,
    patch: 0,
};
impl GitVersion {
    pub fn parse(output: &str) -> Result<Self> {
        let invalid = || {
            GitError::new(ErrorKind::Unavailable, "Git returned an unrecognized version. Select a standard Git installation (2.31 or newer) on PATH.")
        };
        let token = output
            .strip_prefix("git version ")
            .and_then(|s| s.split_whitespace().next())
            .ok_or_else(invalid)?;
        let mut parts = token.split('.');
        let major = parts
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
        let minor = parts
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
        let patch = parts
            .next()
            .ok_or_else(invalid)?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .map_err(|_| invalid())?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
    pub fn supported(self) -> bool {
        self >= MINIMUM_VERSION
    }
    pub fn require_supported(self) -> Result<()> {
        if self.supported() {
            Ok(())
        } else {
            Err(GitError::new(ErrorKind::Unavailable, "GitDesk requires Git 2.31 or newer. Update system Git, then retry. No repository action was started."))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_platform_and_vendor_suffixes() {
        for version in [
            "git version 2.43.0\n",
            "git version 2.43.0.windows.1",
            "git version 2.43.0 (Apple Git-1)",
            "git version 2.43.0-rc1",
        ] {
            assert_eq!(
                GitVersion::parse(version).unwrap(),
                GitVersion {
                    major: 2,
                    minor: 43,
                    patch: 0
                }
            );
        }
    }
    #[test]
    fn enforces_boundary_and_rejects_unknown_output() {
        assert!(!GitVersion::parse("git version 2.30.9").unwrap().supported());
        assert!(GitVersion::parse("git version 2.31.0").unwrap().supported());
        assert!(GitVersion::parse("git version 3.0.0").unwrap().supported());
        for invalid in [
            "unknown",
            "git version x.2.3",
            "git version 2.31",
            "git version 2.31.no",
            "git version 99999999999999.1.0",
        ] {
            assert!(GitVersion::parse(invalid).is_err());
        }
    }
}
