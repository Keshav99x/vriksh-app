//! Made-up documents and a tiny made-up search model, shared by the tests.

use serde_json::json;
use std::fs;
use std::path::Path;

/// Knows a few words, each with a direction of its own. "cat" and "kitten" point the same way.
pub fn tiny(folder: &Path) {
    let words = [("[UNK]", [0.0, 0.0, 0.0]), ("cat", [1.0, 0.0, 0.0]), ("kitten", [1.0, 0.1, 0.0]), ("rocket", [0.0, 1.0, 0.0]), ("tax", [0.0, 0.0, 1.0])];
    let vocab: serde_json::Map<_, _> = words.iter().enumerate().map(|(at, w)| (w.0.to_owned(), json!(at))).collect();
    let tokenizer = json!({
        "version": "1.0", "truncation": null, "padding": null, "added_tokens": [], "normalizer": { "type": "Lowercase" },
        "pre_tokenizer": { "type": "Whitespace" }, "post_processor": null, "decoder": null,
        "model": { "type": "WordLevel", "vocab": vocab, "unk_token": "[UNK]" },
    });
    let numbers: Vec<u8> = words.iter().flat_map(|w| w.1).flat_map(f32::to_le_bytes).collect();
    let head = json!({ "embeddings": { "dtype": "F32", "shape": [words.len(), 3], "data_offsets": [0, numbers.len()] } }).to_string();
    let mut model = (head.len() as u64).to_le_bytes().to_vec();
    model.extend(head.bytes());
    model.extend(numbers);
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join("model.safetensors"), model).unwrap();
    fs::write(folder.join("tokenizer.json"), tokenizer.to_string()).unwrap();
    fs::write(folder.join("config.json"), r#"{"normalize": true}"#).unwrap();
}

/// A plain PDF with one line of text on each page. An empty line gives a page without text.
pub fn pdf(pages: &[&str]) -> Vec<u8> {
    let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_owned()];
    let kids: Vec<String> = (0..pages.len()).map(|n| format!("{} 0 R", 4 + n * 2)).collect();
    objects.push(format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
    for (n, text) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + n * 2));
        let draw = if text.is_empty() { "0 0 10 10 re f".to_owned() } else { format!("BT /F1 12 Tf 50 700 Td ({text}) Tj ET") };
        objects.push(format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()));
    }
    let mut out = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        places.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", n + 1));
    }
    let start = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for place in places {
        out.push_str(&format!("{place:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1));
    out.into_bytes()
}

pub fn long(line: &str) -> String {
    format!("{}{line}\n{}", "Nothing of note here.\n".repeat(150), "More of the same.\n".repeat(150))
}
