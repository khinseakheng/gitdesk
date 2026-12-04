//! Bounded, read-only local tag inspection. Reference names stay native.
use crate::{
    refs::RefKind, Cancellation, ErrorKind, GitError, GitRunner, Repository, Result, Snapshot,
};
const MAX_ANNOTATION: usize = 256 * 1024;
const MAX_HEADER: usize = 16 * 1024;
#[derive(Debug)]
pub struct Tagger {
    pub identity: String,
    pub timestamp: Option<i64>,
    pub timezone: Option<String>,
}
#[derive(Debug)]
pub struct Annotation {
    pub name: String,
    pub object_oid: String,
    pub object_type: String,
    pub tagger: Option<Tagger>,
    pub message: String,
    pub lossy: bool,
    pub signature_present: bool,
}
#[derive(Debug)]
pub struct TagDetails {
    pub name: Vec<u8>,
    pub oid: String,
    pub object_type: String,
    pub target_oid: String,
    pub target_type: String,
    pub annotation: Option<Annotation>,
}
fn invalid() -> GitError {
    GitError::new(
        ErrorKind::InvalidInput,
        "Tag metadata is unavailable or malformed. Refresh and select the tag again.",
    )
}
fn full_oid(raw: &[u8]) -> bool {
    matches!(raw.len(), 40 | 64)
        && raw.iter().all(u8::is_ascii_hexdigit)
        && raw.iter().any(|b| *b != b'0')
}
fn kind(raw: &[u8]) -> bool {
    matches!(raw, b"commit" | b"tag" | b"tree" | b"blob")
}
fn text(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}
fn parse_tagger(raw: &[u8]) -> Tagger {
    let identity = text(raw);
    let parts: Vec<_> = identity.rsplitn(3, ' ').collect();
    if parts.len() == 3
        && parts[0].len() == 5
        && matches!(parts[0].as_bytes()[0], b'+' | b'-')
        && parts[0].as_bytes()[1..].iter().all(u8::is_ascii_digit)
        && parts[0][1..3].parse::<u8>().is_ok_and(|n| n <= 23)
        && parts[0][3..5].parse::<u8>().is_ok_and(|n| n <= 59)
    {
        if let Ok(timestamp) = parts[1].parse::<i64>() {
            return Tagger {
                identity: parts[2].into(),
                timestamp: Some(timestamp),
                timezone: Some(parts[0].into()),
            };
        }
    }
    // Preserve an unusual header for display instead of inventing date metadata.
    Tagger {
        identity,
        timestamp: None,
        timezone: None,
    }
}
fn parse_annotation(raw: &[u8]) -> Result<Annotation> {
    if raw.len() > MAX_ANNOTATION {
        return Err(GitError::new(
            ErrorKind::OutputLimit,
            "Tag annotation exceeds the 256 KiB inspection limit.",
        ));
    }
    let split = raw
        .windows(2)
        .position(|w| w == b"\n\n")
        .filter(|n| *n <= MAX_HEADER)
        .ok_or_else(invalid)?;
    let mut object = None;
    let mut object_type = None;
    let mut name = None;
    let mut tagger = None;
    for line in raw[..split].split(|b| *b == b'\n') {
        let Some(separator) = line.iter().position(|b| *b == b' ') else {
            return Err(invalid());
        };
        let key = &line[..separator];
        let value = &line[separator + 1..];
        match key {
            b"object" if object.is_none() && full_oid(value) => object = Some(text(value)),
            b"type" if object_type.is_none() && kind(value) => object_type = Some(text(value)),
            b"tag" if name.is_none() && !value.is_empty() && !value.contains(&0) => {
                name = Some(text(value))
            }
            b"tagger" if tagger.is_none() && !value.contains(&0) => {
                tagger = Some(parse_tagger(value))
            }
            b"object" | b"type" | b"tag" | b"tagger" => return Err(invalid()),
            _ => {} // Unrecognized metadata is never interpreted as commands.
        }
    }
    let message = &raw[split + 2..];
    let signature_present = message.split(|b| *b == b'\n').any(|line| {
        matches!(
            line,
            b"-----BEGIN PGP SIGNATURE-----" | b"-----BEGIN SSH SIGNATURE-----"
        )
    });
    Ok(Annotation {
        name: name.ok_or_else(invalid)?,
        object_oid: object.ok_or_else(invalid)?,
        object_type: object_type.ok_or_else(invalid)?,
        tagger,
        message: text(message),
        lossy: std::str::from_utf8(raw).is_err(),
        signature_present,
    })
}
fn output_line(raw: &[u8]) -> Result<&[u8]> {
    raw.strip_suffix(b"\n")
        .filter(|v| !v.contains(&b'\n'))
        .ok_or_else(invalid)
}
impl Repository {
    pub fn tag_details(
        &self,
        runner: &GitRunner,
        expected: &Snapshot,
        index: usize,
    ) -> Result<TagDetails> {
        let runner = runner.for_local_inspection()?;
        if expected.refs_error.is_some() || self.snapshot(&runner)? != *expected {
            return Err(invalid());
        }
        let tag = expected
            .references
            .get(index)
            .filter(|r| r.kind == RefKind::Tag && r.symbolic_target.is_none())
            .ok_or_else(invalid)?;
        let oid = tag
            .oid
            .as_deref()
            .filter(|oid| full_oid(oid.as_bytes()))
            .ok_or_else(invalid)?;
        let run = |args: Vec<String>| {
            let mut command = vec!["--no-replace-objects".to_owned()];
            command.extend(args);
            runner.run(Some(&self.root), command, &Cancellation::default())
        };
        let raw_type = run(vec!["cat-file".into(), "-t".into(), oid.into()])?;
        let object_type = output_line(&raw_type)?;
        if !kind(object_type) {
            return Err(invalid());
        }
        let annotation = if object_type == b"tag" {
            let size = run(vec!["cat-file".into(), "-s".into(), oid.into()])?;
            let size = std::str::from_utf8(output_line(&size)?)
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or_else(invalid)?;
            if size > MAX_ANNOTATION {
                return Err(GitError::new(
                    ErrorKind::OutputLimit,
                    "Tag annotation exceeds the 256 KiB inspection limit.",
                ));
            }
            let raw = run(vec!["cat-file".into(), "tag".into(), oid.into()])?;
            if raw.len() != size {
                return Err(invalid());
            }
            let annotation = parse_annotation(&raw)?;
            let actual_type = run(vec![
                "cat-file".into(),
                "-t".into(),
                annotation.object_oid.clone(),
            ])?;
            if output_line(&actual_type)? != annotation.object_type.as_bytes() {
                return Err(invalid());
            }
            Some(annotation)
        } else {
            None
        };
        let raw_target = run(vec![
            "rev-parse".into(),
            "--verify".into(),
            "--end-of-options".into(),
            format!("{oid}^{{}}"),
        ])?;
        let target_oid = output_line(&raw_target)?;
        if !full_oid(target_oid) {
            return Err(invalid());
        }
        let raw_target_type = run(vec!["cat-file".into(), "-t".into(), text(target_oid)])?;
        let target_type = output_line(&raw_target_type)?;
        if !kind(target_type) || target_type == b"tag" || self.snapshot(&runner)? != *expected {
            return Err(invalid());
        }
        Ok(TagDetails {
            name: tag.name.clone(),
            oid: oid.into(),
            object_type: text(object_type),
            target_oid: text(target_oid),
            target_type: text(target_type),
            annotation,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annotation_parser_preserves_text_and_never_verifies_signature_markers() {
        let oid = "a".repeat(40);
        let raw = format!("object {oid}\ntype commit\ntag release\ntagger Test Name <test@example.invalid> 1700000000 +0700\n\nMessage <script>no HTML</script>\n\n-----BEGIN SSH SIGNATURE-----\nnot a real signature\n");
        let tag = parse_annotation(raw.as_bytes()).unwrap();
        assert_eq!(tag.message, raw.split_once("\n\n").unwrap().1);
        assert!(tag.signature_present);
        assert!(!tag.lossy);
        let tagger = tag.tagger.unwrap();
        assert_eq!(tagger.identity, "Test Name <test@example.invalid>");
        assert_eq!(tagger.timestamp, Some(1700000000));
        assert_eq!(tagger.timezone.as_deref(), Some("+0700"));
        assert!(
            parse_annotation(format!("object {oid}\ntype commit\ntag release\n\n").as_bytes())
                .unwrap()
                .tagger
                .is_none()
        );
        assert!(parse_tagger(b"Unusual tagger without a date")
            .timestamp
            .is_none());
    }
    #[test]
    fn annotation_parser_rejects_ambiguous_headers_and_bounds_data() {
        let oid = "a".repeat(64);
        for header in [
            format!("object {oid}\ntype commit\ntag x\nobject {oid}"),
            format!("object {oid}\ntype unknown\ntag x"),
            "object HEAD\ntype commit\ntag x".into(),
            format!("object {oid}\ntype commit"),
            format!("object {oid}\ntype commit\ntag x\ntag y"),
        ] {
            assert!(parse_annotation(format!("{header}\n\nmessage").as_bytes()).is_err());
        }
        assert!(parse_annotation(&vec![b'x'; MAX_ANNOTATION + 1]).is_err());
        let mut raw = format!("object {oid}\ntype commit\ntag x\n\n").into_bytes();
        raw.extend([255, 0, b'\n']);
        let parsed = parse_annotation(&raw).unwrap();
        assert!(parsed.lossy);
        assert!(parsed.message.contains('\0'));
        assert!(!parsed.signature_present);
    }
}
