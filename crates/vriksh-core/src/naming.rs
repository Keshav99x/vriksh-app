//! The short name of a chat. The agent that answers the first message gives it with the first words of that answer, so
//! there is no request of its own for it: it costs about 40 tokens, once for each chat.

/// Added to the first message of a chat.
pub const ASK: &str = "\n\n[Vriksh: before anything else, also before using a tool, write <chat-name>what this chat is about, in 1 to 3 words</chat-name>. \
    The user does not see that line.]";

const OPEN: &str = "<chat-name>";
const CLOSE: &str = "</chat-name>";
/// Whoever forgets the end of the name must not hide the whole reply.
const MOST: usize = 160;
const LONGEST: usize = 40;

/// Takes the name from the beginning of a reply. There is none before all of it has arrived.
pub fn take(reply: &mut String) -> Option<String> {
    let rest = reply.trim_start().strip_prefix(OPEN)?;
    let (name, rest) = rest.split_once(CLOSE).filter(|(name, _)| name.len() <= MOST)?;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(|c: char| matches!(c, '"' | '\'' | '*' | '`' | '.' | '\u{201c}' | '\u{201d}' | ' '));
    let name = crate::agent::first_line(name, LONGEST);
    *reply = rest.trim_start().to_owned();
    Some(name)
}

/// A light model may write only `<what it is about>`, as all of its first words. That is a name too, and no tag of HTML.
pub fn take_odd(reply: &mut String) -> Option<String> {
    let whole = reply.trim_start();
    let (line, rest) = whole.split_once('\n').unwrap_or((whole, ""));
    let name = line.trim_end().strip_prefix('<')?.strip_suffix('>')?;
    let words = name.split([' ', '-']).filter(|word| !word.is_empty()).count();
    let plain = name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-')) && name.chars().any(char::is_alphabetic);
    if !plain || !(2..=4).contains(&words) || name.chars().count() > LONGEST || rest.contains(&format!("</{name}")) {
        return None;
    }
    let name = name.trim().replace('-', " ");
    *reply = rest.trim_start().to_owned();
    Some(name)
}

/// Whether the reply is only the beginning of a name so far, so there is nothing to show yet.
pub fn arriving(reply: &str) -> bool {
    let reply = reply.trim();
    !reply.is_empty() && (OPEN.starts_with(reply) || reply.starts_with(OPEN) && reply.len() <= MOST && !reply.contains(CLOSE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_taken_from_the_beginning_only() {
        let mut reply = "\n<chat-name> \"Export  button.\" </chat-name>\n\nDone.".to_owned();
        assert_eq!(take(&mut reply).as_deref(), Some("Export button"));
        assert_eq!(reply, "Done.");
        assert_eq!(take(&mut reply), None);
        let mut later = "Write <chat-name>x</chat-name> first.".to_owned();
        assert_eq!(take(&mut later), None);
        assert_eq!(later, "Write <chat-name>x</chat-name> first.");
        let mut long = format!("<chat-name>{}</chat-name>", "w\u{f6}rd ".repeat(20));
        assert!(take(&mut long).unwrap().chars().count() <= LONGEST + 1);
    }

    /// GPT-5.6-Luna wrote `<roses files>` as a message of its own.
    #[test]
    fn a_name_in_the_wrong_form_is_taken_too() {
        for (said, name, rest) in [("<roses files>", "roses files", ""), ("<file-creation>\n\nDone.", "file creation", "Done.")] {
            let mut reply = said.to_owned();
            assert_eq!(take_odd(&mut reply).as_deref(), Some(name));
            assert_eq!(reply, rest);
        }
        for whole in ["<div>", "<b>Hi</b>", "<my-tag>\nx\n</my-tag>", "<a href=\"x y\">", "Hi <roses files>", "<roses files> is it", "<one two three four five>", ""] {
            let mut reply = whole.to_owned();
            assert_eq!(take_odd(&mut reply), None, "{whole}");
            assert_eq!(reply, whole);
        }
    }

    #[test]
    fn a_name_is_hidden_while_it_arrives_but_never_a_whole_reply() {
        for part in ["<", "<chat-", "<chat-name>", "<chat-name>Export", "<chat-name>Export</chat"] {
            assert!(arriving(part), "{part}");
        }
        for reply in ["", "Hi", "<b>", "< 3"] {
            assert!(!arriving(reply), "{reply}");
        }
        assert!(!arriving(&format!("<chat-name>{}", "word ".repeat(60))));
    }
}
