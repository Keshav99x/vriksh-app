//! Reads the text of Word, Excel, PowerPoint, LibreOffice, RTF, notebook and e-book files.
//!
//! Most of them are zip files with XML inside. The others are read in `older.rs`. A file from somewhere else can be damaged, or made to fill the memory, so
//! everything has a limit, and Vriksh reads them only in a process of its own.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;

mod older;

pub const ENDS: [&str; 21] = [
    "docx", "docm", "dotx", "xlsx", "xlsm", "xltx", "pptx", "pptm", "ppsx", "potx", "epub", "doc", "xls", "xlsb", "ppt", "pps", "odt", "ods", "odp", "rtf", "ipynb",
];
/// The most that one part inside may have, and the most text that comes out, in bytes.
const LONGEST_PART: u64 = 200 << 20;
const LONGEST_TEXT: usize = 20 << 20;
/// Beyond it stands nothing that a person wrote.
const MOST_COLUMNS: usize = 1000;

/// A sheet, a slide, a chapter, or all of a Word file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub title: String,
    pub text: String,
}

/// What the parts of such a file are called.
pub fn unit(name: &str) -> &'static str {
    match end(name).as_str() {
        "xlsx" | "xlsm" | "xltx" | "xls" | "xlsb" | "ods" => "sheet",
        "pptx" | "pptm" | "ppsx" | "potx" | "ppt" | "pps" | "odp" => "slide",
        "epub" => "chapter",
        "ipynb" => "cell",
        _ => "paragraph",
    }
}

pub fn is_office(name: &str) -> bool {
    ENDS.contains(&end(name).as_str())
}

fn end(name: &str) -> String {
    Path::new(name).extension().map(|end| end.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The text of a file, by its parts.
pub fn read(name: &str, bytes: &[u8]) -> Result<Vec<Part>, String> {
    let parts = match (unit(name), end(name).as_str()) {
        ("cell", _) => older::notebook(bytes),
        _ if older::is_old(bytes) => older::old(bytes),
        // Many programs call such a file .doc.
        ("paragraph", _) if bytes.starts_with(b"{\\rtf") => older::rich_text(bytes),
        (_, "xlsb") => older::tables::<calamine::Xlsb<_>>(bytes),
        (_, "ods") => older::tables::<calamine::Ods<_>>(bytes),
        (unit, kind) => {
            let mut file = Zipped::open(bytes)?;
            match unit {
                _ if matches!(kind, "odt" | "odp") => older::open_document(&mut file, unit == "slide"),
                "sheet" => sheets(&mut file),
                "slide" => slides(&mut file),
                "chapter" => chapters(&mut file),
                _ => word(&mut file),
            }
        }
    }?;
    if parts.iter().all(|part| part.text.trim().is_empty()) {
        return Err("There is no text in it.".into());
    }
    Ok(parts)
}

/// All parts as one text, with a heading for each.
pub fn as_text(name: &str, parts: &[Part]) -> String {
    let unit = unit(name);
    if unit == "paragraph" {
        return parts.iter().map(|part| part.text.as_str()).collect::<Vec<_>>().join("\n");
    }
    let mut out = String::new();
    for (at, part) in parts.iter().enumerate() {
        let title = if part.title.is_empty() { String::new() } else { format!(": {}", part.title) };
        out.push_str(&format!("# {}{} {}{title}\n\n{}\n\n", unit[..1].to_uppercase(), &unit[1..], at + 1, part.text.trim()));
    }
    out
}

struct Zipped<'a> {
    zip: zip::ZipArchive<Cursor<&'a [u8]>>,
    /// How much may still be unpacked. A small file can hold a thousand times its size.
    left: u64,
}

impl<'a> Zipped<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "It is damaged.")?;
        Ok(Self { zip, left: 2 * LONGEST_PART })
    }

    fn part(&mut self, name: &str) -> Result<Option<String>, String> {
        let most = LONGEST_PART.min(self.left);
        let file = match self.zip.by_name(name) {
            Ok(file) => file,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(_) => return Err("It is damaged or locked with a password.".into()),
        };
        let mut bytes = Vec::new();
        file.take(most + 1).read_to_end(&mut bytes).map_err(|_| "It is damaged.")?;
        if bytes.len() as u64 > most {
            return Err("It is too big.".into());
        }
        self.left -= bytes.len() as u64;
        Ok(Some(match bytes.as_slice() {
            [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => crate::search::decode(&bytes),
            _ => String::from_utf8_lossy(&bytes).into_owned(),
        }))
    }

    fn needed(&mut self, name: &str) -> Result<String, String> {
        self.part(name)?.ok_or_else(|| "It is damaged: a part of it is missing.".into())
    }

    /// Where the links of a part lead, by their ids, with their kinds.
    fn links(&mut self, of: &str) -> Result<HashMap<String, (String, String)>, String> {
        let (folder, name) = of.rsplit_once('/').unwrap_or(("", of));
        let Some(text) = self.part(&format!("{folder}/_rels/{name}.rels"))? else { return Ok(HashMap::new()) };
        let mut all = HashMap::new();
        walk(&text, |step| {
            if let Step::Begin("Relationship", tag) = step {
                if let (Some(id), Some(to)) = (value(tag, "Id"), value(tag, "Target")) {
                    let kind = value(tag, "Type").unwrap_or_default();
                    all.insert(id, (inside(folder, &to), kind.rsplit('/').next().unwrap_or_default().to_owned()));
                }
            }
        })?;
        Ok(all)
    }
}

/// The full name of a part that another one names from its own folder.
fn inside(folder: &str, to: &str) -> String {
    let start = if to.starts_with('/') { "" } else { folder };
    let mut all: Vec<&str> = start.split('/').filter(|s| !s.is_empty()).collect();
    for step in to.split('/') {
        match step {
            "" | "." => {}
            ".." => _ = all.pop(),
            step => all.push(step),
        }
    }
    all.join("/")
}

enum Step<'a> {
    Begin(&'a str, &'a BytesStart<'a>),
    End(&'a str),
    Text(&'a str),
}

/// Goes through an XML text, with names that have no prefix. A tag that is closed at once has a beginning and an end.
fn walk(text: &str, mut each: impl FnMut(Step)) -> Result<(), String> {
    let mut reader = Reader::from_str(text);
    let settings = reader.config_mut();
    settings.check_end_names = false;
    settings.allow_unmatched_ends = true;
    settings.allow_dangling_amp = true;
    let plain = |tag: &str| tag.rsplit(':').next().unwrap_or(tag).to_owned();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => each(Step::Begin(&plain(tag.name().as_ref()), &tag)),
            Ok(Event::Empty(tag)) => {
                let name = plain(tag.name().as_ref());
                each(Step::Begin(&name, &tag));
                each(Step::End(&name));
            }
            Ok(Event::End(tag)) => each(Step::End(&plain(tag.name().as_ref()))),
            Ok(Event::Text(said)) => each(Step::Text(&said)),
            Ok(Event::CData(said)) => each(Step::Text(&said)),
            Ok(Event::GeneralRef(said)) => {
                let sign = said.resolve_char_ref().ok().flatten().map_or_else(|| entity(&said).to_owned(), String::from);
                each(Step::Text(&sign));
            }
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(_) => return Err("It is damaged.".into()),
        }
    }
}

fn entity(name: &str) -> &'static str {
    match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "rsquo" => "'",
        "lsquo" => "\u{2018}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "ndash" => "\u{2013}",
        "mdash" => "\u{2014}",
        "hellip" => "\u{2026}",
        _ => " ",
    }
}

fn value(tag: &BytesStart, name: &str) -> Option<String> {
    let found = tag.attributes().flatten().find(|a| a.key.as_ref().rsplit(':').next() == Some(name))?;
    Some(quick_xml::escape::unescape(&found.value).map(|v| v.into_owned()).unwrap_or_default())
}

/// The id of a link, such as `r:id`. A plain `id` beside it is only a number.
fn link_id(tag: &BytesStart) -> Option<String> {
    tag.attributes().flatten().find(|a| a.key.as_ref().ends_with(":id")).map(|a| a.value.into_owned())
}

/// Text with paragraphs, headings and tables, as Word and PowerPoint write it.
fn paragraphs(xml: &str) -> Result<String, String> {
    let (mut out, mut line, mut heading) = (String::new(), String::new(), 0usize);
    let (mut writes, mut cells) = (false, 0usize);
    walk(xml, |step| match step {
        Step::Begin("t", _) => writes = true,
        Step::End("t") => writes = false,
        Step::Text(said) if writes => line.push_str(said),
        Step::Begin("tab" | "ptab", _) => line.push('\t'),
        Step::Begin("br" | "cr", _) => line.push('\n'),
        Step::Begin("noBreakHyphen", _) => line.push('-'),
        Step::Begin("pStyle", tag) => {
            let style = value(tag, "val").unwrap_or_default().to_lowercase();
            heading = if style == "title" { 1 } else { style.strip_prefix("heading").and_then(|n| n.trim().parse().ok()).filter(|n| (1..=6).contains(n)).unwrap_or(0) };
        }
        Step::Begin("tc", _) => cells += 1,
        Step::End("p") if cells > 0 => line.push(' '),
        Step::End("tc") => {
            cells = cells.saturating_sub(1);
            line.truncate(line.trim_end().len());
            line.push_str(" | ");
        }
        Step::End("p" | "tr") => {
            // A space at the beginning of a tab list is left as it is.
            let said = line.trim_end().trim_end_matches('|').trim_end();
            if heading > 0 && !said.is_empty() {
                out.push_str(&"#".repeat(heading));
                out.push(' ');
            }
            out.push_str(said);
            out.push('\n');
            line.clear();
            heading = 0;
        }
        _ => {}
    })?;
    Ok(out)
}

fn word(file: &mut Zipped) -> Result<Vec<Part>, String> {
    let start = file.links("/")?.into_values().find(|(_, kind)| kind == "officeDocument").map_or("word/document.xml".into(), |(to, _)| to);
    let main = file.needed(&start)?;
    let mut text = paragraphs(&main)?;
    let mut more: Vec<(String, String)> = file.links(&start)?.into_values().collect();
    more.sort();
    for (to, kind) in more {
        let title = match kind.as_str() {
            "footnotes" => "Footnotes",
            "endnotes" => "Endnotes",
            "comments" => "Comments",
            _ => continue,
        };
        let Some(xml) = file.part(&to)? else { continue };
        let said = paragraphs(&xml)?;
        if !said.trim().is_empty() {
            text.push_str(&format!("\n# {title}\n\n{}\n", said.trim()));
        }
    }
    short_enough(text.len())?;
    Ok(vec![Part { title: String::new(), text }])
}

fn short_enough(size: usize) -> Result<(), String> {
    if size > LONGEST_TEXT { Err("It has too much text.".into()) } else { Ok(()) }
}

fn slides(file: &mut Zipped) -> Result<Vec<Part>, String> {
    let links = file.links("ppt/presentation.xml")?;
    let mut order = Vec::new();
    walk(&file.needed("ppt/presentation.xml")?, |step| {
        if let Step::Begin("sldId", tag) = step {
            // It also has a number that is called id.
            let link = link_id(tag);
            order.extend(link.and_then(|id| links.get(&id)).map(|l| l.0.clone()));
        }
    })?;
    let (mut parts, mut size) = (Vec::new(), 0);
    for slide in order {
        let mut text = file.part(&slide)?.map_or(Ok(String::new()), |xml| paragraphs(&xml))?;
        let notes = file.links(&slide)?.into_values().find(|(_, kind)| kind == "notesSlide");
        if let Some(xml) = notes.map(|(to, _)| file.part(&to)).transpose()?.flatten() {
            let said = paragraphs(&xml)?;
            // The number of the slide stands there too.
            if said.chars().any(char::is_alphabetic) {
                text.push_str(&format!("\nNotes: {}", said.trim()));
            }
        }
        size += text.len();
        short_enough(size)?;
        parts.push(Part { title: String::new(), text: text.trim().to_owned() });
    }
    Ok(parts)
}

fn sheets(file: &mut Zipped) -> Result<Vec<Part>, String> {
    let book = "xl/workbook.xml";
    let links = file.links(book)?;
    let (mut order, mut from_1904) = (Vec::new(), false);
    walk(&file.needed(book)?, |step| match step {
        Step::Begin("sheet", tag) => {
            let link = link_id(tag);
            let hidden = value(tag, "state").is_some_and(|state| state != "visible");
            let name = value(tag, "name").unwrap_or_default();
            order.extend(link.and_then(|id| links.get(&id)).map(|l| (if hidden { format!("{name} (hidden)") } else { name }, l.0.clone())));
        }
        Step::Begin("workbookPr", tag) => from_1904 = value(tag, "date1904").is_some_and(|v| v == "1" || v == "true"),
        _ => {}
    })?;
    let mut shared: Vec<String> = Vec::new();
    if let Some(xml) = file.part("xl/sharedStrings.xml")? {
        let (mut now, mut writes, mut spoken) = (String::new(), false, false);
        walk(&xml, |step| match step {
            // How a Japanese word is read is not part of it.
            Step::Begin("rPh", _) => spoken = true,
            Step::End("rPh") => spoken = false,
            Step::Begin("t", _) => writes = !spoken,
            Step::End("t") => writes = false,
            Step::Text(said) if writes => now.push_str(said),
            Step::End("si") => shared.push(std::mem::take(&mut now)),
            _ => {}
        })?;
    }
    let dates = file.part("xl/styles.xml")?.map_or(Ok(Vec::new()), |xml| date_styles(&xml))?;
    let (mut parts, mut size) = (Vec::new(), 0);
    for (title, name) in order {
        // A sheet with only a chart has none.
        let Some(xml) = file.part(&name)? else { continue };
        let text = cells(&xml, &shared, &dates, from_1904)?;
        size += text.len();
        short_enough(size)?;
        parts.push(Part { title, text });
    }
    Ok(parts)
}

/// Which styles of cells show a number as a date or a time.
fn date_styles(xml: &str) -> Result<Vec<bool>, String> {
    let (mut own, mut styles, mut within) = (HashMap::new(), Vec::new(), false);
    walk(xml, |step| match step {
        Step::Begin("numFmt", tag) => {
            if let (Some(id), Some(code)) = (value(tag, "numFmtId"), value(tag, "formatCode")) {
                // Words in quotes and colours in brackets say nothing.
                let (mut quoted, mut plain) = (false, String::new());
                for c in code.chars() {
                    match c {
                        '"' | '[' | ']' => quoted ^= true,
                        c if !quoted => plain.push(c.to_ascii_lowercase()),
                        _ => {}
                    }
                }
                own.insert(id, plain.contains(['y', 'd']) || plain.contains('h') || plain.contains("mm"));
            }
        }
        Step::Begin("cellXfs", _) => within = true,
        Step::End("cellXfs") => within = false,
        Step::Begin("xf", tag) if within => {
            let id = value(tag, "numFmtId").unwrap_or_default();
            styles.push(own.get(&id).copied().unwrap_or_else(|| id.parse().is_ok_and(|n: u32| (14..=22).contains(&n) || (45..=47).contains(&n))));
        }
        _ => {}
    })?;
    Ok(styles)
}

/// Each row in a line: its number, and its cells from the first column on.
fn cells(xml: &str, shared: &[String], dates: &[bool], from_1904: bool) -> Result<String, String> {
    let (mut out, mut row, mut number) = (String::new(), Vec::<String>::new(), 0usize);
    let (mut column, mut kind, mut style, mut said, mut writes) = (0usize, String::new(), None::<usize>, String::new(), false);
    let (mut formula, mut in_formula) = (String::new(), false);
    let mut too_much = false;
    walk(xml, |step| match step {
        _ if too_much => {}
        Step::Begin("row", tag) => {
            number = value(tag, "r").and_then(|r| r.parse().ok()).unwrap_or(number + 1);
            row.clear();
            column = 0;
        }
        Step::Begin("c", tag) => {
            let place = value(tag, "r").unwrap_or_default();
            let letters = place.bytes().take_while(u8::is_ascii_alphabetic).fold(0usize, |n, b| n.saturating_mul(26).saturating_add(usize::from(b.to_ascii_uppercase() - b'A') + 1));
            column = if letters > 0 { letters } else { column + 1 };
            kind = value(tag, "t").unwrap_or_default();
            style = value(tag, "s").and_then(|s| s.parse().ok());
            said.clear();
            formula.clear();
        }
        // Its result is missing if no program has worked it out yet.
        Step::Begin("f", _) => in_formula = true,
        Step::End("f") => in_formula = false,
        Step::Text(text) if in_formula => formula.push_str(text),
        Step::Begin("v" | "t", _) => writes = true,
        Step::End("v" | "t") => writes = false,
        Step::Text(text) if writes => said.push_str(text),
        Step::End("c") if (!said.is_empty() || !formula.is_empty()) && column <= MOST_COLUMNS => {
            let text = match kind.as_str() {
                _ if said.is_empty() => format!("={formula}"),
                "s" => said.trim().parse::<usize>().ok().and_then(|at| shared.get(at)).cloned().unwrap_or_default(),
                "b" => if said.trim() == "1" { "TRUE".into() } else { "FALSE".into() },
                "" | "n" => said.parse::<f64>().map_or(said.clone(), |n| {
                    let date = style.is_some_and(|s| dates.get(s) == Some(&true));
                    date.then(|| day(n, from_1904)).flatten().unwrap_or_else(|| plain(n))
                }),
                _ => said.clone(),
            };
            row.resize(row.len().max(column), String::new());
            row[column - 1] = text.replace(['\n', '\r'], " ");
        }
        Step::End("row") if row.iter().any(|cell| !cell.trim().is_empty()) => {
            out.push_str(&format!("{number}: {}\n", row.join(" | ")));
            too_much = out.len() > LONGEST_TEXT;
        }
        _ => {}
    })?;
    short_enough(out.len())?;
    Ok(out)
}

/// A number without the rounding errors that Excel hides, too: 0.30000000000000004 is 0.3 there.
fn plain(number: f64) -> String {
    let short: f64 = format!("{number:.14e}").parse().unwrap_or(number);
    format!("{short}")
}

/// Excel counts days. The part behind the point is the time.
fn day(number: f64, from_1904: bool) -> Option<String> {
    use time::{macros::format_description as form, Date, Duration, Month, PrimitiveDateTime, Time};
    if !(0.0..2_958_466.0).contains(&number) {
        return None;
    }
    let seconds = (number.fract() * 86_400.0).round() as i64;
    let clock = Time::MIDNIGHT + Duration::seconds(seconds);
    let days = number.trunc() as i64;
    if days == 0 && !from_1904 {
        return clock.format(form!("[hour]:[minute]:[second]")).ok();
    }
    // Excel believes that 1900 had a 29th of February.
    let first = if from_1904 { Date::from_calendar_date(1904, Month::January, 1) } else if days < 60 { Date::from_calendar_date(1899, Month::December, 31) } else { Date::from_calendar_date(1899, Month::December, 30) }.ok()?;
    let when = PrimitiveDateTime::new(first.checked_add(Duration::days(days))?, Time::MIDNIGHT).checked_add(Duration::seconds(seconds))?;
    if seconds == 0 { when.format(form!("[year]-[month]-[day]")).ok() } else { when.format(form!("[year]-[month]-[day] [hour]:[minute]:[second]")).ok() }
}

fn chapters(file: &mut Zipped) -> Result<Vec<Part>, String> {
    let mut book = None;
    walk(&file.needed("META-INF/container.xml")?, |step| {
        if let Step::Begin("rootfile", tag) = step {
            book = book.take().or(value(tag, "full-path"));
        }
    })?;
    let book = book.ok_or("It is damaged.")?;
    let folder = book.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned();
    let (mut items, mut order) = (HashMap::new(), Vec::new());
    walk(&file.needed(&book)?, |step| match step {
        Step::Begin("item", tag) => {
            if let (Some(id), Some(to)) = (value(tag, "id"), value(tag, "href")) {
                items.insert(id, inside(&folder, &unquoted(to.split('#').next().unwrap_or_default())));
            }
        }
        Step::Begin("itemref", tag) => order.extend(value(tag, "idref")),
        _ => {}
    })?;
    if file.part("META-INF/encryption.xml")?.is_some_and(|xml| order.iter().filter_map(|id| items.get(id)).any(|name| xml.contains(name.as_str()))) {
        return Err("It is protected against copying, so it cannot be read.".into());
    }
    let (mut parts, mut size) = (Vec::new(), 0);
    for name in order.iter().filter_map(|id| items.get(id)) {
        let Some(page) = file.part(name)? else { continue };
        let (title, text) = page_text(&page)?;
        // Covers and empty pages.
        if text.trim().is_empty() {
            continue;
        }
        size += text.len();
        short_enough(size)?;
        parts.push(Part { title, text });
    }
    Ok(parts)
}

/// `%20` in a name is a space.
fn unquoted(name: &str) -> String {
    let bytes = name.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| bytes.get(at + 1..at + 3)).flatten().and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first heading of a page, and its words.
fn page_text(html: &str) -> Result<(String, String), String> {
    let (mut out, mut title, mut skip, mut heading) = (String::new(), String::new(), 0usize, false);
    walk(html, |step| match step {
        Step::Begin("head" | "script" | "style", _) => skip += 1,
        Step::End("head" | "script" | "style") => skip = skip.saturating_sub(1),
        Step::Begin(tag @ ("h1" | "h2" | "h3"), _) => {
            out.push_str("\n\n");
            out.push_str(&"#".repeat(usize::from(tag.as_bytes()[1] - b'0') + 1));
            out.push(' ');
            heading = title.trim().is_empty();
        }
        Step::End("h1" | "h2" | "h3") => {
            heading = false;
            out.push('\n');
        }
        Step::Begin("li", _) => out.push_str(if out.ends_with('\n') { "- " } else { "\n- " }),
        Step::Begin("br" | "tr", _) | Step::End("p" | "div" | "blockquote" | "li") => out.push('\n'),
        Step::End("td" | "th") => out.push_str(" | "),
        Step::Text(said) if skip == 0 => {
            // Line breaks in the source are only spaces.
            let before = said.starts_with(char::is_whitespace) && !out.ends_with(char::is_whitespace);
            let after = said.ends_with(char::is_whitespace) && !said.trim().is_empty();
            let words = said.split_whitespace().collect::<Vec<_>>().join(" ");
            let words = format!("{}{words}{}", if before { " " } else { "" }, if after { " " } else { "" });
            if heading {
                title.push_str(&words);
            }
            out.push_str(&words);
        }
        _ => {}
    })?;
    let mut lines: Vec<&str> = Vec::new();
    for line in out.lines().map(str::trim) {
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line);
        }
    }
    Ok((title.split_whitespace().collect::<Vec<_>>().join(" "), lines.join("\n").trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn made(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn dates_are_days_as_excel_shows_them() {
        assert_eq!(day(46022.0, false).unwrap(), "2025-12-31");
        assert_eq!(day(59.0, false).unwrap(), "1900-02-28");
        assert_eq!(day(61.0, false).unwrap(), "1900-03-01");
        assert_eq!(day(46022.75, false).unwrap(), "2025-12-31 18:00:00");
        assert_eq!(day(0.5, false).unwrap(), "12:00:00");
        assert_eq!(day(44560.0, true).unwrap(), "2025-12-31");
        assert_eq!(plain(0.1 + 0.2), "0.3");
        assert_eq!(plain(1_250_000.0), "1250000");
    }

    #[test]
    fn a_file_that_is_damaged_or_locked_says_so() {
        assert!(read("a.docx", b"nothing").unwrap_err().contains("damaged"));
        assert!(read("a.docx", &[0xd0, 0xcf, 0x11, 0xe0, 1, 2]).unwrap_err().contains("damaged"));
        assert!(read("a.docx", &made(&[("other.xml", "<a/>")])).unwrap_err().contains("missing"));
        assert!(read("a.docx", &made(&[("word/document.xml", "<w:document><w:p/></w:document>")])).unwrap_err().contains("no text"));
        // Cut off in the middle, it gives what is there or an error, and never ends the program.
        let whole = made(&[("word/document.xml", "<w:document><w:p><w:t>Hello</w:t></w:p></w:document>")]);
        for at in 0..whole.len() {
            let _ = read("a.docx", &whole[..at]);
            let mut other = whole.clone();
            other[at] ^= 0x55;
            let _ = read("a.docx", &other);
        }
    }

    #[test]
    fn a_small_file_cannot_fill_the_memory() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
        let block = vec![b' '; 1 << 20];
        for _ in 0..=(LONGEST_PART >> 20) {
            zip.write_all(&block).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        assert!(bytes.len() < 1 << 20);
        assert!(read("a.docx", &bytes).unwrap_err().contains("too big"));
    }

    #[test]
    fn a_table_is_read_row_by_row_and_a_talk_slide_by_slide() {
        let table = made(&[
            ("xl/workbook.xml", r#"<workbook><sheets><sheet name="Costs" sheetId="1" r:id="r1"/><sheet name="Old" sheetId="2" state="hidden" r:id="r2"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="r1" Type="x/worksheet" Target="worksheets/a.xml"/><Relationship Id="r2" Type="x/worksheet" Target="/xl/worksheets/b.xml"/></Relationships>"#),
            ("xl/sharedStrings.xml", "<sst><si><t>Item</t></si><si><r><t>Ho</t></r><r><t>se</t></r></si></sst>"),
            ("xl/styles.xml", r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/><numFmt numFmtId="165" formatCode="0.0 &quot;days&quot;"/></numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="165"/></cellXfs></styleSheet>"#),
            ("xl/worksheets/a.xml", r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="4"><c r="A4" t="s"><v>1</v></c><c r="C4" s="1"><v>46022</v></c><c r="D4" s="2"><v>3</v></c><c r="E4"><f>SUM(A1:A2)</f><v>12</v></c><c r="F4"><f>B1</f></c></row></sheetData></worksheet>"#),
            ("xl/worksheets/b.xml", r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>Gone</t></is></c></row></sheetData></worksheet>"#),
        ]);
        let sheets = read("costs.xlsx", &table).unwrap();
        assert_eq!(sheets[0], Part { title: "Costs".into(), text: "1: Item\n4: Hose |  | 2025-12-31 | 3 | 12 | =B1\n".into() });
        assert_eq!(sheets[1], Part { title: "Old (hidden)".into(), text: "1: Gone\n".into() });

        let talk = made(&[
            ("ppt/presentation.xml", r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="b"/><p:sldId id="257" r:id="a"/></p:sldIdLst></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="a" Type="x/slide" Target="slides/s1.xml"/><Relationship Id="b" Type="x/slide" Target="slides/s2.xml"/></Relationships>"#),
            ("ppt/slides/s1.xml", "<p:sld><a:p><a:r><a:t>The end</a:t></a:r></a:p></p:sld>"),
            ("ppt/slides/s2.xml", "<p:sld><a:p><a:r><a:t>Gates &amp; </a:t></a:r><a:r><a:t>lamps</a:t></a:r></a:p></p:sld>"),
            ("ppt/slides/_rels/s2.xml.rels", r#"<Relationships><Relationship Id="n" Type="x/notesSlide" Target="../notesSlides/n.xml"/></Relationships>"#),
            ("ppt/notesSlides/n.xml", "<p:notes><a:p><a:t>Say thanks</a:t></a:p></p:notes>"),
        ]);
        let slides = read("talk.pptx", &talk).unwrap();
        assert_eq!(slides.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Gates & lamps\n\nNotes: Say thanks", "The end"]);
    }

    #[test]
    fn the_chapters_of_a_book_come_in_their_order() {
        let book = made(&[
            ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#),
            ("OPS/book.opf", r#"<package><manifest><item id="b" href="two.xhtml"/><item id="a" href="text/one%20a.xhtml"/><item id="c" href="cover.xhtml"/></manifest><spine><itemref idref="c"/><itemref idref="a"/><itemref idref="b"/></spine></package>"#),
            ("OPS/cover.xhtml", "<html><body><img src='a.png'/></body></html>"),
            ("OPS/text/one a.xhtml", "<html><head><title>x</title><style>p{}</style></head><body><h1>The <i>garden</i></h1><p>Roses &amp; tulips&nbsp;grow\n   here.</p><ul><li>One</li><li>Two</li></ul></body></html>"),
            ("OPS/two.xhtml", "<html><body><p>The end<br>of it.</p></body></html>"),
        ]);
        let parts = read("Garden.EPUB", &book).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].title, "The garden");
        assert_eq!(parts[0].text, "## The garden\nRoses & tulips grow here.\n- One\n- Two");
        assert_eq!(parts[1].text, "The end\nof it.");
        assert!(as_text("Garden.epub", &parts).starts_with("# Chapter 1: The garden\n\n## The garden"));
    }
}
