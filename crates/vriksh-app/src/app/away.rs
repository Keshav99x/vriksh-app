//! What Vriksh does while the user does something else: it works without its window, tells what became of a chat, and
//! keeps the PC awake for as long as an agent works.

use super::*;
use crate::background::{Heard, Outside};
use egui::ViewportCommand as Window;

/// How a chat stood at the last look.
#[derive(Default)]
struct Stand {
    busy: bool,
    /// Its open questions.
    asks: Vec<String>,
}

#[derive(Default)]
pub(super) struct Away {
    /// Vriksh works without its window.
    pub hidden: bool,
    awake: bool,
    /// What the icon says.
    words: String,
    stands: HashMap<i64, Stand>,
    /// Chats with a notice on the screen of Windows, and whether it is about a question.
    told: HashMap<i64, bool>,
}

impl VrikshApp {
    pub(super) fn is_hidden(&self) -> bool {
        self.away.hidden
    }

    /// Whether this chat, or the one beside it, is in front of the user.
    fn is_seen(&self, chat: i64, ctx: &egui::Context) -> bool {
        let front = ctx.input(|i| i.viewport().focused == Some(true) && i.viewport().minimized != Some(true));
        let Some(main) = self.tabs.get(self.active).map(|t| t.chat.id).filter(|_| front && !self.away.hidden && self.settings.is_none()) else { return false };
        main == chat || self.layout.beside() && self.sides.get(&main).is_some_and(|side| side.chat.id == chat)
    }

    /// Looks before the news are read. An answer can come so fast that its chat is not seen at work after it.
    pub(super) fn look_who_works(&mut self) {
        for tab in self.tabs.iter().chain(self.sides.values()).filter(|t| t.busy) {
            self.away.stands.entry(tab.chat.id).or_default().busy = true;
        }
    }

    /// Hears what was clicked outside the window, and tells what is new there.
    pub(super) fn look_outside(&mut self, ctx: &egui::Context) {
        let Some(mut outside) = self.outside.take() else { return };
        while let Some(heard) = outside.heard() {
            match heard {
                Heard::Open => self.come_back(&mut *outside, ctx),
                Heard::Chat(id) => {
                    self.come_back(&mut *outside, ctx);
                    self.go_to(id);
                }
                // The menu has said what stops with it.
                Heard::Quit => self.quit(ctx),
            }
        }
        if !self.quitting {
            self.tell_outside(&mut *outside, ctx);
        }
        self.outside = Some(outside);
    }

    fn tell_outside(&mut self, outside: &mut dyn Outside, ctx: &egui::Context) {
        let mut stands = HashMap::new();
        let mut news = Vec::new();
        for tab in self.tabs.iter().chain(self.sides.values()) {
            let id = tab.chat.id;
            let mut asks: Vec<String> = tab.asks.iter().map(|ask| ask.id.clone()).collect();
            if self.waits_for_yes(id) {
                asks.push("browser".into());
            }
            let before = self.away.stands.remove(&id).unwrap_or_default();
            if asks.iter().any(|ask| !before.asks.contains(ask)) {
                news.push((id, true, "has a question"));
            } else if before.busy && !tab.busy && tab.next_waiting().is_none() {
                let stopped = tab.messages.last().is_some_and(|m| m.role == Role::Note && m.text == STOPPED);
                let what = if tab.limit.is_some() {
                    "reached its limit"
                } else if tab.sign_in.is_some() {
                    "needs you to sign in"
                } else if tab.last_failed {
                    "could not finish"
                } else {
                    "is done"
                };
                if !stopped {
                    news.push((id, false, what));
                }
            }
            stands.insert(id, Stand { busy: tab.busy, asks });
        }
        self.away.stands = stands;
        for (id, question, what) in news {
            if self.layout.notices() && !self.is_seen(id, ctx) {
                let (title, text) = self.words_for(id, question, what);
                outside.notice(id, &title, &text);
                self.away.told.insert(id, question);
            }
        }
        // What was seen or answered needs no notice any more.
        let over = |(id, question): (&i64, &bool)| self.is_seen(*id, ctx) || *question && self.away.stands.get(id).is_none_or(|stand| stand.asks.is_empty());
        let over: Vec<i64> = self.away.told.iter().filter(|told| over(*told)).map(|told| *told.0).collect();
        for id in over {
            self.away.told.remove(&id);
            outside.take_back(id);
        }
        // One that waits for the user does not work.
        let working = self.away.stands.values().filter(|stand| stand.busy && stand.asks.is_empty()).count();
        let awake = working > 0 && self.layout.stay_awake();
        if std::mem::replace(&mut self.away.awake, awake) != awake {
            outside.stay_awake(awake);
        }
        if self.away.hidden {
            let words = self.icon_words();
            if self.away.words != words {
                outside.icon(Some((&words, self.quit_words())));
                self.away.words = words;
            }
        }
    }

    /// Nothing from the chat itself, unless the user wants that.
    fn words_for(&self, id: i64, question: bool, what: &str) -> (String, String) {
        const MOST: usize = 160;
        let Some(tab) = self.tabs.iter().chain(self.sides.values()).find(|t| t.chat.id == id) else { return Default::default() };
        let title = format!("{} {what}", tab.agent_name());
        if !self.layout.notice_words() {
            return (title, "Click to open the chat.".into());
        }
        let said = if question {
            tab.asks.last().map(|asking| match (&asking.covered, &asking.ask) {
                (Some((title, _)), _) => title.clone(),
                (None, Ask::Permission { title, .. }) => title.clone(),
                (None, Ask::Questions(all)) => all.first().map(|question| question.text.clone()).unwrap_or_default(),
            })
        } else {
            tab.messages.iter().rfind(|m| m.role == Role::Agent && !m.visible().trim().is_empty()).filter(|_| what == "is done").map(Shown::visible)
        };
        let said = vriksh_core::secrets::hide(&said.unwrap_or_default());
        let line = said.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
        let cut: String = line.chars().take(MOST).collect();
        let dots = if cut.len() < line.len() { "…" } else { "" };
        let title_of_chat = if tab.side.is_some() { "Side chat" } else { &tab.chat.title };
        (title, if cut.is_empty() { title_of_chat.to_owned() } else { format!("{title_of_chat}: {cut}{dots}") })
    }

    fn icon_words(&self) -> String {
        let asking = self.away.stands.values().filter(|stand| !stand.asks.is_empty()).count();
        let working = self.away.stands.values().filter(|stand| stand.busy && stand.asks.is_empty()).count();
        let chats = |count: usize, one: &str, more: &str| if count == 1 { format!("1 chat {one}") } else { format!("{count} chats {more}") };
        match (asking, working) {
            (0, 0) => "Vriksh: all chats are done".into(),
            (0, working) => format!("Vriksh: {}", chats(working, "is working", "are working")),
            (asking, _) => format!("Vriksh: {}", chats(asking, "has a question", "have a question")),
        }
    }

    fn quit_words(&self) -> &'static str {
        if self.away.stands.values().any(|stand| stand.busy) { "Stop the agents and quit" } else { "Quit" }
    }

    /// Opens the chat with its question, also when it is beside another one or was closed.
    fn go_to(&mut self, id: i64) {
        let main = self.sides.iter().find(|(_, side)| side.chat.id == id).map(|(main, _)| *main);
        if main.is_some() {
            self.beside.part = beside::Part::Side;
        }
        if main.is_some() && !self.layout.beside() {
            self.layout.open_beside(true);
            self.persist();
        }
        self.acts.push(Act::Reopen(main.unwrap_or(id)));
    }

    /// The window goes, and the agents work on. If Windows shows no icon, the window is only made small, so that there is
    /// always a way back.
    pub(super) fn work_without_window(&mut self, ctx: &egui::Context) {
        let (words, quit) = (self.icon_words(), self.quit_words());
        let Some(outside) = self.outside.as_mut() else { return };
        if !outside.icon(Some((&words, quit))) {
            return ctx.send_viewport_cmd(Window::Minimized(true));
        }
        self.away.words = words;
        self.away.hidden = true;
        // The microphone is let go, as with a window that is made small.
        crate::glass::AWAY.fetch_or(crate::glass::MINIMISED, Ordering::Relaxed);
        self.look_away();
        ctx.send_viewport_cmd(Window::Visible(false));
    }

    fn come_back(&mut self, outside: &mut dyn Outside, ctx: &egui::Context) {
        if std::mem::take(&mut self.away.hidden) {
            outside.icon(None);
            ctx.send_viewport_cmd(Window::Visible(true));
        }
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(Window::Minimized(false));
        }
        ctx.send_viewport_cmd(Window::Focus);
        ctx.request_repaint();
    }

    pub(super) fn background_part(&mut self, ui: &mut Ui) {
        settings::group(ui, "When you close the window", "This is only about closing it while an agent works. With no agent at work, Vriksh always ends.", |ui| {
            if let Some(keep) = settings::pick(ui, self.layout.keep_working(), &[(false, "Ask me"), (true, "Keep them working")]) {
                self.layout.set_keep_working(keep);
                self.persist();
            }
            settings::quiet(ui, "While they work, Vriksh is an icon beside the clock. A click there opens the window again, and a right click lets you quit.");
            if ui.button("End Vriksh").clicked() {
                self.acts.push(Act::Quit);
            }
        });
        settings::group(ui, "Notices", "Windows tells you when a chat that you are not looking at is done, could not finish or has a question. A click opens that chat.", |ui| {
            let mut on = self.layout.notices();
            if look::switch(ui, &mut on, "Show notices").clicked() {
                self.layout.set_notices(on);
                self.persist();
            }
            let mut words = self.layout.notice_words();
            if on && look::switch(ui, &mut words, "Show words of the chat in them").clicked() {
                self.layout.set_notice_words(words);
                self.persist();
            }
            if on {
                settings::quiet(ui, if words { "Whoever sees your screen can read the title and the first words." } else { "They only say which agent it is, not what the chat is about." });
            }
        });
        settings::group(ui, "Sleep", "", |ui| {
            let mut on = self.layout.stay_awake();
            if look::switch(ui, &mut on, "Keep this PC awake while an agent works").clicked() {
                self.layout.set_stay_awake(on);
                self.persist();
            }
            settings::quiet(ui, "The screen may still turn off. When the last agent is done or waits for you, the PC sleeps as always.");
        });
    }
}
