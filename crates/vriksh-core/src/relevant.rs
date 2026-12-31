//! Which parts of what was said and written before go with a new message. Fixed rules choose, no model is asked.

use std::collections::{HashMap, HashSet};

/// One part that may be handed over.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Where it is from, for the agent to read.
    pub place: String,
    pub text: String,
    /// More than 1 for what the user wrote, less for what was replaced.
    pub weight: f64,
}

/// About this long is one part of a long text, in bytes.
const LONG: usize = 900;

/// Words that say nothing about what a message is about.
const EMPTY: &str = " the and for you your are was were this that these those with from have has had not but can could would should will shall \
    our out all any its it's into about what when where which who why how then than them they there their here also just like \
    please let lets let's talk make made does did done doing get got give want need now new use used using one some more \
    continue carry going next yes okay sure thanks thank fix improve start proceed ahead work works working thing things ";

/// A word without its ending, so that "deploy" also finds "deployed" and "exports". It need not be a real word.
fn stem(word: &str) -> &str {
    if word.len() <= 3 || !word.is_ascii() {
        return word;
    }
    let word = word.trim_end_matches('s');
    let cut = ["ment", "ing", "ed"].iter().find_map(|end| word.strip_suffix(end).filter(|rest| rest.len() > 3));
    let short = cut.unwrap_or(word).trim_end_matches('e');
    let bytes = short.as_bytes();
    // "stopped" is "stop".
    let double = cut.is_some() && bytes.len() > 3 && bytes[bytes.len() - 1] == bytes[bytes.len() - 2] && !matches!(bytes[bytes.len() - 1], b'l' | b's' | b'z');
    if double { &short[..short.len() - 1] } else { short }
}

/// Whether a line says that something is not to be. The words for that say nothing about what it is about.
fn denies(line: &str) -> bool {
    line.to_lowercase().replace('\u{2019}', "'").split(|c: char| !(c.is_alphanumeric() || c == '\'')).any(|word| matches!(word, "not" | "no" | "never" | "without" | "none" | "cannot") || word.ends_with("n't"))
}

/// How a new line stands to one that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Likeness {
    Other,
    /// Nearly the same words, but not the same: the new one says it otherwise, or now says something else.
    Near,
    Same,
}

pub fn likeness(new: &str, old: &str) -> Likeness {
    let (a, b): (HashSet<String>, HashSet<String>) = (words(new).into_iter().collect(), words(old).into_iter().collect());
    let share = |line: &HashSet<String>| a.intersection(&b).count() as f64 / line.len().max(1) as f64;
    if share(&a) < 0.8 || share(&b) < 0.8 {
        Likeness::Other
    } else if a == b && denies(new) == denies(old) {
        Likeness::Same
    } else {
        Likeness::Near
    }
}

/// The words that count, in small letters and without the ending of a plural or a verb. The name of a file stays whole.
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    let mut all = Vec::new();
    for word in text.split(|c: char| !(c.is_alphanumeric() || "._-/\\#'".contains(c))) {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '#');
        let inside: Vec<&str> = word.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        if inside.len() > 1 {
            all.push(word.to_owned());
        }
        for part in inside {
            if (part.chars().count() > 2 || part.chars().all(|c| c.is_ascii_digit())) && !EMPTY.contains(&format!(" {part} ")) {
                all.push(stem(part).to_owned());
            }
        }
    }
    all
}

/// Whether a message says too little to look for anything, such as "continue".
pub fn is_vague(text: &str) -> bool {
    words(text).iter().collect::<HashSet<_>>().len() < 2
}

/// How much of a line stands in a text, from 0 to 1: the share of its words that say something.
pub fn alike(line: &str, text: &str) -> f64 {
    let line: HashSet<String> = words(line).into_iter().collect();
    let text: HashSet<String> = words(text).into_iter().collect();
    if line.is_empty() { 0.0 } else { line.intersection(&text).count() as f64 / line.len() as f64 }
}

/// How well a skill fits a message, or nothing if it may not. One wrong hint costs more trust than ten right ones earn, so
/// a word of its name has to be there, and one more of what it is for.
pub fn fits(name: &str, about: &str, message: &str) -> Option<usize> {
    let set = |text: &str| words(text).into_iter().collect::<HashSet<_>>();
    let (name, asked) = (set(&name.replace('-', " ")), set(message));
    let all: HashSet<String> = set(about).union(&name).cloned().collect();
    let shared = all.intersection(&asked).count();
    (shared > 1 && name.intersection(&asked).next().is_some()).then_some(shared)
}

/// How many sentences and lines of a text are over. A dot inside a word, as in `sales.rs` or `2.5`, ends nothing.
pub fn sentences_over(text: &str) -> usize {
    let over = |(at, c): (usize, char)| match c {
        '\n' | '。' | '！' | '？' | '।' => true,
        '.' | '!' | '?' | '…' => text[at + c.len_utf8()..].trim_start_matches([')', ']', '"', '\'', '”', '’', '»', '*', '_', '`']).chars().next().is_none_or(char::is_whitespace),
        _ => false,
    };
    text.char_indices().filter(|c| over(*c)).count()
}

/// Cuts a long text where a heading begins, and at the end of a line where there is none. Each part says under which heading it stood.
pub fn split(text: &str) -> Vec<String> {
    let (mut parts, mut now, mut heading): (Vec<String>, String, String) = Default::default();
    let mut code = false;
    let mut close = |now: &mut String| {
        if !now.trim().is_empty() {
            parts.push(now.trim().to_owned());
        }
        now.clear();
    };
    for line in text.lines() {
        let fence = line.trim_start().starts_with("```");
        code ^= fence;
        let title = !code && line.starts_with('#') && line.trim_start_matches('#').starts_with(' ');
        if title || (now.len() + line.len() > if code || fence { 2 * LONG } else { LONG } && !now.is_empty()) {
            close(&mut now);
            if title {
                heading = line.to_owned();
            } else if !heading.is_empty() {
                now = format!("{heading} (more)\n");
            }
        }
        now.push_str(line);
        now.push('\n');
    }
    close(&mut now);
    parts
}

pub(crate) fn terms(text: &str) -> HashSet<String> {
    search_words(text).into_iter().collect()
}

fn search_words(text: &str) -> Vec<String> {
    let mut terms = words(text);
    for word in &mut terms {
        *word = match word.as_str() {
            "scrollbar" => "scroll",
            "colour" => "color",
            "behaviour" => "behavior",
            "hotkey" => "shortcut",
            _ => continue,
        }.to_owned();
    }
    terms
}

/// A short follow-up can borrow a second match from the previous request.
pub fn pick_sure(pieces: &[Piece], message: &str, previous: &str, most: usize) -> Vec<usize> {
    let asked = terms(message);
    if asked.is_empty() { return Vec::new() }
    let recent: HashSet<_> = search_words(&previous[..previous.floor_char_boundary(1200)]).into_iter().take(64).collect();
    let mut places = Vec::new();
    let mut some = Vec::new();
    let single = asked.len() == 1 && asked.iter().any(|word| word.len() >= 5 && !word.contains(['.', '/', '\\']));
    for (at, piece) in pieces.iter().enumerate() {
        let words = search_words(&piece.text);
        let mut matches = words.iter().filter(|word| asked.contains(*word) && !word.chars().all(|c| c.is_ascii_digit()));
        let Some(first) = matches.next() else { continue };
        let follows = asked.len() <= 3 && words.iter().any(|w| !asked.contains(w) && recent.contains(w));
        if !single && !follows && !first.contains(['.', '/', '\\']) && !matches.any(|w| w != first) { continue }
        let mut piece = piece.clone();
        if follows { piece.weight *= 1.5 }
        places.push(at);
        some.push(piece);
        if single && some.len() > 3 { return Vec::new() }
    }
    pick(&some, message, most).into_iter().map(|at| places[at]).collect()
}

/// The places of the parts that fit the message best, in the order in which they stand. Together they are not longer than `most`.
pub fn pick(pieces: &[Piece], message: &str, most: usize) -> Vec<usize> {
    let asked = terms(message);
    let found: Vec<HashMap<String, usize>> = pieces.iter().map(|piece| {
        let mut count = HashMap::new();
        for word in search_words(&piece.text).into_iter().filter(|word| asked.contains(word)) {
            *count.entry(word).or_default() += 1;
        }
        count
    }).collect();
    let all = pieces.len() as f64;
    // A word that stands nearly everywhere tells nothing apart, and a number alone tells little.
    let number = |word: &String| if word.chars().all(|c| c.is_ascii_digit()) { 0.4 } else { 1.0 };
    let rare = |word: &String| number(word) * (1.0 + all / found.iter().filter(|f| f.contains_key(word)).count().max(1) as f64).ln();
    let worth: HashMap<&String, f64> = asked.iter().map(|word| (word, rare(word))).collect();
    let mut scored: Vec<(f64, usize)> = found.iter().enumerate().filter(|(_, f)| !f.is_empty()).map(|(at, f)| {
        let sum: f64 = f.iter().map(|(word, times)| worth[word] * (1.0 + (*times as f64).ln().min(1.0) / 2.0)).sum();
        let share = f.len() as f64 / asked.len() as f64;
        // Being new only decides between equals.
        (sum * (0.5 + share) * pieces[at].weight * (1.0 + 0.1 * at as f64 / all), at)
    }).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = scored.first().map_or(0.0, |best| (best.0 * 0.35).max(0.8));
    let (mut chosen, mut size, mut known) = (Vec::new(), 0, HashSet::new());
    for (score, at) in scored {
        let piece = &pieces[at];
        let long = piece.text.len() + piece.place.len() + 4;
        if score < least || size + long > most || !known.insert(piece.text.trim()) {
            continue;
        }
        size += long;
        chosen.push(at);
    }
    chosen.sort_unstable();
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(text: &str) -> Piece {
        Piece { place: "#1".into(), text: text.into(), weight: 1.0 }
    }

    #[test]
    fn a_skill_is_only_named_when_it_surely_fits() {
        let pdf = ("pdf-forms", "Fills in forms in PDF files. Use it when the user asks to complete a form.");
        assert!(fits(pdf.0, pdf.1, "Please fill in the form in application.pdf").is_some());
        assert!(fits(pdf.0, pdf.1, "Rename these files").is_none());
        assert!(fits(pdf.0, pdf.1, "What is a pdf?").is_none());
        assert!(fits("small-reports", "Writes short reports", "Make the small button blue").is_none());
    }

    #[test]
    fn a_sentence_is_over_at_its_end_and_not_inside_a_word() {
        for (text, over) in [("", 0), ("Write a report", 0), ("Write a report.", 1), ("Look at sales.rs and 2.5", 0), ("Really?! (Yes.) Go", 2), ("One\nTwo", 1), ("Wait...", 1), ("रिपोर्ट लिखो।", 1)] {
            assert_eq!(sentences_over(text), over, "{text}");
        }
    }

    #[test]
    fn the_parts_that_a_message_is_about_come_and_the_others_do_not() {
        let answer = "# Checklist\nThe agent must know the goal.\n\n### Layer 1\nAlways sent.\n\n### Layer 2\nSent by relevance.\n\n### Layer 3\nThe whole history.\n\n# Marketing\nPost a video on YouTube and X in 3 weeks.";
        let pieces: Vec<Piece> = split(answer).iter().map(|text| piece(text)).collect();
        let said: Vec<&str> = pick(&pieces, "Say more about Layer 1, 2 and 3. How would each of them be built?", 3500).iter().map(|at| pieces[*at].text.as_str()).collect();
        assert_eq!(said, ["### Layer 1\nAlways sent.", "### Layer 2\nSent by relevance.", "### Layer 3\nThe whole history."]);
        assert!(pick(&pieces, "What is the weather", 3500).is_empty() && pick(&pieces, "", 3500).is_empty() && pick(&[], "Layer", 9).is_empty());
    }

    #[test]
    fn a_rare_name_beats_common_words_and_the_room_is_kept() {
        let mut pieces: Vec<Piece> = (0..30).map(|n| piece(&format!("The page number {n} has a button"))).collect();
        pieces.push(piece("handover.rs cuts the page"));
        assert_eq!(pick(&pieces, "why does handover.rs cut the page", 60), [30]);
        assert!(pick(&pieces, "page button", 200).iter().map(|at| pieces[*at].text.len()).sum::<usize>() <= 200);
        assert!(is_vague("continue") && is_vague("yes go ahead") && !is_vague("make the timer red"));
    }

    #[test]
    fn a_word_is_found_in_its_other_forms() {
        for (one, other) in [("deploy", "deployed"), ("exports", "exporting"), ("stopped", "stop"), ("change", "changing"), ("install", "installing"), ("theme", "themes"), ("render", "rendering"), ("deployment", "deploys")] {
            assert_eq!(stem(one), stem(other));
        }
        for (one, other) in [("string", "stream"), ("speed", "special"), ("red", "ring"), ("class", "clean")] {
            assert_ne!(stem(one), stem(other));
        }
    }

    #[test]
    fn a_line_that_now_says_something_else_is_not_the_same() {
        assert_eq!(likeness("Use blue for the buttons", "Use blue for the button"), Likeness::Same);
        assert_eq!(likeness("Do not use blue for the buttons", "Use blue for the buttons"), Likeness::Near);
        assert_eq!(likeness("Timer colour in the header of the exam page is blue", "Timer colour in the header of the exam page is red"), Likeness::Near);
        assert_eq!(likeness("Use Rust", "Write tests for the parser"), Likeness::Other);
    }

    /// What goes along with a later message has to be sure to fit.
    #[test]
    fn with_a_later_message_only_what_surely_fits_comes() {
        let mut pieces: Vec<Piece> = (0..30).map(|n| piece(&format!("The page number {n} has a button"))).collect();
        pieces.push(piece("The export is zipped by pack.rs"));
        assert_eq!(pick_sure(&pieces, "why is the zipped export so large?", "", 900), [30]);
        assert!(pick_sure(&pieces, "make the export faster", "", 900).is_empty() && pick_sure(&pieces, "continue", "", 900).is_empty());
        assert_eq!(pick_sure(&pieces, "look at pack.rs", "", 900), [30], "a file is sure");
        assert_eq!(pick_sure(&pieces, "make the export faster", "check pack.rs", 900), [30]);
        pieces.push(piece("Keep the scrollbar narrow"));
        assert_eq!(pick_sure(&pieces, "Improve scrolling", "", 900), [31]);
        assert!(pick_sure(&pieces, "button", "", 900).is_empty());
    }

    #[test]
    fn nothing_is_lost_when_a_text_is_cut() {
        let text = format!("# A\n{}\n```\n# no heading\n```\n## B\nend", "w\u{f6}rd here\n".repeat(400));
        let parts = split(&text);
        assert!(parts.iter().all(|p| p.len() < 2 * LONG) && parts.last().unwrap() == "## B\nend");
        assert_eq!(parts.concat().matches("w\u{f6}rd here").count(), 400);
        assert!(parts.iter().any(|p| p.contains("```\n# no heading\n```")));
    }
}
