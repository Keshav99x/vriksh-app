//! Reads what LibreOffice writes, notebooks, RTF, and the files of Office from before 2007.
//!
//! Those old files are a small file system with streams of numbers in them. Each number may be wrong, so nothing is
//! taken from a place that is not looked at first, and a walk always goes forward.

use super::*;
use calamine::Data;
use encoding_rs::{Encoding, WINDOWS_1252};
use serde_json::Value;

const LOCKED: &str = "It is locked with a password.";
const DAMAGED: &str = "It is damaged.";

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok()
}

fn piece(bytes: &[u8], at: usize, size: usize) -> Option<&[u8]> {
    bytes.get(at..at.checked_add(size)?)
}

fn wide(bytes: &[u8]) -> String {
    encoding_rs::UTF_16LE.decode_without_bom_handling(bytes).0.into_owned()
}

/// Whether it is of the kind that Office made before 2007. A newer one with a password looks the same from outside.
pub(super) fn is_old(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0])
}

pub(super) fn old(bytes: &[u8]) -> Result<Vec<Part>, String> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| DAMAGED)?;
    if file.exists("EncryptedPackage") {
        return Err(LOCKED.into());
    }
    let mut stream = |name: &str| {
        let mut out = Vec::new();
        file.open_stream(name).ok()?.take(LONGEST_PART).read_to_end(&mut out).ok()?;
        Some(out)
    };
    if let Some(main) = stream("WordDocument") {
        // One of two streams tells where the text is.
        let table = if u16_at(&main, 10).unwrap_or(0) & 0x200 == 0 { "0Table" } else { "1Table" };
        let text = old_word(&main, &stream(table).unwrap_or_default())?;
        return Ok(vec![Part { title: String::new(), text }]);
    }
    if let Some(main) = stream("PowerPoint Document") {
        return old_slides(&main, &stream("Current User").unwrap_or_default());
    }
    if file.exists("Workbook") || file.exists("Book") {
        return tables::<calamine::Xls<_>>(bytes);
    }
    Err("It is a file of an old kind that Vriksh does not know.".into())
}

/// The text lies in pieces, in the order in which they were typed. A table says where each one is.
fn old_word(main: &[u8], table: &[u8]) -> Result<String, String> {
    let flags = u16_at(main, 10).ok_or(DAMAGED)?;
    if flags & 0x100 != 0 {
        return Err(LOCKED.into());
    }
    if u16_at(main, 2).ok_or(DAMAGED)? < 0xc1 {
        return Err("It was made before Word 97. Save it again as a Word file.".into());
    }
    let (body, notes) = (u32_at(main, 0x4c).ok_or(DAMAGED)?, u32_at(main, 0x50).unwrap_or(0));
    let mut places = u32_at(main, 0x1a2).zip(u32_at(main, 0x1a6)).and_then(|(at, size)| piece(table, at, size)).ok_or(DAMAGED)?;
    // How single words look stands before it.
    while places.first() == Some(&1) {
        let size = u16_at(places, 1).ok_or(DAMAGED)?;
        places = places.get(3 + size..).ok_or(DAMAGED)?;
    }
    let size = u32_at(places, 1).filter(|_| places.first() == Some(&2)).ok_or(DAMAGED)?;
    let places = piece(places, 5, size).ok_or(DAMAGED)?;
    let count = size.saturating_sub(4) / 12;
    let mut all: Vec<u16> = Vec::new();
    for at in 0..count {
        let (from, to) = (u32_at(places, at * 4).ok_or(DAMAGED)?, u32_at(places, at * 4 + 4).ok_or(DAMAGED)?);
        let long = to.checked_sub(from).filter(|long| *long <= LONGEST_TEXT).ok_or(DAMAGED)?;
        let place = u32_at(places, (count + 1) * 4 + at * 8 + 2).ok_or(DAMAGED)?;
        let start = place & 0x3fff_ffff;
        if place & 0x4000_0000 != 0 {
            let text = WINDOWS_1252.decode_without_bom_handling(piece(main, start / 2, long).ok_or(DAMAGED)?).0;
            all.extend(text.encode_utf16());
        } else {
            let text = piece(main, start, long * 2).ok_or(DAMAGED)?;
            all.extend(text.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])));
        }
        short_enough(all.len())?;
    }
    let body = body.min(all.len());
    let mut text = without_signs(&all[..body]);
    let notes = without_signs(&all[body..(body + notes.min(all.len())).min(all.len())]);
    if !notes.trim().is_empty() {
        text.push_str(&format!("\n# Footnotes\n\n{}\n", notes.trim()));
    }
    Ok(text)
}

/// Word marks cells, pictures and fields with signs of its own. Of a field only its result is read.
fn without_signs(text: &[u16]) -> String {
    let (mut out, mut hidden, mut cell) = (String::new(), Vec::new(), false);
    for sign in char::decode_utf16(text.iter().copied()).map(|sign| sign.unwrap_or('\u{fffd}')) {
        let ends = sign == '\u{7}';
        match sign {
            '\u{13}' => hidden.push(true),
            '\u{14}' => _ = hidden.last_mut().map(|now| *now = false),
            '\u{15}' => _ = hidden.pop(),
            _ if hidden.contains(&true) => {}
            '\u{7}' if cell => {
                out.truncate(out.trim_end_matches([' ', '|']).len());
                out.push('\n');
            }
            '\u{7}' => out.push_str(" | "),
            '\r' | '\u{b}' | '\u{c}' => out.push('\n'),
            '\u{1e}' => out.push('-'),
            '\t' => out.push('\t'),
            _ if sign.is_control() => {}
            _ => out.push(sign),
        }
        cell = ends;
    }
    out
}

/// One record of an old PowerPoint file: its kind, which one of that kind, and what is in it.
struct Record<'a> {
    kind: usize,
    which: usize,
    holds_more: bool,
    data: &'a [u8],
}

fn record(bytes: &[u8], at: usize) -> Option<Record<'_>> {
    let first = u16_at(bytes, at)?;
    let data = piece(bytes, at.checked_add(8)?, u32_at(bytes, at + 4)?)?;
    Some(Record { kind: u16_at(bytes, at + 2)?, which: first >> 4, holds_more: first & 15 == 15, data })
}

fn records(bytes: &[u8]) -> impl Iterator<Item = Record<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let one = record(bytes, at)?;
        at += 8 + one.data.len();
        Some(one)
    })
}

/// A text, if the record is one.
fn said(one: &Record) -> Option<String> {
    let text = match one.kind {
        4000 => wide(one.data),
        // Only the first 256 letters, in one byte each.
        4008 => one.data.iter().map(|byte| char::from(*byte)).collect(),
        _ => return None,
    };
    Some(text.replace(['\r', '\u{b}'], "\n").trim().to_owned()).filter(|text| !text.is_empty() && text != "*")
}

fn all_said(bytes: &[u8], deep: usize, out: &mut Vec<String>) {
    for one in records(bytes) {
        out.extend(said(&one));
        if one.holds_more && deep < 20 {
            all_said(one.data, deep + 1, out);
        }
    }
}

fn old_slides(main: &[u8], user: &[u8]) -> Result<Vec<Part>, String> {
    const LIST: usize = 4080;
    if u32_at(user, 12) == Some(0xf3d1_c4df) {
        return Err(LOCKED.into());
    }
    // Each time it was saved, only what had changed was added at the end, with a list of where that is.
    let mut places: HashMap<usize, usize> = HashMap::new();
    let (mut edit, mut whole) = (u32_at(user, 16).ok_or(DAMAGED)?, None);
    for _ in 0..1000 {
        let Some(saved) = record(main, edit).filter(|one| one.kind == 4085) else { break };
        whole = whole.or(u32_at(saved.data, 16));
        let list = u32_at(saved.data, 12).and_then(|at| record(main, at)).map(|one| one.data).unwrap_or_default();
        let mut at = 0;
        while let Some(head) = u32_at(list, at) {
            for n in 0..head >> 20 {
                let Some(place) = u32_at(list, at + 4 + n * 4) else { break };
                places.entry((head & 0xf_ffff) + n).or_insert(place);
            }
            at += 4 + (head >> 20) * 4;
        }
        match u32_at(saved.data, 8) {
            Some(before) if before > 0 && before < edit => edit = before,
            _ => break,
        }
    }
    let find = |id: usize| places.get(&id).and_then(|at| record(main, *at)).map(|one| one.data);
    let whole = whole.and_then(find).ok_or(DAMAGED)?;
    let list = |which: usize| records(whole).filter(move |one| one.kind == LIST && one.which == which).flat_map(|one| records(one.data));
    // The id of each slide, and its texts.
    let mut slides: Vec<(usize, Vec<String>)> = Vec::new();
    for one in list(0) {
        if one.kind == 1011 {
            let mut texts = Vec::new();
            if let Some(slide) = u32_at(one.data, 0).and_then(find) {
                all_said(slide, 0, &mut texts);
            }
            slides.push((u32_at(one.data, 12).unwrap_or(0), texts));
        } else if let (Some(text), Some(slide)) = (said(&one), slides.last_mut()) {
            if !slide.1.contains(&text) {
                slide.1.push(text);
            }
        }
    }
    for notes in list(2).filter(|one| one.kind == 1011).filter_map(|one| u32_at(one.data, 0).and_then(find)) {
        let of = records(notes).find(|one| one.kind == 1009).and_then(|one| u32_at(one.data, 0));
        let mut texts = Vec::new();
        all_said(notes, 0, &mut texts);
        texts.retain(|text| text.chars().any(char::is_alphabetic));
        if let Some(slide) = slides.iter_mut().find(|(id, _)| Some(*id) == of).filter(|_| !texts.is_empty()) {
            slide.1.push(format!("\nNotes: {}", texts.join("\n")));
        }
    }
    short_enough(slides.iter().flat_map(|(_, texts)| texts).map(String::len).sum())?;
    Ok(slides.into_iter().map(|(_, texts)| Part { title: String::new(), text: texts.join("\n") }).collect())
}

/// The tables of a file that is not of the usual kind of Excel.
pub(super) fn tables<'a, R: calamine::Reader<Cursor<&'a [u8]>>>(bytes: &'a [u8]) -> Result<Vec<Part>, String>
where
    R::Error: std::fmt::Display,
{
    let failed = |error: R::Error| if error.to_string().to_lowercase().contains("password") { LOCKED } else { DAMAGED };
    let mut book = R::new(Cursor::new(bytes)).map_err(failed)?;
    let (mut parts, mut size) = (Vec::new(), 0);
    let sheets: Vec<(String, bool)> = book.sheets_metadata().iter().map(|s| (s.name.clone(), s.visible == calamine::SheetVisible::Visible)).collect();
    for (name, seen) in sheets {
        // A sheet with only a chart has none.
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let first = range.start().map_or(0, |(row, _)| row as usize);
        let left = range.start().map_or(0, |(_, column)| column as usize).min(MOST_COLUMNS);
        let mut text = String::new();
        for (at, row) in range.rows().enumerate() {
            let cells: Vec<String> = row.iter().take(MOST_COLUMNS).map(cell).collect();
            let last = cells.iter().rposition(|cell| !cell.is_empty());
            let Some(last) = last else { continue };
            text.push_str(&format!("{}: {}{}\n", first + at + 1, " | ".repeat(left), cells[..=last].join(" | ")));
            short_enough(size + text.len())?;
        }
        size += text.len();
        parts.push(Part { title: if seen { name } else { format!("{name} (hidden)") }, text });
    }
    Ok(parts)
}

fn cell(data: &Data) -> String {
    match data {
        Data::Empty => String::new(),
        Data::String(text) | Data::DateTimeIso(text) | Data::DurationIso(text) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Data::Float(number) => plain(*number),
        Data::Int(number) => number.to_string(),
        Data::Bool(yes) => (if *yes { "TRUE" } else { "FALSE" }).into(),
        Data::DateTime(time) if time.is_datetime() => day(time.as_f64(), false).unwrap_or_else(|| plain(time.as_f64())),
        Data::DateTime(time) => plain(time.as_f64()),
        other => other.to_string(),
    }
}

/// A text or a talk of LibreOffice and others that write the same kind of file.
pub(super) fn open_document(file: &mut Zipped, slides: bool) -> Result<Vec<Part>, String> {
    if file.part("META-INF/manifest.xml")?.is_some_and(|xml| xml.contains("encryption-data")) {
        return Err(LOCKED.into());
    }
    let xml = file.needed("content.xml")?;
    let (mut parts, mut now) = (vec![Part::default()], String::new());
    let (mut skip, mut cells, mut writes) = (0usize, 0usize, 0usize);
    walk(&xml, |step| match step {
        // What was deleted is kept in the file until somebody accepts that.
        Step::Begin("tracked-changes" | "styles" | "automatic-styles" | "font-face-decls" | "scripts" | "settings" | "forms", _) => skip += 1,
        Step::End("tracked-changes" | "styles" | "automatic-styles" | "font-face-decls" | "scripts" | "settings" | "forms") => skip = skip.saturating_sub(1),
        _ if skip > 0 => {}
        Step::Begin("page", tag) if slides => {
            parts.push(Part { title: value(tag, "name").filter(|name| !name.to_lowercase().starts_with("page")).unwrap_or_default(), text: String::new() });
        }
        Step::Begin("notes", _) if slides => now.push_str("\nNotes: "),
        Step::Begin("note-citation", _) => now.push_str(" ["),
        Step::End("note-citation") => now.push_str("] "),
        Step::Begin("h", tag) => {
            writes += 1;
            let level = value(tag, "outline-level").and_then(|n| n.parse().ok()).unwrap_or(1usize);
            now.push_str(&"#".repeat(level.clamp(1, 6)));
            now.push(' ');
        }
        Step::Begin("p", _) => writes += 1,
        Step::End("p" | "h") => {
            writes = writes.saturating_sub(1);
            now.push(if cells > 0 { ' ' } else { '\n' });
        }
        Step::Begin("list-item", _) => now.push_str("- "),
        Step::Begin("table-cell", _) => cells += 1,
        Step::End("table-cell") => {
            cells = cells.saturating_sub(1);
            now.truncate(now.trim_end().len());
            now.push_str(" | ");
        }
        Step::End("table-row") => {
            now.truncate(now.trim_end_matches([' ', '|']).len());
            now.push('\n');
        }
        Step::Begin("tab", _) => now.push('\t'),
        Step::Begin("line-break", _) => now.push('\n'),
        Step::Begin("s", tag) => now.push_str(&" ".repeat(value(tag, "c").and_then(|n| n.parse().ok()).unwrap_or(1usize).min(100))),
        Step::Text(said) if writes > 0 => now.push_str(said),
        Step::End("page") if slides => {
            if let Some(part) = parts.last_mut() {
                part.text = std::mem::take(&mut now).trim().trim_end_matches("\nNotes:").trim_end().to_owned();
            }
        }
        _ => {}
    })?;
    if slides {
        parts.remove(0);
    } else {
        parts[0].text = now;
    }
    short_enough(parts.iter().map(|part| part.text.len()).sum())?;
    Ok(parts)
}

/// The cells of a notebook, with what the code printed. Pictures are only named, because as text they are endless.
pub(super) fn notebook(bytes: &[u8]) -> Result<Vec<Part>, String> {
    const LONGEST_ANSWER: usize = 4000;
    let book: Value = serde_json::from_slice(bytes).map_err(|_| DAMAGED)?;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let text = |value: &Value| match value {
        Value::Array(lines) => lines.iter().filter_map(Value::as_str).collect(),
        other => other.as_str().unwrap_or_default().to_owned(),
    };
    let language = book["metadata"]["kernelspec"]["language"].as_str().or(book["metadata"]["language_info"]["name"].as_str()).unwrap_or("python").to_owned();
    // Those of long ago had their cells one level deeper.
    let mut cells = list(&book["cells"]);
    if cells.is_empty() {
        cells = list(&book["worksheets"]).iter().flat_map(|sheet| list(&sheet["cells"])).collect();
    }
    let one = |cell: &Value| {
        let source = text(if cell["source"].is_null() { &cell["input"] } else { &cell["source"] });
        if cell["cell_type"] != "code" {
            return Part { title: String::new(), text: source };
        }
        let mut said = format!("```{language}\n{}\n```", source.trim_end());
        for output in list(&cell["outputs"]) {
            let data = &output["data"];
            let mut words = [&output["text"], &data["text/plain"]].into_iter().map(&text).find(|words| !words.trim().is_empty()).unwrap_or_default();
            if let Some(error) = output["ename"].as_str() {
                words = format!("{error}: {}", output["evalue"].as_str().unwrap_or_default());
            }
            if data.as_object().is_some_and(|all| all.keys().any(|kind| kind.starts_with("image/"))) {
                words = format!("[A picture] {words}");
            }
            let cut: String = words.trim().chars().take(LONGEST_ANSWER).collect();
            if !cut.is_empty() {
                said.push_str(&format!("\nOutput: {cut}{}", if cut.len() < words.trim().len() { " …" } else { "" }));
            }
        }
        Part { title: String::new(), text: said }
    };
    let parts: Vec<Part> = cells.iter().map(one).collect();
    short_enough(parts.iter().map(|part| part.text.len()).sum())?;
    Ok(parts)
}

/// What holds no text of the document itself.
const ASIDE: [&str; 22] = [
    "fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "headerl", "headerr", "headerf", "footer", "footerl", "footerr", "footerf", "fldinst", "listtable",
    "listoverridetable", "themedata", "datastore", "xmlnstbl", "generator", "nonshppict",
];

#[derive(Clone, Copy)]
struct Group {
    aside: bool,
    /// How many letters stand after a sign for programs that do not know it.
    spare: usize,
}

fn letters(page: usize) -> &'static Encoding {
    let name = match page {
        874 | 1250..=1258 => format!("windows-{page}"),
        932 => "shift_jis".into(),
        936 => "gbk".into(),
        949 => "euc-kr".into(),
        950 => "big5".into(),
        10000 => "macintosh".into(),
        65001 => "utf-8".into(),
        _ => return WINDOWS_1252,
    };
    Encoding::for_label(name.as_bytes()).unwrap_or(WINDOWS_1252)
}

pub(super) fn rich_text(bytes: &[u8]) -> Result<Vec<Part>, String> {
    if !bytes.starts_with(b"{\\rtf") {
        return Err(DAMAGED.into());
    }
    let mut out = String::new();
    let (mut now, mut before) = (Group { aside: false, spare: 1 }, Vec::new());
    let (mut page, mut waiting, mut skip, mut half) = (WINDOWS_1252, Vec::<u8>::new(), 0usize, None::<u16>);
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        // Letters of more than one byte come one after the other, so they are read together.
        let more = byte == b'\\' && bytes.get(at) == Some(&b'\'');
        if !more && !waiting.is_empty() && !(byte > 0x20 && !b"\\{}".contains(&byte)) {
            out.push_str(&page.decode_without_bom_handling(&std::mem::take(&mut waiting)).0);
        }
        match byte {
            b'{' => before.push(now),
            b'}' => now = before.pop().unwrap_or(now),
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&sign) = bytes.get(at) else { break };
                if !sign.is_ascii_alphabetic() {
                    at += 1;
                    let plain = match sign {
                        b'\'' => {
                            let code = bytes.get(at..at + 2).and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok());
                            at += 2;
                            if skip > 0 {
                                skip -= 1;
                            } else if !now.aside {
                                waiting.extend(code);
                            }
                            continue;
                        }
                        b'*' => {
                            now.aside = true;
                            continue;
                        }
                        b'~' => ' ',
                        b'_' => '-',
                        b'\\' | b'{' | b'}' => char::from(sign),
                        b'\r' | b'\n' => '\n',
                        _ => continue,
                    };
                    if !now.aside {
                        out.push(plain);
                    }
                    continue;
                }
                let long = |from: usize, test: fn(&u8) -> bool| bytes[from..].iter().take_while(|b| test(b)).count();
                let end = at + long(at, u8::is_ascii_alphabetic);
                let word = std::str::from_utf8(&bytes[at..end]).unwrap_or_default();
                let minus = usize::from(bytes.get(end) == Some(&b'-'));
                let last = end + minus + long(end + minus, u8::is_ascii_digit);
                let number: Option<i64> = std::str::from_utf8(&bytes[end..last]).ok().and_then(|n| n.parse().ok());
                at = last + usize::from(bytes.get(last) == Some(&b' '));
                let count = number.and_then(|n| usize::try_from(n).ok());
                match word {
                    "bin" => at = at.saturating_add(count.unwrap_or(0)),
                    "ansicpg" => page = letters(count.unwrap_or(1252)),
                    "uc" => now.spare = count.unwrap_or(1).min(10),
                    _ if ASIDE.contains(&word) => now.aside = true,
                    _ if now.aside => {}
                    "u" => {
                        let unit = number.map_or(0xfffd, |n| (n & 0xffff) as u16);
                        // Smileys come as two halves.
                        match (half.take(), unit) {
                            (None, 0xd800..=0xdbff) => half = Some(unit),
                            (Some(first), _) => out.extend(char::decode_utf16([first, unit]).map(|c| c.unwrap_or('\u{fffd}'))),
                            (None, _) => out.push(char::from_u32(unit.into()).unwrap_or('\u{fffd}')),
                        }
                        skip = now.spare;
                    }
                    "par" | "line" | "row" | "sect" | "page" => {
                        out.truncate(out.trim_end_matches([' ', '|']).len());
                        out.push('\n');
                    }
                    "cell" | "nestcell" => out.push_str(" | "),
                    "tab" => out.push('\t'),
                    "emdash" => out.push('\u{2014}'),
                    "endash" => out.push('\u{2013}'),
                    "bullet" => out.push('\u{2022}'),
                    "lquote" => out.push('\u{2018}'),
                    "rquote" => out.push('\u{2019}'),
                    "ldblquote" => out.push('\u{201c}'),
                    "rdblquote" => out.push('\u{201d}'),
                    _ => {}
                }
            }
            _ if skip > 0 => skip -= 1,
            _ if !now.aside => waiting.push(byte),
            _ => {}
        }
        short_enough(out.len())?;
    }
    out.push_str(&page.decode_without_bom_handling(&waiting).0);
    Ok(vec![Part { title: String::new(), text: out }])
}
