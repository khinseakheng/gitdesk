//! Only recognized phase names and numeric counters cross the process boundary.
//! Raw stderr (URLs, credentials, paths, remote messages) never reaches callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressPhase {
    Counting,
    Compressing,
    Receiving,
    Resolving,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitProgress {
    pub phase: ProgressPhase,
    pub percent: u8,
    pub completed: u64,
    pub total: u64,
}
impl GitProgress {
    pub fn phase_name(self) -> &'static str {
        match self.phase {
            ProgressPhase::Counting => "Counting objects",
            ProgressPhase::Compressing => "Compressing objects",
            ProgressPhase::Receiving => "Receiving objects",
            ProgressPhase::Resolving => "Resolving deltas",
        }
    }
}
fn parse(line: &[u8]) -> Option<GitProgress> {
    let line = line.strip_prefix(b"remote: ").unwrap_or(line);
    let (phase, raw) = [
        (ProgressPhase::Counting, b"Counting objects: ".as_slice()),
        (
            ProgressPhase::Compressing,
            b"Compressing objects: ".as_slice(),
        ),
        (ProgressPhase::Receiving, b"Receiving objects: ".as_slice()),
        (ProgressPhase::Resolving, b"Resolving deltas: ".as_slice()),
    ]
    .into_iter()
    .find_map(|(phase, prefix)| line.strip_prefix(prefix).map(|rest| (phase, rest)))?;
    let text = std::str::from_utf8(raw).ok()?;
    let (percent, counts) = text.trim_start().split_once("% (")?;
    let percent: u8 = percent.parse().ok()?;
    let (counts, _) = counts.split_once(')')?;
    let (completed, total) = counts.split_once('/')?;
    let completed: u64 = completed.parse().ok()?;
    let total: u64 = total.parse().ok()?;
    if percent > 100 || total == 0 || completed > total {
        return None;
    }
    Some(GitProgress {
        phase,
        percent,
        completed,
        total,
    })
}
#[derive(Default)]
pub(crate) struct ProgressDecoder {
    line: Vec<u8>,
    overflow: bool,
    previous: Option<GitProgress>,
}
impl ProgressDecoder {
    pub(crate) fn feed(&mut self, bytes: &[u8], mut emit: impl FnMut(GitProgress)) {
        for byte in bytes {
            if *byte == b'\r' || *byte == b'\n' {
                if !self.overflow {
                    if let Some(progress) = parse(&self.line) {
                        if self.previous != Some(progress) {
                            self.previous = Some(progress);
                            emit(progress);
                        }
                    }
                }
                self.line.clear();
                self.overflow = false;
            } else if self.line.len() < 1024 && !self.overflow {
                self.line.push(*byte);
            } else {
                self.line.clear();
                self.overflow = true;
            }
        }
    }
    pub(crate) fn finish(&mut self, emit: impl FnMut(GitProgress)) {
        self.feed(b"\n", emit);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_records_and_crlf_do_not_duplicate_events() {
        let mut decoder = ProgressDecoder::default();
        let mut seen = vec![];
        for chunk in b"remote: Counting objects:  50% (2/4)\r\nremote: Counting objects:  50% (2/4)\rReceiving objects: 100% (4/4), done.".chunks(3) { decoder.feed(chunk, |p| seen.push(p)); }
        decoder.finish(|p| seen.push(p));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].phase, ProgressPhase::Counting);
        assert_eq!(seen[0].percent, 50);
        assert_eq!(seen[1].completed, 4);
    }
    #[test]
    fn malformed_secret_and_overflow_records_are_not_exposed() {
        let mut decoder = ProgressDecoder::default();
        let mut seen = vec![];
        decoder.feed(b"fatal: https://user:secret@host/repo\nReceiving objects: 200% (1/2)\nReceiving objects: 50% (3/2)\nResolving deltas: 50% (0/0)\nReceiving objects: 50% (x/2)\n", |p| seen.push(p));
        decoder.feed(&vec![b'x'; 5000], |p| seen.push(p));
        decoder.feed(b"Receiving objects: 50% (1/2)\n", |p| seen.push(p));
        assert!(seen.is_empty());
        decoder.feed(
            b"Receiving objects: 50% (1/2), https://secret@host\n",
            |p| seen.push(p),
        );
        assert_eq!(
            seen,
            vec![GitProgress {
                phase: ProgressPhase::Receiving,
                percent: 50,
                completed: 1,
                total: 2
            }]
        );
    }
}
