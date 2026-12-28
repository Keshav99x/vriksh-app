//! Fills the list of what was decided, refused and left open, from the notes that an agent makes after its reply.
//! No model is asked for it, and nothing more is sent.

use super::*;
use vriksh_core::points::PointKind;
use vriksh_core::relevant::{alike, likeness, Likeness};

/// How much of a line must stand in a message for it to be where the line came from.
const FITS: f64 = 0.5;
/// Two lines that say the same.
const SAME: f64 = 0.8;

impl Tab {
    pub(super) fn keep_points(&mut self, store: &Store, notes: &Notes) {
        let Some(known) = self.keep(store.points(self.chat.id)) else { return };
        let gone = |line: &str| {
            let small = line.to_lowercase();
            notes.outdated.iter().any(|start| !start.trim().is_empty() && small.starts_with(&start.trim().to_lowercase()))
        };
        let done = |line: &str| notes.chat.done.iter().any(|done| alike(line, done) >= SAME || alike(done, line) >= SAME);
        let (over, mut known): (Vec<_>, Vec<_>) = known.into_iter().partition(|p| gone(&p.line) || p.kind == PointKind::Open && done(&p.line));
        for point in over {
            self.keep(store.drop_point(point.id));
        }
        // What the user turned down is not open any more, and what was decided again replaces nothing by itself.
        let decided = [&notes.chat.decisions, &notes.chat.corrections, &notes.limits, &notes.decisions, &notes.corrections];
        let refused = [&notes.chat.rejected, &notes.rejected];
        let open = [&notes.chat.todo, &notes.later];
        let all = decided.into_iter().flatten().map(|line| (PointKind::Decided, line))
            .chain(refused.into_iter().flatten().map(|line| (PointKind::Refused, line)))
            .chain(open.into_iter().flatten().map(|line| (PointKind::Open, line)));
        for (kind, line) in all {
            if known.iter().any(|p| p.kind == kind && likeness(line, &p.line) == Likeness::Same) {
                continue;
            }
            // A line that nobody said in so many words could be made up.
            let Some(message) = self.said_in(line) else { continue };
            if self.keep(store.add_point(self.chat.id, kind, line, message)).is_some() {
                // What is said anew in nearly the same words takes the place of the old. What came with these notes stands beside it.
                let (old, rest): (Vec<_>, Vec<_>) = known.into_iter().partition(|p| p.id != 0 && p.kind == kind && likeness(line, &p.line) == Likeness::Near);
                known = rest;
                for point in old {
                    self.keep(store.drop_point(point.id));
                }
                known.push(vriksh_core::points::Point { id: 0, kind, line: line.clone(), message });
            }
        }
    }

    /// The message of this turn, or of the one before, in which a line was said. The user's own words come first:
    /// "yes" to a proposal leads to the proposal.
    fn said_in(&self, line: &str) -> Option<i64> {
        let now = self.turn_from.min(self.messages.len());
        let before = self.messages[..now.saturating_sub(1)].iter().rposition(|m| m.role == Role::User).unwrap_or(0);
        let mut best: Option<(f64, i64)> = None;
        for m in self.messages[before..].iter().filter(|m| matches!(m.role, Role::User | Role::Agent)) {
            let fits = alike(line, &m.text) + if m.role == Role::User { 0.1 } else { 0.0 };
            if let Some(id) = m.id.filter(|_| alike(line, &m.text) >= FITS && best.is_none_or(|(most, _)| fits >= most)) {
                best = Some((fits, id));
            }
        }
        best.map(|(_, id)| id)
    }
}
