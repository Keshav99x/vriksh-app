//! What all agents and accounts have used: how much of their limits, and how many tokens on each day.

use super::*;
use crate::tab::now_seconds;
use egui::{pos2, Rect};
use usage_box::number;
use vriksh_core::agent::Tokens;
use vriksh_core::usage::Used;

/// So many days are in the picture.
const DAYS: u32 = 30;
const HIGH: f32 = 96.;

/// Read once when the page opens, and again now and then.
pub(super) struct Page {
    all: Vec<Used>,
    problem: Option<String>,
    read: std::time::Instant,
    /// Over how many days the numbers go.
    days: u32,
}

fn sum<'a>(all: impl Iterator<Item = &'a Used>) -> Tokens {
    all.fold(Tokens::default(), |mut sum, one| {
        sum.add(one.tokens);
        sum
    })
}

fn said(tokens: &Tokens) -> String {
    let least = if tokens.partly { "at least " } else { "" };
    format!("{least}{} tokens", number(tokens.all()))
}

/// The same in its parts.
fn parts(tokens: &Tokens) -> String {
    let mut said = format!("{} read, {} read again from the cache, {} written", number(tokens.fresh), number(tokens.again), number(tokens.written));
    if tokens.partly {
        said.push_str(". The agent may not report all of them");
    }
    said
}

impl VrikshApp {
    /// Asks all accounts that can tell without a question to a model.
    pub(super) fn open_usage(&mut self) {
        self.look_up_accounts();
        self.tabs.iter().filter(|t| t.connected()).for_each(Tab::read_limits);
        let days = self.usage.as_ref().map_or(7, |page| page.days);
        self.read_used(days);
    }

    fn read_used(&mut self, days: u32) {
        let (all, problem) = match self.store.used(DAYS) {
            Ok(all) => (all, None),
            Err(error) => (Vec::new(), Some(format!("What was used could not be read: {error}"))),
        };
        self.usage = Some(Page { all, problem, read: std::time::Instant::now(), days });
    }

    pub(super) fn usage_part(&mut self, ui: &mut Ui) {
        // Agents work on while the page is open.
        let days = self.usage.as_ref().map_or(7, |page| page.days);
        if self.usage.as_ref().is_none_or(|page| page.read.elapsed() > Duration::from_secs(5)) {
            self.read_used(days);
        }
        let Some(mut page) = self.usage.take() else { return };
        if let Some(problem) = &page.problem {
            ui.add(Label::new(RichText::new(problem).color(amber())).wrap());
        }
        let now = now_seconds();
        settings::group(ui, "Limits", "How much of each limit is used, as the agent itself says it.", |ui| {
            for account in self.store.accounts.all() {
                self.keep_desk(&account.id);
                ui.push_id(&account.id, |ui| self.limits_of(ui, &account, now));
            }
            if self.store.accounts.is_empty() {
                settings::quiet(ui, "No agent is connected yet.");
            }
        });
        settings::group(ui, "Tokens", "Counted by Vriksh since version 0.38, for everything that agents did in it. What you do with them elsewhere is not in here.", |ui| {
            if let Some(days) = settings::pick(ui, page.days, &[(1, "Today"), (7, "7 days"), (DAYS, "30 days")]) {
                page.days = days;
            }
            let within: Vec<&Used> = page.all.iter().filter(|one| one.ago < page.days).collect();
            let all = sum(within.iter().copied());
            if all.all() == 0 {
                settings::quiet(ui, "Nothing was used in this time.");
            } else {
                hint(ui.label(RichText::new(said(&all).replacen("at least", "At least", 1)).font(egui::FontId::new(20., look::bold()))), parts(&all));
            }
            chart(ui, &page.all, page.days);
            self.used_by(ui, &within);
        });
        settings::quiet(ui, "Tokens that are read again from the cache cost much less than the others, so a high number of them is no bad sign.");
        // A new selection counts at once, and the rest is read again soon.
        self.usage = Some(page);
        ui.ctx().request_repaint_after(Duration::from_secs(5));
    }

    fn limits_of(&self, ui: &mut Ui, account: &Account, now: i64) {
        ui.add_space(4.);
        ui.horizontal(|ui| {
            ui.add(workspace::logo(account.kind).fit_to_exact_size(vec2(16., 16.)));
            ui.add(Label::new(RichText::new(&account.name).strong()));
            if let Some(who) = self.known.get(&account.id).filter(|known| known.0).map(|known| &known.1).or(self.accounts.get(&account.id)).filter(|who| !who.is_empty()) {
                ui.add(Label::new(RichText::new(who).small().color(dim())).truncate());
            }
        });
        let limits = self.limits.get(&account.id);
        let current: Vec<&Usage> = limits.into_iter().flat_map(|l| l.current(now)).collect();
        if current.is_empty() {
            settings::quiet(ui, match account.kind {
                AgentKind::Claude => "It has not said yet how much is used. It does so while one of its chats is open.",
                AgentKind::Codex => "It has not said yet how much is used.",
                AgentKind::OpenCode | AgentKind::Grok => "It does not say how much of its limits is used.",
            });
        }
        for limit in &current {
            usage_box::limit(ui, limit, now);
        }
        if let Some(at) = limits.map(|l| l.at).filter(|at| !current.is_empty() && now - at > 600) {
            settings::quiet(ui, format!("As it said {}.", message::ago(at, now)));
        }
    }

    /// A line for each account, and below it one for each of its models.
    fn used_by(&self, ui: &mut Ui, all: &[&Used]) {
        let mut accounts: Vec<&str> = Vec::new();
        for one in all {
            if !accounts.contains(&one.account.as_str()) {
                accounts.push(&one.account);
            }
        }
        accounts.sort_by_key(|id| std::cmp::Reverse(sum(all.iter().copied().filter(|one| one.account == *id)).all()));
        for id in accounts {
            let own: Vec<&Used> = all.iter().copied().filter(|one| one.account == id).collect();
            let kind = AgentKind::ALL.into_iter().find(|kind| own.iter().any(|one| one.agent == kind.id()));
            let name = self.store.accounts.get(id).map_or_else(|| format!("{}, removed", kind.map_or("An agent", AgentKind::name)), |account| account.name);
            ui.add_space(6.);
            row(ui, &name, &sum(own.iter().copied()), true);
            let mut models: Vec<&str> = Vec::new();
            for one in &own {
                if !models.contains(&one.model.as_str()) {
                    models.push(&one.model);
                }
            }
            models.sort_by_key(|model| std::cmp::Reverse(sum(own.iter().copied().filter(|one| one.model == *model)).all()));
            let names = kind.and_then(|kind| self.store.model_names(kind).ok()).unwrap_or_default();
            for model in models {
                let shown = if model.is_empty() { "Model not told".to_owned() } else { names.get(model.trim_end_matches("[1m]")).cloned().unwrap_or_else(|| crate::tab::tidy(model)) };
                row(ui, &shown, &sum(own.iter().copied().filter(|one| one.model == model)), false);
            }
        }
    }
}

fn row(ui: &mut Ui, name: &str, tokens: &Tokens, account: bool) {
    let r = ui.horizontal(|ui| {
        ui.add_space(if account { 0. } else { 16. });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let words = RichText::new(said(tokens));
            ui.add(Label::new(if account { words.strong() } else { words.color(dim()) }).selectable(false));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| controls::cut(ui, if account { RichText::new(name).strong() } else { RichText::new(name).color(dim()) }));
        });
    });
    hint(r.response.interact(Sense::hover()), parts(tokens));
}

/// A bar for each day, today at the right. The days that are counted stand out.
fn chart(ui: &mut Ui, all: &[Used], days: u32) {
    let each: Vec<Tokens> = (0..DAYS).rev().map(|ago| sum(all.iter().filter(|one| one.ago == ago))).collect();
    let most = each.iter().map(Tokens::all).max().unwrap_or(0);
    if most == 0 {
        return;
    }
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), HIGH), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Tokens of the last {DAYS} days, at most {} on one day", number(most))));
    let wide = rect.width() / DAYS as f32;
    let over = r.hover_pos().map(|at| ((at.x - rect.left()) / wide) as usize).filter(|at| *at < each.len());
    let p = ui.painter();
    p.hline(rect.x_range(), rect.bottom(), look::edge());
    for (at, tokens) in each.iter().enumerate() {
        let high = tokens.all() as f32 / most as f32 * (HIGH - 6.);
        let counted = at as u32 + days >= DAYS;
        let colour = if over == Some(at) { look::accent_over() } else if counted { look::accent_resting() } else { look::veil(50) };
        if tokens.all() > 0 {
            let left = rect.left() + at as f32 * wide;
            p.rect_filled(Rect::from_min_max(pos2(left + 1.5, rect.bottom() - high.max(2.)), pos2(left + wide - 1.5, rect.bottom())), 2., colour);
        }
    }
    let (below, _) = ui.allocate_exact_size(vec2(rect.width(), 16.), Sense::hover());
    let small = egui::TextStyle::Small.resolve(ui.style());
    ui.painter().text(below.left_top(), egui::Align2::LEFT_TOP, format!("{} days ago", DAYS - 1), small.clone(), dim());
    ui.painter().text(below.right_top(), egui::Align2::RIGHT_TOP, "Today", small, dim());
    if let Some(at) = over {
        let day = message::day(now_seconds() - i64::from(DAYS - 1 - at as u32) * 24 * 3600, now_seconds());
        hint(r, format!("{day}: {}\n{}", said(&each[at]), parts(&each[at])));
    }
}
