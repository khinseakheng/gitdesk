//! User-selected Git and transport policy. No shell command strings are accepted.
use crate::{ErrorKind, GitError, GitRunner, Result};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkPolicy {
    pub offline: bool,
    pub proxy: Option<String>,
    pub bypass: Vec<String>,
    pub ca_file: Option<PathBuf>,
}
fn valid_proxy_endpoint(endpoint: &str) -> bool {
    let (host, port) = if let Some(rest) = endpoint.strip_prefix('[') {
        let Some((address, suffix)) = rest.split_once(']') else {
            return false;
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let port = if suffix.is_empty() {
            None
        } else if let Some(port) = suffix.strip_prefix(':') {
            Some(port)
        } else {
            return false;
        };
        (address, port)
    } else {
        let (host, port) = endpoint
            .split_once(':')
            .map_or((endpoint, None), |(host, port)| (host, Some(port)));
        if host.is_empty()
            || !host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
        {
            return false;
        }
        (host, port)
    };
    !host.is_empty() && port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0))
}
impl NetworkPolicy {
    pub fn validate(&self) -> Result<()> {
        if let Some(proxy) = &self.proxy {
            let endpoint = proxy
                .strip_prefix("http://")
                .or_else(|| proxy.strip_prefix("https://"))
                .ok_or_else(|| invalid("Proxy must use http:// or https://."))?;
            if !valid_proxy_endpoint(endpoint)
                || endpoint.len() > 512
                || endpoint
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace() || "@/?#\\".contains(c))
            {
                return Err(invalid(
                    "Proxy must contain a host and optional port without credentials or a path.",
                ));
            }
        }
        if self.bypass.len() > 64
            || self.bypass.iter().any(|entry| {
                entry.is_empty()
                    || entry.len() > 253
                    || entry
                        .chars()
                        .any(|c| !c.is_ascii_alphanumeric() && !".-:*[]/".contains(c))
            })
        {
            return Err(invalid(
                "Proxy bypass entries must be host/domain/IP patterns, at most 64 entries.",
            ));
        }
        if let Some(path) = &self.ca_file {
            if !path.is_absolute() || !path.is_file() {
                return Err(invalid("Choose an existing absolute CA certificate file."));
            }
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(path)
                .map_err(|_| invalid("CA certificate file cannot be read."))?
                .take(1024 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| invalid("CA certificate file cannot be read."))?;
            if bytes.len() > 1024 * 1024
                || !bytes
                    .windows(27)
                    .any(|w| w == b"-----BEGIN CERTIFICATE-----")
                || !bytes.windows(25).any(|w| w == b"-----END CERTIFICATE-----")
            {
                return Err(invalid(
                    "CA file must be a PEM certificate bundle smaller than 1 MiB.",
                ));
            }
        }
        Ok(())
    }
    pub fn check_arguments(&self, args: &[OsString]) -> Result<()> {
        let mut index = 0;
        while index < args.len() {
            if args[index] == OsStr::new("-c") || args[index] == OsStr::new("-C") {
                index += 2;
                continue;
            }
            if args[index].to_string_lossy().starts_with('-') {
                index += 1;
                continue;
            }
            break;
        }
        let remote = args.get(index).is_some_and(|arg| {
            [
                "clone",
                "fetch",
                "pull",
                "push",
                "ls-remote",
                "submodule",
                "lfs",
            ]
            .iter()
            .any(|command| arg == OsStr::new(command))
        }) || (args.get(index) == Some(&OsString::from("remote"))
            && args.get(index + 1) == Some(&OsString::from("update")));
        if self.offline && remote {
            return Err(GitError::new(ErrorKind::NetworkDisabled,"Offline mode blocks this Git network operation. Local inspection remains available."));
        }
        Ok(())
    }
    pub(crate) fn overrides(&self, args: &[OsString]) -> Vec<OsString> {
        let mut result = vec![];
        if let Some(proxy) = &self.proxy {
            result.extend([
                OsString::from("-c"),
                OsString::from(format!("http.proxy={proxy}")),
            ]);
        }
        if let Some(ca) = &self.ca_file {
            let mut value = OsString::from("http.sslCAInfo=");
            value.push(ca);
            result.extend([OsString::from("-c"), value]);
        }
        // Override URL-specific insecure settings too; a global sslVerify=true is insufficient.
        for source in args
            .iter()
            .filter_map(|arg| arg.to_str())
            .filter(|arg| arg.starts_with("https://"))
        {
            result.extend([
                OsString::from("-c"),
                OsString::from(format!("http.{source}.sslVerify=true")),
            ]);
            result.extend([
                OsString::from("-c"),
                OsString::from(format!("http.{source}.proxySSLVerify=true")),
            ]);
            if let Some(proxy) = &self.proxy {
                result.extend([
                    OsString::from("-c"),
                    OsString::from(format!("http.{source}.proxy={proxy}")),
                ]);
            }
            if let Some(ca) = &self.ca_file {
                let mut value = OsString::from(format!("http.{source}.sslCAInfo="));
                value.push(ca);
                result.extend([OsString::from("-c"), value]);
            }
        }
        result
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeConfiguration {
    pub executable: PathBuf,
    pub network: NetworkPolicy,
}
impl Default for RuntimeConfiguration {
    fn default() -> Self {
        Self {
            executable: PathBuf::from("git"),
            network: NetworkPolicy::default(),
        }
    }
}
fn invalid(message: &str) -> GitError {
    GitError::new(ErrorKind::InvalidInput, message)
}
pub fn executable_path(path: &Path) -> Result<PathBuf> {
    if path == Path::new("git") {
        return Ok(path.to_path_buf());
    }
    if !path.is_absolute() {
        return Err(invalid(
            "Select Git using an absolute executable path. Leave it empty to use Git on PATH.",
        ));
    }
    let path = path
        .canonicalize()
        .map_err(|_| invalid("Git executable is missing or inaccessible."))?;
    if !path.is_file() {
        return Err(invalid("Git executable must be a file."));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(&path)
            .map_err(|_| invalid("Git executable cannot be inspected."))?
            .permissions()
            .mode()
            & 0o111
            == 0
        {
            return Err(invalid("Selected Git file is not executable."));
        }
    }
    #[cfg(windows)]
    if path
        .extension()
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("exe"))
    {
        return Err(invalid(
            "Select a native .exe Git binary. Batch files and shell commands are not accepted.",
        ));
    }
    Ok(path)
}
impl GitRunner {
    pub fn resolved_executable(&self) -> Result<PathBuf> {
        let config = self.configuration()?;
        if config.executable != Path::new("git") {
            return executable_path(&config.executable);
        }
        let paths = std::env::var_os("PATH").ok_or_else(|| invalid("PATH is unavailable."))?;
        for folder in std::env::split_paths(&paths) {
            let file = folder.join(if cfg!(windows) { "git.exe" } else { "git" });
            if let Ok(file) = executable_path(&file) {
                return Ok(file);
            }
        }
        Err(invalid("System Git could not be located on PATH."))
    }
    pub fn configuration(&self) -> Result<RuntimeConfiguration> {
        self.configuration
            .read()
            .map(|value| value.clone())
            .map_err(|_| invalid("Git configuration is unavailable. Restart GitDesk."))
    }
    /// Local metadata inspection must never start an implicit promisor transport.
    pub fn for_local_inspection(&self) -> Result<Self> {
        let mut runner = self.frozen()?;
        runner.local_inspection = true;
        Ok(runner)
    }
    pub fn frozen(&self) -> Result<Self> {
        Ok(Self {
            configuration: Arc::new(RwLock::new(self.configuration()?)),
            timeout: self.timeout,
            https_authorization: self.https_authorization.clone(),
            ref_transaction_input: self.ref_transaction_input.clone(),
            ref_transaction_guard: self.ref_transaction_guard.clone(),
            tag_object_input: self.tag_object_input.clone(),
            blob_input: self.blob_input.clone(),
            index_file: self.index_file.clone(),
            local_inspection: self.local_inspection,
        })
    }
    /// Validate/probe first, then keep runtime and persistence together. A failed persist leaves the old runner active.
    pub fn reconfigure<T, E>(
        &self,
        mut candidate: RuntimeConfiguration,
        persist: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E>
    where
        E: From<GitError>,
    {
        candidate.network.validate().map_err(E::from)?;
        candidate.executable = executable_path(&candidate.executable).map_err(E::from)?;
        let previous = self.configuration().map_err(E::from)?;
        if candidate.executable != previous.executable {
            let probe = Self {
                configuration: Arc::new(RwLock::new(candidate.clone())),
                timeout: std::time::Duration::from_secs(10),
                https_authorization: None,
                ref_transaction_input: None,
                ref_transaction_guard: None,
                tag_object_input: None,
                blob_input: None,
                index_file: None,
                local_inspection: self.local_inspection,
            };
            probe.ensure_compatible().map_err(E::from)?;
        }
        let mut current = self
            .configuration
            .write()
            .map_err(|_| E::from(invalid("Git configuration is unavailable.")))?;
        if *current != previous {
            return Err(E::from(invalid(
                "Git configuration changed during validation. Reload and retry.",
            )));
        }
        let result = persist()?;
        *current = candidate;
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_authority_rejects_ambiguous_hosts_and_invalid_ports() {
        for endpoint in [
            "localhost",
            "proxy.example:8080",
            "127.0.0.1:3128",
            "[::1]:443",
        ] {
            assert!(NetworkPolicy {
                proxy: Some(format!("https://{endpoint}")),
                ..Default::default()
            }
            .validate()
            .is_ok());
        }
        for endpoint in [
            "",
            ":8080",
            "host:",
            "host:0",
            "host:65536",
            "host:443:80",
            "[bad]:443",
            "[::1]junk",
            "user:secret@host",
            "host/path",
            "host\n",
        ] {
            assert!(
                NetworkPolicy {
                    proxy: Some(format!("https://{endpoint}")),
                    ..Default::default()
                }
                .validate()
                .is_err(),
                "{endpoint:?}"
            );
        }
    }
    #[test]
    fn offline_is_enforced_at_the_process_boundary() {
        let policy = NetworkPolicy {
            offline: true,
            ..Default::default()
        };
        assert!(policy
            .check_arguments(&["clone".into(), "/tmp/repo".into()])
            .is_err());
        assert!(policy.check_arguments(&["status".into()]).is_ok());
        assert!(policy
            .check_arguments(&["diff".into(), "--".into(), "fetch".into()])
            .is_ok());
    }
    #[test]
    fn rejects_proxy_credentials_invalid_bypass_and_missing_ca() {
        for proxy in [
            "socks://host",
            "https://user:secret@host",
            "http://host/path",
            "http://host\n",
        ] {
            assert!(NetworkPolicy {
                proxy: Some(proxy.into()),
                ..Default::default()
            }
            .validate()
            .is_err());
        }
        assert!(NetworkPolicy {
            bypass: vec!["host;cmd".into()],
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(NetworkPolicy {
            ca_file: Some(PathBuf::from("/nonexistent/ca.pem")),
            ..Default::default()
        }
        .validate()
        .is_err());
    }
    #[test]
    fn failed_persistence_rolls_back_runtime() {
        let runner = GitRunner::default();
        let old = runner.configuration().unwrap();
        let mut next = old.clone();
        next.network.offline = true;
        let result: Result<()> = runner.reconfigure(next, || Err(invalid("disk failure")));
        assert!(result.is_err());
        assert_eq!(runner.configuration().unwrap(), old);
    }
    #[test]
    fn successful_policy_applies_to_all_clones_and_preserves_frozen_operations() {
        let runner = GitRunner::default();
        let other = runner.clone();
        let frozen = runner.frozen().unwrap();
        let mut next = runner.configuration().unwrap();
        next.network.offline = true;
        let result: Result<()> = runner.reconfigure(next, || Ok(()));
        assert!(result.is_ok());
        assert!(other.configuration().unwrap().network.offline);
        assert!(!frozen.configuration().unwrap().network.offline);
    }
    #[test]
    fn url_specific_tls_overrides_are_present() {
        let args = vec![
            OsString::from("clone"),
            OsString::from("https://example.invalid/team/repo"),
        ];
        let overrides = NetworkPolicy::default().overrides(&args);
        assert!(overrides.contains(&OsString::from(
            "http.https://example.invalid/team/repo.sslVerify=true"
        )));
    }
}
