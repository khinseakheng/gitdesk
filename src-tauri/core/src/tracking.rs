//! Read-only ahead/behind counts from locally available upstream history.
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    pub name: Vec<u8>,
    pub ahead: Option<u64>,
    pub behind: Option<u64>,
    pub gone: bool,
}
fn invalid() -> GitError {
    GitError::new(
        ErrorKind::Git,
        "Branch tracking data is unavailable or changed. Refresh and try again.",
    )
}
fn counts(raw: &[u8]) -> Result<(Option<u64>, Option<u64>, bool)> {
    if raw == b"[gone]" {
        return Ok((None, None, true));
    }
    if raw.is_empty() {
        return Ok((Some(0), Some(0), false));
    }
    let text = std::str::from_utf8(raw).map_err(|_| invalid())?;
    let parts = text
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(invalid)?;
    let (mut ahead, mut behind) = (None, None);
    for part in parts.split(", ") {
        let (key, number) = part.split_once(' ').ok_or_else(invalid)?;
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let value = number.parse::<u64>().map_err(|_| invalid())?;
        if value == 0 || value > 9_007_199_254_740_991 {
            return Err(invalid());
        }
        match key {
            "ahead" if ahead.is_none() => ahead = Some(value),
            "behind" if behind.is_none() => behind = Some(value),
            _ => return Err(invalid()),
        }
    }
    Ok((Some(ahead.unwrap_or(0)), Some(behind.unwrap_or(0)), false))
}
fn field<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let end = input.iter().position(|b| *b == 0).ok_or_else(invalid)?;
    let value = &input[..end];
    *input = &input[end + 1..];
    Ok(value)
}
impl Repository {
    pub fn branch_tracking(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
    ) -> Result<Vec<Tracking>> {
        if expected.refs_error.is_some() {
            return Err(invalid());
        }
        let runner = runner.frozen()?;
        let shallow = runner.run(
            Some(&self.root),
            ["rev-parse", "--is-shallow-repository"],
            &Cancellation::default(),
        )?;
        if shallow != b"false\n" {
            return Err(GitError::new(
                ErrorKind::InvalidInput,
                "Ahead/behind counts are unavailable for shallow history.",
            ));
        }
        let raw = runner.run(
            Some(&self.root),
            [
                "-c",
                "protocol.file.allow=never",
                "-c",
                "protocol.https.allow=never",
                "-c",
                "protocol.ssh.allow=never",
                "for-each-ref",
                "--sort=refname",
                "--count=10001",
                "--format=%(refname)%00%(objectname)%00%(upstream)%00%(upstream:track)%00",
                "refs/heads/",
            ],
            &Cancellation::default(),
        )?;
        let mut input = raw.as_slice();
        let mut result = Vec::new();
        let expected_refs: std::collections::BTreeMap<_, _> = expected
            .references
            .iter()
            .filter(|r| r.kind == crate::refs::RefKind::Local)
            .map(|r| (r.name.as_slice(), r))
            .collect();
        let mut seen = 0;
        while !input.is_empty() {
            seen += 1;
            if seen > crate::refs::MAX_REFERENCES {
                return Err(crate::refs::limit());
            }
            let name = field(&mut input)?;
            let oid = field(&mut input)?;
            let upstream = field(&mut input)?;
            let track = field(&mut input)?;
            input = input.strip_prefix(b"\n").ok_or_else(invalid)?;
            let reference = expected_refs.get(name).ok_or_else(invalid)?;
            if reference.oid.as_deref().map(str::as_bytes) != Some(oid)
                || reference.upstream.as_deref().unwrap_or_default() != upstream
            {
                return Err(invalid());
            }
            if upstream.is_empty() {
                if !track.is_empty() {
                    return Err(invalid());
                }
                continue;
            }
            let (ahead, behind, gone) = counts(track)?;
            result.push(Tracking {
                name: name.to_vec(),
                ahead,
                behind,
                gone,
            });
        }
        if self.snapshot(&runner)? != *expected {
            return Err(invalid());
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracking_counts_distinguish_synced_diverged_gone_and_malformed() {
        assert_eq!(counts(b"").unwrap(), (Some(0), Some(0), false));
        assert_eq!(counts(b"[gone]").unwrap(), (None, None, true));
        assert_eq!(counts(b"[ahead 2]").unwrap(), (Some(2), Some(0), false));
        assert_eq!(counts(b"[behind 3]").unwrap(), (Some(0), Some(3), false));
        assert_eq!(
            counts(b"[ahead 2, behind 3]").unwrap(),
            (Some(2), Some(3), false)
        );
        for raw in [
            b"[ahead -1]".as_slice(),
            b"[ahead 0]",
            b"[ahead 1, ahead 2]",
            b"[behind x]",
            b"[ahead 9007199254740992]",
            b"ahead 1",
            b"[gone, ahead 1]",
        ] {
            assert!(counts(raw).is_err());
        }
    }
}
