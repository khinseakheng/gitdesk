//! Byte-preserving read-only reference inventory. Names never become command arguments.
use crate::{Cancellation, ErrorKind, GitError, GitRunner, Repository, Result};

pub const MAX_REFERENCES: usize = 10_000;
const FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(*objectname)%00%(*objecttype)%00%(symref)%00%(HEAD)%00%(worktreepath)%00%(upstream)%00";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
    Stash,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub name: Vec<u8>,
    pub oid: Option<String>,
    pub object_type: String,
    pub target_oid: Option<String>,
    pub symbolic_target: Option<Vec<u8>>,
    pub upstream: Option<Vec<u8>>,
    pub kind: RefKind,
    pub current: bool,
    pub checked_out: bool,
}
impl Reference {
    pub fn short_name(&self) -> &[u8] {
        for prefix in [
            b"refs/heads/".as_slice(),
            b"refs/remotes/",
            b"refs/tags/",
            b"refs/",
        ] {
            if let Some(short) = self.name.strip_prefix(prefix) {
                return short;
            }
        }
        &self.name
    }
}
fn invalid() -> GitError {
    GitError::new(ErrorKind::Git, "Git returned malformed reference data. Refresh the repository and inspect refs using trusted Git tools.")
}
pub(crate) fn limit() -> GitError {
    GitError::new(ErrorKind::OutputLimit, "Reference inventory exceeds 10,000 entries. No partial list is shown. Narrowed/paged reference loading is required for this repository.")
}
fn oid(value: &[u8]) -> Result<String> {
    if !(4..=128).contains(&value.len()) || !value.iter().all(u8::is_ascii_hexdigit) {
        return Err(invalid());
    }
    String::from_utf8(value.to_vec()).map_err(|_| invalid())
}
fn field<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let end = input
        .iter()
        .position(|byte| *byte == 0)
        .ok_or_else(invalid)?;
    let result = &input[..end];
    *input = &input[end + 1..];
    Ok(result)
}
fn newline(input: &mut &[u8]) -> Result<()> {
    if let Some(rest) = input.strip_prefix(b"\n") {
        *input = rest;
        Ok(())
    } else {
        Err(invalid())
    }
}
pub(crate) fn ref_name(value: &[u8]) -> bool {
    value.starts_with(b"refs/")
        && !value.ends_with(b".")
        && !value.windows(2).any(|pair| pair == b".." || pair == b"@{")
        && !value
            .iter()
            .any(|byte| *byte <= b' ' || *byte == 127 || b"~^:?*[\\".contains(byte))
        && value
            .split(|byte| *byte == b'/')
            .all(|part| !part.is_empty() && !part.starts_with(b".") && !part.ends_with(b".lock"))
}
pub fn parse_references(mut input: &[u8]) -> Result<Vec<Reference>> {
    let mut refs = Vec::new();
    while !input.is_empty() {
        if refs.len() >= MAX_REFERENCES {
            return Err(limit());
        }
        let name = field(&mut input)?;
        let object = field(&mut input)?;
        let object_type = field(&mut input)?;
        let target = field(&mut input)?;
        let target_type = field(&mut input)?;
        let symbolic = field(&mut input)?;
        let head = field(&mut input)?;
        let worktree = field(&mut input)?;
        let upstream = field(&mut input)?;
        newline(&mut input)?;
        let kind = if name.starts_with(b"refs/heads/") {
            RefKind::Local
        } else if name.starts_with(b"refs/remotes/") {
            RefKind::Remote
        } else if name.starts_with(b"refs/tags/") {
            RefKind::Tag
        } else if name == b"refs/stash" {
            RefKind::Stash
        } else {
            return Err(invalid());
        };
        if target.is_empty() != target_type.is_empty()
            || !ref_name(name)
            || (!symbolic.is_empty() && !ref_name(symbolic))
            || (!upstream.is_empty() && !ref_name(upstream))
            || ![b"commit".as_slice(), b"tag", b"tree", b"blob"].contains(&object_type)
            || (!target.is_empty()
                && ![b"commit".as_slice(), b"tag", b"tree", b"blob"].contains(&target_type))
            || ![b"*".as_slice(), b" "].contains(&head)
        {
            return Err(invalid());
        }
        refs.push(Reference {
            name: name.to_vec(),
            oid: Some(oid(object)?),
            object_type: String::from_utf8_lossy(object_type).into(),
            target_oid: if target.is_empty() {
                None
            } else {
                Some(oid(target)?)
            },
            symbolic_target: if symbolic.is_empty() {
                None
            } else {
                Some(symbolic.to_vec())
            },
            upstream: if upstream.is_empty() {
                None
            } else {
                Some(upstream.to_vec())
            },
            kind,
            current: head == b"*",
            checked_out: !worktree.is_empty(),
        });
    }
    Ok(refs)
}
impl Repository {
    pub fn references(&self, runner: &GitRunner) -> Result<Vec<Reference>> {
        let runner = runner.frozen()?;
        let cancel = Cancellation::default();
        let raw = runner.run(
            Some(&self.root),
            [
                "for-each-ref",
                "--sort=refname",
                "--count=10001",
                FORMAT,
                "refs/heads/",
                "refs/remotes/",
                "refs/tags/",
                "refs/stash",
            ],
            &cancel,
        )?;
        let mut refs = parse_references(&raw)?;
        if let Some(position) = refs
            .iter()
            .position(|reference| reference.name == b"refs/stash")
        {
            let tip = refs.remove(position);
            // Only OIDs are read; selectors are assigned from actual reflog order.
            // Disabling signature display prevents user log configuration launching GPG.
            let raw = runner.run(
                Some(&self.root),
                [
                    "-c",
                    "log.showSignature=false",
                    "reflog",
                    "show",
                    "--no-notes",
                    "--format=%H%x00",
                    "--max-count=10001",
                    "refs/stash",
                    "--",
                ],
                &cancel,
            )?;
            if raw.is_empty() {
                refs.push(tip);
            } else {
                let mut input = raw.as_slice();
                let mut index = 0;
                while !input.is_empty() {
                    if refs.len() >= MAX_REFERENCES {
                        return Err(limit());
                    }
                    let object = oid(field(&mut input)?)?;
                    newline(&mut input)?;
                    refs.push(Reference {
                        name: format!("refs/stash@{{{index}}}").into_bytes(),
                        oid: Some(object),
                        object_type: "commit".into(),
                        target_oid: None,
                        symbolic_target: None,
                        upstream: None,
                        kind: RefKind::Stash,
                        current: false,
                        checked_out: false,
                    });
                    index += 1;
                }
            }
        }
        Ok(refs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nul_fields_preserve_non_utf8_names_and_newline_worktree_paths() {
        let data = b"refs/heads/feature/\xff\0abcd\0commit\0\0\0\0*\0/a\npath\0refs/remotes/origin/feature/\xff\0\n";
        let refs = parse_references(data).unwrap();
        assert_eq!(refs[0].short_name(), b"feature/\xff");
        assert!(refs[0].current && refs[0].checked_out);
        assert_eq!(
            refs[0].upstream.as_deref(),
            Some(b"refs/remotes/origin/feature/\xff".as_slice())
        );
    }
    #[test]
    fn malformed_fields_do_not_become_partial_inventories() {
        for raw in [
            b"refs/heads/a\0".as_slice(),
            b"refs/heads/a\0oops\0commit\0\0\0\0 \0\0\0\n",
            b"refs/tags/a\0abcd\0command\0\0\0\0 \0\0\0\n",
            b"refs/heads/a\0abcd\0commit\0\0\0\0 \0\0\0",
        ] {
            assert!(parse_references(raw).is_err());
        }
        let record = b"refs/heads/a\0abcd\0commit\0\0\0\0 \0\0\0\n";
        assert_eq!(
            parse_references(&record.repeat(MAX_REFERENCES + 1))
                .unwrap_err()
                .kind,
            ErrorKind::OutputLimit
        );
    }
}
