//! The to-do list that the user watches while an agent works on something long.
//!
//! Codex, OpenCode and Grok Build have a list of their own. Claude Code has none when a program runs it, so it gets a small tool.

use crate::agent::{Point, ToolStatus};
use crate::link::{Extra, Kind, SERVER};

const NAME: &str = "todo_list";

/// Asks every agent for the list, in few words because they are sent with each chat.
pub const BRIEF: &str = "\n\nWhen a request needs three or more separate steps of work, keep your to-do list for it, which the user watches: a few \
short points in the user's language, exactly one of them in progress, the last one done at the end. Change it as soon as a point is done, together with your next step. \
No list for questions and small changes.\n\n";

pub fn tool() -> Extra {
    Extra {
        name: NAME,
        description: "Shows the user your to-do list. Send all points each time.",
        takes: &[("points", "One in each line: \"[x] \" before a done one, \"[>] \" before the one in progress, \"[ ] \" before the others")],
        kind: Kind::List,
        only_if: None,
        run: Box::new(|_, said| {
            if read(said["points"].as_str().unwrap_or_default()).is_empty() { Err("No points were found.".into()) } else { Ok("Shown.".into()) }
        }),
    }
}

/// Whether a step of Claude Code is about this list and not about the work.
pub fn is_ours(tool: &str) -> bool {
    tool.strip_prefix("mcp__").and_then(|rest| rest.strip_prefix(SERVER)).and_then(|rest| rest.strip_prefix("__")) == Some(NAME)
}

/// The points of a list as the tool gets it.
pub fn read(list: &str) -> Vec<Point> {
    let point = |line: &str| {
        let line = line.trim().trim_start_matches("- ");
        let (mark, words) = line.strip_prefix('[')?.split_once(']')?;
        let status = match mark.trim() {
            "" => None,
            "x" | "X" => Some(ToolStatus::Done),
            _ => Some(ToolStatus::Running),
        };
        Some(Point { text: words.trim().to_owned(), status }).filter(|p| !p.text.is_empty())
    };
    list.lines().filter_map(point).collect()
}

#[test]
fn a_list_is_read_line_by_line() {
    let points = read("[x] Read the plan\n- [>] Plant [all] seeds\n[ ] Water them\n\nnot a point\n[ ]");
    let all: Vec<_> = points.iter().map(|p| (p.text.as_str(), p.status)).collect();
    assert_eq!(all, [("Read the plan", Some(ToolStatus::Done)), ("Plant [all] seeds", Some(ToolStatus::Running)), ("Water them", None)]);
    assert!(is_ours("mcp__vriksh__todo_list") && !is_ours("mcp__vriksh__main_chat") && !is_ours("todo_list"));
}
