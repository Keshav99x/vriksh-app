//! Files that LibreOffice has really written, in its own way and in the old ways of Office.

use std::io::Read;
use std::path::Path;
use vriksh_core::office::{as_text, read};

fn text(name: &str) -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
    let bytes = std::fs::read(folder.join(name)).unwrap_or_else(|_| {
        // An old talk is mostly empty places.
        let (packed, mut all) = (std::fs::File::open(folder.join(format!("{name}.gz"))).unwrap(), Vec::new());
        flate2::read::GzDecoder::new(packed).read_to_end(&mut all).unwrap();
        all
    });
    // One that is cut off or has a wrong number in it gives what is there or an error, and never ends the program.
    for at in (0..bytes.len()).step_by(bytes.len() / 60 + 1) {
        let _ = read(name, &bytes[..at]);
        let mut other = bytes.clone();
        other[at] ^= 0xff;
        let _ = read(name, &other);
    }
    as_text(name, &read(name, &bytes).unwrap_or_else(|why| panic!("{name}: {why}")))
}

#[test]
fn a_text_is_read_in_every_way_of_writing_it() {
    for name in ["garden.odt", "garden.doc", "garden.rtf"] {
        let text = text(name);
        assert!(!text.contains("| \n"));
        for part in ["The garden\n", "Roses & “tulips” – बगीचा grow here.\n", "Plant | Days", "Rose | 12", "The end."] {
            assert!(text.contains(part), "{name} without “{part}”: {text}");
        }
        assert!(!text.contains("example.com") && !text.contains("HYPERLINK"), "{name}: {text}");
    }
}

#[test]
fn an_old_table_and_one_of_libreoffice_read_like_a_new_one() {
    for name in ["costs.ods", "costs.xls"] {
        let text = text(name);
        assert!(text.starts_with("# Sheet 1: costs\n\n1: Item | Cost | Bought\n2: Hose | 12.5 | 2025-12-31\n3: बीज | 3"), "{name}: {text}");
    }
}

#[test]
fn an_old_talk_and_one_of_libreoffice_come_slide_by_slide() {
    for name in ["talk.odp", "talk.ppt"] {
        let text = text(name);
        let (first, second) = text.split_once("# Slide 2").unwrap();
        assert!(first.contains("Gates and lamps बत्ती") && first.contains("Notes: Say thanks"), "{name}: {text}");
        assert!(second.contains("The end") && !second.contains("Gates") && !second.contains("Notes"), "{name}: {text}");
    }
}

#[test]
fn a_notebook_shows_its_cells_and_answers_but_no_picture() {
    let book = r##"{"cells":[{"cell_type":"markdown","source":["# Rain\n","in June"]},{"cell_type":"code","source":"print(1)","outputs":[{"output_type":"stream","text":["1\n"]},{"data":{"image/png":"AAAA","text/plain":["<Figure>"]}},{"ename":"ValueError","evalue":"too wet"}]}],"metadata":{}}"##;
    let text = as_text("a.ipynb", &read("a.ipynb", book.as_bytes()).unwrap());
    assert_eq!(text, "# Cell 1\n\n# Rain\nin June\n\n# Cell 2\n\n```python\nprint(1)\n```\nOutput: 1\nOutput: [A picture] <Figure>\nOutput: ValueError: too wet\n\n");
}

#[test]
fn rich_text_of_another_language_and_with_smileys() {
    let text = br"{\rtf1\ansi\ansicpg1251\uc1{\fonttbl{\f0 Arial;}}{\*\secret x}\'cf\'f0\'e8\'e2\'e5\'f2, \u-10179?\u-8704?\par {\b two} \{x\}\par}";
    assert_eq!(read("a.rtf", text).unwrap()[0].text, "Привет, 😀\ntwo {x}\n");
    // Many programs give such a file the end of a Word file.
    assert_eq!(read("a.doc", text).unwrap()[0].text, "Привет, 😀\ntwo {x}\n");
}
