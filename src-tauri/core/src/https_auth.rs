//! One-fetch HTTPS authorization. Secrets never become command arguments or files.
use crate::{ErrorKind, GitError, GitRunner, Result};
use std::{ffi::OsString, process::Command, sync::Arc};
pub(crate) struct Authorization {
    url: String,
    header: String,
}
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
fn encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for block in bytes.chunks(3) {
        let bits = (u32::from(block[0]) << 16)
            | (u32::from(*block.get(1).unwrap_or(&0)) << 8)
            | u32::from(*block.get(2).unwrap_or(&0));
        result.push(TABLE[((bits >> 18) & 63) as usize] as char);
        result.push(TABLE[((bits >> 12) & 63) as usize] as char);
        result.push(if block.len() > 1 {
            TABLE[((bits >> 6) & 63) as usize] as char
        } else {
            '='
        });
        result.push(if block.len() > 2 {
            TABLE[(bits & 63) as usize] as char
        } else {
            '='
        });
    }
    result
}
pub fn endpoint_host(url: &str) -> Result<String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| invalid("Session credentials require an HTTPS remote."))?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty()
        || host.len() > 300
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
        || url.len() > 4096
        || url.contains(['?', '#', '\\'])
        || url.chars().any(char::is_control)
    {
        return Err(invalid(
            "The HTTPS remote address is unsupported for session authentication.",
        ));
    }
    Ok(host.into())
}
impl GitRunner {
    pub fn with_https_credentials(
        &self,
        url: &str,
        username: &str,
        password: &str,
    ) -> Result<Self> {
        endpoint_host(url)?;
        if username.is_empty()
            || username.len() > 256
            || username.contains(':')
            || username.chars().any(char::is_control)
            || password.is_empty()
            || password.len() > 8192
            || password.chars().any(char::is_control)
        {
            return Err(invalid(
                "Enter a username and token/password without control characters.",
            ));
        }
        let mut runner = self.frozen()?;
        runner.https_authorization = Some(Arc::new(Authorization {
            url: url.into(),
            header: format!(
                "Authorization: Basic {}",
                encode(format!("{username}:{password}").as_bytes())
            ),
        }));
        Ok(runner)
    }
}
impl Authorization {
    pub(crate) fn check_target(&self, url: &str) -> Result<()> {
        if url != self.url {
            return Err(invalid(
                "Remote URL changed. Cancel sign-in and fetch again to review its destination.",
            ));
        }
        Ok(())
    }
    pub(crate) fn apply(&self, cmd: &mut Command, args: &[OsString]) -> Result<()> {
        let mut index = 0;
        while args.get(index).is_some_and(|a| a == "-c") {
            index += 2;
        }
        if args.get(index).is_none_or(|a| a != "fetch") {
            return Ok(());
        }
        let target = args
            .iter()
            .position(|a| a == "--")
            .and_then(|i| args.get(i + 1))
            .and_then(|a| a.to_str())
            .ok_or_else(|| invalid("Authenticated fetch destination is unavailable."))?;
        self.check_target(target)?;
        cmd.args([
            "-c",
            "http.extraHeader=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.saveCookies=false",
            "--config-env=http.extraHeader=GITDESK_FETCH_AUTH_HEADER",
        ]);
        cmd.env("GITDESK_FETCH_AUTH_HEADER", &self.header);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_bounded_and_bound_to_exact_https_destination() {
        let runner = GitRunner::default()
            .with_https_credentials("https://example.invalid/repo", "user", "dummy")
            .unwrap();
        let auth = runner.https_authorization.as_ref().unwrap();
        assert_eq!(auth.header, "Authorization: Basic dXNlcjpkdW1teQ==");
        assert!(auth.check_target("https://other.invalid/repo").is_err());
        assert!(auth.check_target("https://example.invalid/other").is_err());
        for (url, user, password) in [
            ("http://example.invalid/repo", "u", "p"),
            ("https://u@example.invalid/repo", "u", "p"),
            ("https://example.invalid/repo", "u:x", "p"),
            ("https://example.invalid/repo", "u", "p\n"),
        ] {
            assert!(GitRunner::default()
                .with_https_credentials(url, user, password)
                .is_err());
        }
        assert_eq!(encode(b"a"), "YQ==");
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(encode(b"abc"), "YWJj");
    }
    #[test]
    fn authorization_is_only_in_fetch_child_environment() {
        let runner = GitRunner::default()
            .with_https_credentials("https://example.invalid/repo", "fixture", "dummy-secret")
            .unwrap();
        let auth = runner.https_authorization.as_ref().unwrap();
        let mut command = Command::new("git");
        auth.apply(
            &mut command,
            &["fetch", "--", "https://example.invalid/repo"].map(Into::into),
        )
        .unwrap();
        assert!(!command
            .get_args()
            .any(|a| a.to_string_lossy().contains("dummy-secret")
                || a.to_string_lossy().contains("Basic")));
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "GITDESK_FETCH_AUTH_HEADER" && value.is_some()));
        let mut read = Command::new("git");
        auth.apply(&mut read, &["status".into()]).unwrap();
        assert!(!read
            .get_envs()
            .any(|(key, _)| key == "GITDESK_FETCH_AUTH_HEADER"));
        let mut wrong = Command::new("git");
        assert!(auth
            .apply(
                &mut wrong,
                &["fetch", "--", "https://other.invalid/repo"].map(Into::into)
            )
            .is_err());
    }
}
