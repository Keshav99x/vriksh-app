//! Finds what looks like a password or a key, so that it is not shown, kept or written down. This is a guess from names,
//! known beginnings and how random a word looks. It cannot find all of them.

use std::ops::Range;

/// What stands in place of a value that was hidden begins like this.
pub const HIDDEN: &str = "[hidden: ";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// Commands, files and their output, where a commit or a checksum is normal.
    Work,
    /// What was typed into a web page.
    Typed,
    /// A line for the memory. Rather one too many than one too few.
    Note,
}

/// The same text without what looks like a secret. What was hidden stays hidden when it is read again.
pub fn hide(text: &str) -> String {
    without(text, Look::Work)
}

/// The same for what an agent typed into a page, where a random word is more likely to be a key.
pub fn hide_typed(text: &str) -> String {
    without(text, Look::Typed)
}

/// The step of the tool that types into a page. In older chats it has the other name.
pub const TYPES: &str = "Type into the page";

pub fn types(title: &str) -> bool {
    [TYPES, "browser_type"].iter().any(|name| title.contains(name))
}

/// A step without what looks like a password or a key.
pub fn covered(step: &str) -> String {
    if step.lines().next().is_some_and(types) { hide_typed(step) } else { hide(step) }
}

/// Whether a line for the memory seems to hold a password or a key.
pub fn holds_one(line: &str) -> bool {
    !found(line, Look::Note).is_empty()
}

fn without(text: &str, look: Look) -> String {
    let mut places = found(text, look);
    places.sort_by_key(|place| (place.start, std::cmp::Reverse(place.end)));
    let (mut said, mut done) = (String::with_capacity(text.len()), 0);
    let mut places = places.into_iter().peekable();
    while let Some(mut place) = places.next() {
        while let Some(next) = places.next_if(|next| next.start <= place.end) {
            place.end = place.end.max(next.end);
        }
        said.push_str(&text[done..place.start]);
        said.push_str(&format!("{HIDDEN}{} characters]", text[place.clone()].chars().count()));
        done = place.end;
    }
    said.push_str(&text[done..]);
    said
}

const KEY_HEAD: &str = "-----BEGIN ";
/// How known keys begin, and how many characters come after that at least.
const SHAPES: [(&str, usize); 18] = [
    ("sk-", 20), ("sk_live_", 12), ("sk_test_", 12), ("rk_live_", 12), ("whsec_", 16), ("ghp_", 20), ("gho_", 20), ("ghs_", 20), ("ghu_", 20), ("github_pat_", 20),
    ("glpat-", 16), ("xoxb-", 16), ("xoxp-", 16), ("AIza", 20), ("AKIA", 16), ("hf_", 20), ("xai-", 20), ("eyJ", 24),
];

/// Whether a text holds something that has the shape of a known key. Names such as "password" are normal in code and do not count.
pub fn surely_holds_one(text: &str) -> bool {
    !shaped(text).is_empty()
}

fn shaped(text: &str) -> Vec<Range<usize>> {
    let mut places = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(KEY_HEAD).map(|at| from + at) {
        let line = at + text[at..].find('\n').unwrap_or(text.len() - at);
        from = at + KEY_HEAD.len();
        if text[at..line].contains("PRIVATE KEY") {
            let end = text[from..].find("-----END ").map_or(text.len(), |end| from + end);
            places.push(at..end);
            from = end;
        }
    }
    for (mark, least) in SHAPES {
        for (at, _) in text.match_indices(mark) {
            let end = at + mark.len() + run(&text[at + mark.len()..], "-_.");
            if !text[..at].ends_with(|c: char| c.is_alphanumeric()) && end - at - mark.len() >= least && text[at..end].contains(|c: char| c.is_ascii_digit() || c.is_ascii_uppercase()) {
                places.push(at..text[..end].trim_end_matches('.').len());
            }
        }
    }
    places
}

fn found(text: &str, look: Look) -> Vec<Range<usize>> {
    let mut places = shaped(text);
    // A long number in a text that speaks of checksums is one.
    let sums = ["sha", "hash", "checksum", "digest", "md5", "commit"].iter().any(|word| text.contains(word));
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        named(line, look, start, &mut places);
        random(line, look, sums, start, &mut places);
        start += line.len();
    }
    places
}

/// How many bytes from here on could be one word of a key.
fn run(text: &str, also: &str) -> usize {
    text.find(|c: char| !c.is_ascii_alphanumeric() && !also.contains(c)).unwrap_or(text.len())
}

const NAMES: [&str; 22] = [
    "password", "passwort", "passwd", "passcode", "passphrase", "pwd", "token", "secret", "secret_key", "secretkey", "secret key", "api key", "api-key", "api_key",
    "apikey", "access_key", "accesskey", "private_key", "signing_key", "encryption_key", "credential", "authorization",
];

/// Values that stand behind the name of a secret.
fn named(line: &str, look: Look, start: usize, places: &mut Vec<Range<usize>>) {
    let low = line.to_ascii_lowercase();
    let pin = (look == Look::Note).then_some("pin");
    for name in NAMES.into_iter().chain(pin) {
        for (at, _) in low.match_indices(name) {
            let before = &low[..at];
            if before.ends_with(|c: char| c.is_alphanumeric()) && (name == "pin" || name == "pwd") {
                continue;
            }
            let flag = before.rsplit(|c: char| c.is_whitespace()).next().is_some_and(|word| word.starts_with("--"));
            let mut rest = &line[at + name.len()..];
            if look == Look::Note {
                rest = rest.strip_prefix('s').unwrap_or(rest);
            }
            let after = rest.trim_start_matches(['"', '\'', '\\', ']']).trim_start();
            let (sign, value) = if let Some(value) = after.strip_prefix(":=").or(after.strip_prefix("=>")) {
                ('=', value)
            } else if let Some(value) = after.strip_prefix('=').filter(|v| !v.starts_with('=')) {
                ('=', value)
            } else if let Some(value) = after.strip_prefix(':').filter(|v| !v.starts_with(':')) {
                (':', value)
            } else if let Some(value) = rest.trim_start().strip_prefix("is ").filter(|_| rest.starts_with(' ')) {
                ('i', value)
            } else if flag && rest.starts_with(' ') {
                ('-', rest)
            } else {
                continue;
            };
            let tight = !value.starts_with(' ');
            let mut value = value.trim_start();
            let mut carried = false;
            for kind in ["bearer ", "basic "] {
                if value.get(..kind.len()).is_some_and(|word| word.eq_ignore_ascii_case(kind)) {
                    (value, carried) = (value[kind.len()..].trim_start(), true);
                }
            }
            let bare = value.trim_start_matches('\\');
            let quote = bare.chars().next().filter(|c| "\"'`".contains(*c));
            let value = if quote.is_some() { &bare[1..] } else { value };
            let end = match quote {
                Some(quote) => value.find([quote, '\\', '\n']).unwrap_or(value.len()),
                None => value.find(|c: char| c.is_whitespace() || "\"'`,;&|<>)}".contains(c)).unwrap_or(value.len()),
            };
            let word = if quote.is_some() { &value[..end] } else { value[..end].trim_end_matches('.') };
            let last = value[end..].trim_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation()).is_empty() || value[end..].starts_with([',', ';']);
            let digits = !word.contains(|c: char| c.is_alphabetic());
            let whole = value[end..].trim_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation()).is_empty();
            let odd = word.contains(|c: char| c.is_ascii_digit()) || word.char_indices().any(|(at, c)| at > 0 && c.is_uppercase()) && word.contains(|c: char| c.is_lowercase());
            let secret = !stands_in(word, name) && match (look, sign) {
                // "The token is invalid" and "it is 24 hours old" say nothing secret.
                (_, 'i') => odd && !(digits && matches!(name, "token" | "secret")),
                (Look::Note, ':') => odd || last || quote.is_some(),
                (Look::Note, _) => true,
                _ if carried => true,
                _ if word.len() < 4 => false,
                _ if digits => name.starts_with("pass") || name == "pwd",
                // In a program, a bare word is another name and not the value.
                _ => quote.is_some() || odd && !is_code(word) || tight && sign == '=' && !is_code(word) || sign == '-' || (sign == ':' && whole && word.len() > 5 && !is_code(word)),
            };
            if secret {
                let from = start + (word.as_ptr() as usize - line.as_ptr() as usize);
                places.push(from..from + word.len());
            }
        }
    }
}

/// Words that say that something is not there, or what goes there.
fn stands_in(word: &str, name: &str) -> bool {
    const WORDS: [&str; 47] = [
        "set", "unset", "missing", "invalid", "valid", "expired", "wrong", "correct", "incorrect", "required", "optional", "none", "null", "nil", "true", "false", "undefined", "empty", "hidden",
        "unknown", "stored", "needed", "ready", "new", "old", "ok", "string", "str", "bool", "boolean", "number", "any", "bytes", "text", "only", "never", "not", "no", "yes", "the", "a", "an", "in", "example", "changeme", "token", "key",
    ];
    let low = word.to_lowercase();
    let low = low.trim_matches(|c: char| c.is_ascii_punctuation() && c != '$' && c != '%' && c != '<' && c != '{' && c != '[');
    low.is_empty()
        || WORDS.contains(&low)
        || low == name
        || word.starts_with("[hidden")
        || word.starts_with(['$', '%', '<', '{', '(', '&'])
        || ["your", "my_", "process.env", "env.", "os.", "import.meta", "secrets."].iter().any(|start| low.starts_with(start))
        || low.chars().all(|c| "*x•.…-_".contains(c))
}

/// Whether it reads like a part of a program: `form.password`, `read(file)`.
fn is_code(word: &str) -> bool {
    word.contains(['(', '[', '{']) || word.contains("::") || word.contains("->") || {
        let mut parts = word.split('.');
        let name = |part: &str| part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        word.contains('.') && parts.all(name)
    }
}

/// Long words that nobody would think of.
fn random(line: &str, look: Look, sums: bool, start: usize, places: &mut Vec<Range<usize>>) {
    let mut at = 0;
    for piece in line.split_inclusive(|c: char| c.is_whitespace() || "\"'`,;()<>[]{}".contains(c)) {
        let from = at;
        at += piece.len();
        // Addresses are full of such words, and it must stay possible to read them.
        if piece.contains("://") {
            continue;
        }
        let mut rest = piece;
        while let Some(skip) = rest.find(|c: char| c.is_ascii_alphanumeric()) {
            rest = &rest[skip..];
            let word = &rest[..run(rest, "+/_-=")];
            // The name in front of a value stays.
            let name = word.trim_end_matches('=').rfind('=').map_or(0, |at| at + 1);
            let begin = start + from + (piece.len() - rest.len()) + name;
            rest = &rest[word.len()..];
            let word = &word[name..];
            // Codes of files in lists of packages begin with what they are.
            if !(word.starts_with("sha") && word.contains('-')) && word.split('/').any(|part| is_random(part, look, sums)) {
                places.push(begin..begin + word.len());
            }
        }
    }
}

fn is_random(word: &str, look: Look, sums: bool) -> bool {
    let word = word.trim_end_matches('=');
    let count = |word: &str, test: fn(&u8) -> bool| word.bytes().filter(test).count();
    let (digits, letters) = (count(word, u8::is_ascii_digit), count(word, u8::is_ascii_alphabetic));
    if word.bytes().all(|b| b.is_ascii_hexdigit()) {
        let long = match look {
            Look::Work => !sums && matches!(word.len(), 48 | 64 | 96 | 128),
            Look::Typed | Look::Note => word.len() >= 24,
        };
        return long && digits >= 4 && letters >= 4;
    }
    let least = if look == Look::Typed { 16 } else { 24 };
    if word.len() < least || digits < 3 {
        return false;
    }
    // A name of several words has short parts, or parts without numbers.
    word.split(['-', '_']).any(|part| {
        let changes = part.as_bytes().windows(2).filter(|two| two[0].is_ascii_digit() != two[1].is_ascii_digit()).count();
        let mixed = count(part, u8::is_ascii_uppercase) >= 3 && count(part, u8::is_ascii_lowercase) >= 3;
        part.len() >= least.min(16) && count(part, u8::is_ascii_digit) >= 2 && changes >= 5 && (mixed || look != Look::Work)
    })
}
