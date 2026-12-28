//! Saves a chat as a file that can be read without Vriksh: a page for any browser, or Markdown.

use super::*;
use base64::Engine as _;
use pulldown_cmark::{CowStr, Event as Mark, Options, Parser, Tag, TagEnd};
use vriksh_core::store::Message;

pub(super) const NAME: &str = "Save as a file";
/// Larger pictures are only named.
const LARGEST: u64 = 8 << 20;

const STYLE: &str = "
:root{color-scheme:light dark;--ink:#181818;--dim:#585858;--ground:#fbfbfb;--card:#eeeeee;--line:#dddddd}
@media(prefers-color-scheme:dark){:root{--ink:#f2f2f2;--dim:#b1b1b1;--ground:#161616;--card:#262626;--line:#3a3a3a}}
@media print{:root{--ink:#000;--dim:#444;--ground:#fff;--card:#f0f0f0;--line:#ccc}}
body{font:16px/1.55 'Segoe UI',system-ui,sans-serif;color:var(--ink);background:var(--ground);max-width:46rem;margin:2.5rem auto;padding:0 1.2rem;overflow-wrap:break-word}
h1{font-size:1.6rem;margin-bottom:.2rem}.about,.when,.tool,.note{color:var(--dim);font-size:.85rem}
.user{background:var(--card);border-radius:14px;padding:.7rem 1rem;margin:1.6rem 0 1rem 15%;white-space:pre-wrap}
.agent{margin:1rem 0}.tool{margin:.3rem 0}.when{margin:0 0 .2rem}
pre{background:var(--card);border-radius:8px;padding:.7rem .9rem;overflow-x:auto;white-space:pre-wrap}
code{font:.88em/1.45 'Cascadia Mono',Consolas,monospace}:not(pre)>code{background:var(--card);border-radius:4px;padding:.1em .3em}
table{border-collapse:collapse}td,th{border:1px solid var(--line);padding:.3rem .7rem;text-align:left}
blockquote{border-left:3px solid var(--line);margin-left:0;padding-left:1rem;color:var(--dim)}img{max-width:100%;border-radius:8px}a{color:inherit}
";

fn when(at: i64) -> String {
    use time::macros::format_description as form;
    if at == 0 { String::new() } else { message::local(at, form!("[day padding:none] [month repr:short] [year], [hour]:[minute]")) }
}

fn about(chat: &Chat, messages: &[Message]) -> String {
    let mut parts = vec![chat.agent.name().to_owned()];
    if !chat.project.is_empty() {
        parts.push(format!("project {}", folder_name(&chat.project)));
    }
    parts.extend(messages.first().map(|first| when(first.at)).filter(|when| !when.is_empty()));
    parts.join(" · ")
}

fn title(chat: &Chat) -> &str {
    if chat.title.trim().is_empty() { "Chat" } else { chat.title.trim() }
}

/// What the message shows in the window. Hidden notes for the memory are not part of it.
fn shown(message: &Message) -> String {
    if message.role == Role::Agent { memory::split_notes(&message.text).0 } else { message.text.clone() }
}

pub fn markdown(chat: &Chat, messages: &[Message]) -> String {
    let mut out = format!("# {}\n\n{}\n", title(chat), about(chat, messages));
    for message in messages {
        let text = shown(message);
        let first = text.lines().next().unwrap_or_default();
        out.push_str(&match message.role {
            Role::User => format!("\n---\n\n**You** · {}\n\n{}\n", when(message.at), text.trim_end()),
            Role::Agent => format!("\n{}\n", text.trim_end()),
            Role::Tool | Role::Note => format!("\n_{}_\n", first.replace('_', "\\_")),
        });
        for picture in &message.images {
            out.push_str(&format!("\nPicture: `{picture}`\n"));
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The reply as a page. What it holds of HTML is shown and never run, and nothing in it is loaded from elsewhere.
fn page(text: &str) -> String {
    let safe = |to: &str| ["https://", "http://", "mailto:"].iter().any(|start| to.to_ascii_lowercase().starts_with(start));
    let mut kept = Vec::new();
    let marks = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS).filter_map(|mark| {
        Some(match mark {
            Mark::Html(html) | Mark::InlineHtml(html) => Mark::Text(html),
            // A picture becomes a link, and a link that is none becomes its words.
            Mark::Start(Tag::Link { link_type, dest_url, title, id } | Tag::Image { link_type, dest_url, title, id }) => {
                kept.push(safe(&dest_url));
                if !*kept.last()? {
                    return None;
                }
                Mark::Start(Tag::Link { link_type, dest_url, title, id })
            }
            Mark::End(TagEnd::Link | TagEnd::Image) => {
                if !kept.pop()? {
                    return None;
                }
                Mark::End(TagEnd::Link)
            }
            Mark::Start(Tag::HtmlBlock) => Mark::Start(Tag::Paragraph),
            Mark::End(TagEnd::HtmlBlock) => Mark::End(TagEnd::Paragraph),
            Mark::SoftBreak => Mark::Text(CowStr::Borrowed("\n")),
            other => other,
        })
    });
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, marks);
    out
}

pub fn html(chat: &Chat, messages: &[Message]) -> String {
    let name = escape(title(chat));
    let mut out = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">\
         <title>{name}</title><style>{STYLE}</style></head><body>\n<h1>{name}</h1>\n<p class=\"about\">{}</p>\n",
        escape(&about(chat, messages))
    );
    for message in messages {
        let text = shown(message);
        let first = escape(text.lines().next().unwrap_or_default());
        out.push_str(&match message.role {
            Role::User => format!("<div class=\"user\"><p class=\"when\">{}</p>{}</div>\n", when(message.at), escape(text.trim_end())),
            Role::Agent => format!("<div class=\"agent\">{}</div>\n", page(&text)),
            Role::Tool => format!("<p class=\"tool\">{first}</p>\n"),
            Role::Note => format!("<p class=\"note\">{first}</p>\n"),
        });
        for picture in &message.images {
            let small = std::fs::metadata(picture).is_ok_and(|about| about.len() <= LARGEST);
            let kind = match Path::new(picture).extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase().as_str() {
                "png" => "png",
                "jpg" | "jpeg" => "jpeg",
                "webp" => "webp",
                "gif" => "gif",
                _ => "",
            };
            match std::fs::read(picture).ok().filter(|_| small && !kind.is_empty()) {
                Some(bytes) => out.push_str(&format!("<p><img alt=\"\" src=\"data:image/{kind};base64,{}\"></p>\n", base64::engine::general_purpose::STANDARD.encode(bytes))),
                None => out.push_str(&format!("<p class=\"note\">Picture: {}</p>\n", escape(picture))),
            }
        }
    }
    out.push_str("</body></html>\n");
    out
}

/// The title as the name of a file, as Windows allows it.
fn file_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(80).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() { "Chat".into() } else { name.to_owned() }
}

impl VrikshApp {
    pub(super) fn ask_where_to_save(&mut self, chat: i64) {
        let Ok(Some(about)) = self.store.chat(chat) else { return self.tell_problem("This chat could not be read.".into()) };
        let dialog = rfd::FileDialog::new().set_title(NAME).set_file_name(format!("{}.html", file_name(&about.title)));
        let chosen = dialog.add_filter("Page for a browser, also to print or to make a PDF", &["html"]).add_filter("Markdown", &["md"]).save_file();
        if let Some(file) = chosen {
            if let Err(why) = self.save_chat(chat, &file) {
                self.tell_problem(why);
            }
        }
    }

    /// Writes the whole chat, also what is not in the window now.
    pub fn save_chat(&self, chat: i64, file: &Path) -> Result<(), String> {
        let read = |error: &dyn std::fmt::Display| format!("This chat could not be read: {error}");
        let about = self.store.chat(chat).map_err(|error| read(&error))?.ok_or("This chat is no longer there.")?;
        let messages = self.store.messages(chat, None, usize::MAX).map_err(|error| read(&error))?;
        let marks = file.extension().is_some_and(|end| end.eq_ignore_ascii_case("md"));
        let text = if marks { markdown(&about, &messages) } else { html(&about, &messages) };
        std::fs::write(file, text).map_err(|error| format!("The file could not be written: {error}"))
    }
}
