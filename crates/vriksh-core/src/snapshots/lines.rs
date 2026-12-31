//! What came and went in a text.

use similar::{ChangeTag, TextDiff};
use std::time::Duration;

/// A longer text is only counted as changed.
const LONGEST: usize = 1 << 20;
const PATIENCE: Duration = Duration::from_millis(400);
/// Unchanged lines around each change.
const AROUND: usize = 2;
/// More lines than this are only counted, and a longer line is cut.
const MOST: usize = 200;
const WIDEST: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Same,
    Added,
    Removed,
    /// Lines that did not change are left out here.
    Gap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub sign: Sign,
    pub text: String,
    pub before: Option<usize>,
    pub after: Option<usize>,
}

/// `None` if it is no text, or a very long one.
fn text(bytes: &[u8]) -> Option<String> {
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].as_chunks::<2>().0.iter().map(|two| of([two[0], two[1]])).collect::<Vec<_>>());
    match bytes {
        _ if bytes.len() > LONGEST => None,
        [0xff, 0xfe, ..] => Some(wide(u16::from_le_bytes)),
        [0xfe, 0xff, ..] => Some(wide(u16::from_be_bytes)),
        _ if bytes.contains(&0) => None,
        _ => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn compare<R>(before: &[u8], after: &[u8], look: impl FnOnce(&TextDiff<'_, '_, str>) -> R) -> Option<R> {
    let (before, after) = (text(before)?, text(after)?);
    Some(look(&TextDiff::configure().timeout(PATIENCE).diff_lines(before.as_str(), after.as_str())))
}

/// How many lines came, and how many went.
pub(crate) fn count(before: &[u8], after: &[u8]) -> Option<(usize, usize)> {
    compare(before, after, |diff| {
        diff.ops().iter().filter(|op| op.tag() != similar::DiffTag::Equal).fold((0, 0), |(added, removed), op| (added + op.new_range().len(), removed + op.old_range().len()))
    })
}

/// The changed lines with a few around them, and how many more there are.
pub(crate) fn lines(before: &[u8], after: &[u8]) -> Option<(Vec<Line>, usize)> {
    compare(before, after, |diff| {
        let (mut all, mut more) = (Vec::new(), 0);
        for (n, group) in diff.grouped_ops(AROUND).iter().enumerate() {
            if n > 0 && all.len() < MOST {
                all.push(Line { sign: Sign::Gap, text: String::new(), before: None, after: None });
            }
            for change in group.iter().flat_map(|op| diff.iter_changes(op)) {
                if all.len() >= MOST {
                    more += 1;
                    continue;
                }
                let sign = match change.tag() {
                    ChangeTag::Equal => Sign::Same,
                    ChangeTag::Insert => Sign::Added,
                    ChangeTag::Delete => Sign::Removed,
                };
                let line = change.value().trim_end_matches(['\n', '\r']).replace('\t', "    ");
                let text = line.char_indices().nth(WIDEST).map_or(line.clone(), |(cut, _)| format!("{}\u{2026}", &line[..cut]));
                all.push(Line { sign, text, before: change.old_index().map(|n| n + 1), after: change.new_index().map(|n| n + 1) });
            }
        }
        (all, more)
    })
}
