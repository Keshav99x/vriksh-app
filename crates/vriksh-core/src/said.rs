//! What a command says, while it runs and when it is over, made ready to be read: without the signs that are for a terminal,
//! without what looks like a secret, and only its end.

use crate::secrets::hide;

/// The most that is shown and kept of it, in bytes. The end says the most, as a rule.
pub const MOST: usize = 3000;
/// So much of a running command is remembered. A secret that spans two pieces of it is still seen as one.
const RAW: usize = 48 * 1024;

/// What one command has said so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    raw: String,
    text: String,
    news: bool,
}

impl Said {
    /// What was made ready before.
    pub fn kept(text: String) -> Self {
        Self { text, ..Self::default() }
    }

    pub fn add(&mut self, more: &str) {
        self.raw.push_str(more);
        // Not with every piece, because a command can say thousands of them in a second.
        if self.raw.len() > 2 * RAW {
            self.raw = end_of(&self.raw, RAW).to_owned();
        }
        self.news = true;
    }

    /// For an agent that tells all of it each time.
    pub fn set(&mut self, all: &str) {
        self.raw.clear();
        self.add(all);
    }

    /// Makes it ready while the command goes on. The last line waits until it is whole: half of a key does not look like one.
    pub fn refresh(&mut self) {
        if std::mem::take(&mut self.news) {
            let whole = self.raw.rfind(['\n', '\r']).map_or(0, |at| at + 1);
            self.text = readable(&self.raw[..whole]);
        }
    }

    /// The command is over, so nothing waits any more.
    pub fn end(&mut self) {
        if !self.raw.is_empty() {
            self.text = readable(&std::mem::take(&mut self.raw));
        }
        self.news = false;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The last lines of it.
    pub fn last(&self, lines: usize) -> &str {
        let from = self.text.rmatch_indices('\n').nth(lines.saturating_sub(1)).map_or(0, |(at, _)| at + 1);
        &self.text[from..]
    }
}

/// The end of a text that begins with a whole line, or with a whole word when there is only one line.
fn end_of(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let from = text.ceil_char_boundary(text.len() - most);
    let end = &text[from..];
    let line = end.find('\n').filter(|at| at + 1 < end.len());
    let at = line.or_else(|| end.find(char::is_whitespace));
    at.map_or("", |at| &end[at + 1..])
}

/// All that a command said, ready to be read.
pub fn readable(said: &str) -> String {
    let mut said = end_of(said, RAW);
    // The beginning of a private key was cut off, and what is left of it does not look like one.
    if let Some(at) = said.find("-----END ").filter(|at| !said[..*at].contains("-----BEGIN ")) {
        said = said[at..].split_once('\n').map_or("", |(_, rest)| rest);
    }
    let hidden = hide(&plain(said));
    let hidden = hidden.trim_matches('\n').trim_end();
    // A long line keeps its end, and what is hidden in it is hidden already.
    let from = hidden.ceil_char_boundary(hidden.len().saturating_sub(MOST));
    let end = &hidden[from..];
    let line = if from == 0 { None } else { end.find('\n').filter(|at| *at < MOST / 4) };
    line.map_or(end, |at| &end[at + 1..]).to_owned()
}

/// Without colours and other signs for a terminal. A line that is written again and again, such as a progress bar, is there once.
fn plain(said: &str) -> String {
    let mut out = String::with_capacity(said.len());
    let mut chars = said.chars().peekable();
    let mut again = false;
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                // A title or a link, which ends with a bell or with another escape and a backslash.
                Some(']') => while let Some(c) = chars.next() {
                    if c == '\u{7}' || c == '\u{1b}' && chars.next_if_eq(&'\\').is_some() {
                        break;
                    }
                },
                _ => {}
            },
            '\r' => again = true,
            '\n' => {
                again = false;
                out.push('\n');
            }
            '\u{8}' => if !out.ends_with('\n') {
                out.pop();
            },
            c if c.is_control() && c != '\t' => {}
            c => {
                if std::mem::take(&mut again) {
                    out.truncate(out.rfind('\n').map_or(0, |at| at + 1));
                }
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_for_a_terminal_are_left_out() {
        for (given, shown) in [
            ("\u{1b}[1;32m  Compiling\u{1b}[0m vriksh\r\nok", "  Compiling vriksh\nok"),
            ("10%\r50%\r100%\r\ndone\n", "100%\ndone"),
            ("\u{1b}]0;a title\u{7}one\u{1b}]8;;https://a.b\u{1b}\\two", "onetwo"),
            ("ab\u{8}c\u{7}", "ac"),
            ("cut \u{1b}[", "cut"),
        ] {
            assert_eq!(readable(given), shown);
        }
    }

    #[test]
    fn a_secret_is_never_shown_while_it_arrives() {
        let key = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
        let mut said = Said::default();
        for piece in ["token is ", &key[..12], &key[12..], "\nnext"] {
            said.add(piece);
            said.refresh();
            assert!(!said.text().contains("ghp_"), "{}", said.text());
        }
        assert!(said.text().contains("[hidden: ") && !said.text().contains("next"));
        said.end();
        assert!(said.text().ends_with("next") && !said.text().contains("ghp_"));
        // A key whose beginning was cut off long ago.
        let long = format!("-----BEGIN RSA PRIVATE KEY-----\n{}-----END RSA PRIVATE KEY-----\nfine", "abcdEFGH\n".repeat(10_000));
        assert_eq!(readable(&long), "fine");
    }

    #[test]
    fn a_very_long_output_stays_small_and_ends_with_its_end() {
        let mut said = Said::default();
        for n in 0..200_000 {
            said.add(&format!("line {n}\n"));
        }
        assert!(said.raw.len() <= 2 * RAW + 20);
        said.refresh();
        assert!(said.text().ends_with("line 199999") && said.text().len() <= MOST && said.text().starts_with("line "));
        assert_eq!(said.last(2), "line 199998\nline 199999");
        assert_eq!(Said::kept("one".into()).last(5), "one");
        // One line without an end.
        let one = "x".repeat(200_000);
        assert_eq!(readable(&one), "");
        assert!(readable(&format!("{one} end")).ends_with("end"));
    }
}
