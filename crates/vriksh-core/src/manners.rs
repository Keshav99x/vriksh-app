//! How every agent works and answers, whichever one is chosen, when the user wants the short working style.

/// The skill Ponytail by DietrichGebert at its level "full", from commit c018488 of github.com/DietrichGebert/ponytail.
/// Left out are its other levels, because an agent of Vriksh cannot switch them. The license is in `THIRD-PARTY.md`.
const PONYTAIL: &str = include_str!("ponytail.md");

/// Goes before it. An answer is kept short, but never what the user has to know.
const SHORT: &str = "\
Answer in as few plain words as the matter allows: the result first, no filler, no repeating of the question. Never leave \
out a failure, a risk or something you did not check, and explain fully when the user asks for it.\n\
When your answer has five or more long paragraphs (about 50 words each, a list or table counts as one), end what the user \
reads with one line that sums it up: `In short: ...`\n\n";

/// How to answer. Without the style an agent does it in its own way, and nothing is said about it.
pub fn short(on: bool) -> &'static str {
    if on { SHORT } else { "" }
}

/// How to change things.
pub fn small(on: bool) -> &'static str {
    if on { PONYTAIL } else { "" }
}

const SUM: &str = "In short:";

/// What a reply came to: its own line for that, or how it ends.
pub fn end_of(reply: &str) -> String {
    const MOST: usize = 500;
    let reply = reply.trim();
    let sum = |line: &&str| line.trim_start_matches(['*', '_', '>', ' ']).starts_with(SUM);
    if let Some(line) = reply.lines().rev().find(sum) {
        return line.trim().to_owned();
    }
    if reply.len() <= MOST {
        return reply.to_owned();
    }
    let end = &reply[reply.ceil_char_boundary(reply.len() - MOST)..];
    // It begins where a line or at least a word does.
    let from = end.find('\n').filter(|at| *at < MOST / 2).or_else(|| end.find(' ')).unwrap_or(0);
    format!("[\u{2026}] {}", end[from..].trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_told_by_its_sum_or_by_its_end() {
        assert_eq!(end_of("Long text.\n\n**In short:** it works.\n"), "**In short:** it works.");
        assert_eq!(end_of("Done."), "Done.");
        let end = end_of(&format!("{}\nThe l\u{e4}st line.", "w\u{f6}rds ".repeat(300)));
        assert!(end.starts_with("[\u{2026}] w\u{f6}rds") && end.ends_with("\nThe l\u{e4}st line.") && end.len() < 520, "{end}");
    }
}
