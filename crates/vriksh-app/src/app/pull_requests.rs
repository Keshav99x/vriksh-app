//! GitHub pull requests through the user's existing GitHub CLI session.
use super::*;
use serde::Deserialize;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) fn repository(url: &str) -> Option<&str> {
    let repo = url.strip_prefix("https://github.com/")?;
    let (owner, name) = repo.split_once('/')?;
    let valid =
        |part: &str| !part.is_empty() && !matches!(part, "." | "..") && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (valid(owner) && valid(name)).then_some(repo)
}

#[derive(Deserialize)]
struct Pull {
    number: u32,
    title: String,
    #[serde(rename = "isDraft")]
    draft: bool,
}

#[derive(Deserialize)]
struct Details {
    title: String,
    body: String,
    #[serde(rename = "baseRefName")]
    base: String,
    #[serde(rename = "headRefName")]
    head: String,
}

struct Review {
    number: u32,
    details: Details,
    patch: String,
}

enum Update {
    List(Vec<Pull>),
    Review(Review),
    Created(u32),
    Reviewed,
}

pub(super) struct Pulls {
    repo: String,
    project: PathBuf,
    branch: String,
    rows: Vec<Pull>,
    review: Option<Review>,
    pending: Option<Receiver<Result<Update, String>>>,
    problem: Option<String>,
    status: Option<String>,
    creating: bool,
    base: String,
    title: String,
    body: String,
    draft: bool,
    feedback: String,
}

fn gh(project: &Path, repo: &str, args: &[&str], body: Option<&str>) -> Result<String, String> {
    let mut child = Command::new("gh.exe")
        .current_dir(project)
        .args(args)
        .args(["--repo", &format!("github.com/{repo}")])
        .env("GH_PROMPT_DISABLED", "1")
        .env_remove("GH_DEBUG")
        .creation_flags(0x08000000)
        .stdin(if body.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "GitHub CLI (gh) is needed to use pull requests. Install it and sign in with gh auth login.".into()
            } else {
                "GitHub CLI could not start.".to_owned()
            }
        })?;
    // Pipe the text and read the response concurrently.
    let input = body.map(|body| {
        let body = body.as_bytes().to_vec();
        let mut input = child.stdin.take().expect("piped stdin");
        std::thread::spawn(move || input.write_all(&body))
    });
    let stderr = child.stderr.take().expect("piped stderr");
    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.take(32 * 1024).read_to_end(&mut bytes);
        bytes
    });
    let mut bytes = Vec::new();
    const MAX: u64 = 8 * 1024 * 1024;
    let read = child.stdout.take().expect("piped stdout").take(MAX + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > MAX {
        let _ = child.kill();
        let _ = child.wait();
        return Err("The response was too large or could not be read. Open the pull request on GitHub.".into());
    }
    let status = child.wait().map_err(|_| "GitHub CLI did not return a response.")?;
    let errors = errors.join().unwrap_or_default();
    if !status.success() {
        let error = String::from_utf8_lossy(&errors);
        if error.contains("gh auth login") || error.contains("HTTP 401") {
            return Err("Sign in to GitHub CLI with gh auth login first.".into());
        }
        return Err("GitHub CLI could not complete this request. Check your connection, access and branch names. If you submitted a change, refresh before trying again.".into());
    }
    if input.is_some_and(|writer| !matches!(writer.join(), Ok(Ok(())))) {
        return Err("The text could not be passed to GitHub CLI.".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl Pulls {
    fn run(&mut self, ctx: &egui::Context, go: impl FnOnce(&Path, &str) -> Result<Update, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.problem = None;
        self.status = None;
        let (project, repo, ctx) = (self.project.clone(), self.repo.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(go(&project, &repo));
            ctx.request_repaint();
        });
    }

    fn list(&mut self, ctx: &egui::Context) {
        self.run(ctx, |project, repo| {
            let rows = gh(project, repo, &["pr", "list", "--limit", "30", "--json", "number,title,isDraft"], None)?;
            serde_json::from_str(&rows).map(Update::List).map_err(|_| "Could not read the pull request list.".into())
        });
    }

    fn read(&mut self, ctx: &egui::Context, number: u32) {
        self.run(ctx, move |project, repo| {
            let number_text = number.to_string();
            let details = gh(project, repo, &["pr", "view", &number_text, "--json", "title,body,baseRefName,headRefName"], None)?;
            let details = serde_json::from_str(&details).map_err(|_| "Could not read this pull request.")?;
            let patch = gh(project, repo, &["pr", "diff", &number_text, "--color", "never"], None)?;
            let mut rows = patch.lines();
            let mut shown = rows
                .by_ref()
                .take(1200)
                .map(|line| {
                    let end = line.char_indices().nth(600).map_or(line.len(), |(i, _)| i);
                    vriksh_core::secrets::hide_typed(&line[..end])
                })
                .collect::<Vec<_>>()
                .join("\n");
            if rows.next().is_some() {
                shown.push_str("\nMore lines are available on GitHub.");
            }
            Ok(Update::Review(Review { number, details, patch: shown }))
        });
    }

    fn create(&mut self, ctx: &egui::Context) {
        let (head, base, title, body, draft) =
            (self.branch.clone(), self.base.trim().to_owned(), self.title.trim().to_owned(), self.body.clone(), self.draft);
        self.run(ctx, move |project, repo| {
            let mut args = vec!["pr", "create", "--head", &head, "--title", &title, "--body-file", "-"];
            if !base.is_empty() {
                args.extend(["--base", &base]);
            }
            if draft {
                args.push("--draft");
            }
            let result = gh(project, repo, &args, Some(&body))?;
            let prefix = format!("https://github.com/{repo}/pull/");
            let number = result
                .lines()
                .find_map(|line| line.trim().strip_prefix(&prefix)?.parse().ok())
                .ok_or("GitHub CLI returned an unexpected link. Refresh the list before trying again.")?;
            Ok(Update::Created(number))
        });
    }

    fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let update = match pending.try_recv() {
            Ok(update) => update,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("GitHub CLI stopped unexpectedly.".into()),
        };
        self.pending = None;
        match update {
            Ok(Update::List(rows)) => self.rows = rows,
            Ok(Update::Review(review)) => self.review = Some(review),
            Ok(Update::Created(n)) => {
                self.status = Some(format!("Pull request #{n} created."));
                self.creating = false;
                self.title.clear();
                self.body.clear();
            }
            Ok(Update::Reviewed) => {
                self.status = Some("Review sent.".into());
                self.feedback.clear();
            }
            Err(error) => self.problem = Some(error),
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        let ready = self.pending.is_none();
        if !ready {
            ui.horizontal(|ui| {
                ui.add(look::Spinner(14.));
                ui.label("Waiting for GitHub");
            });
        }
        if let Some(status) = &self.status {
            ui.label(status);
        }
        if let Some(error) = &self.problem {
            ui.add(Label::new(error).wrap());
        }
        if self.creating {
            ui.label(format!("From {}", self.branch));
            ui.add(controls::field(&mut self.base, "Base branch (default if blank)").char_limit(200));
            ui.add(controls::field(&mut self.title, "Title").char_limit(200));
            ui.add(egui::TextEdit::multiline(&mut self.body).hint_text("Description").char_limit(8000).desired_width(f32::INFINITY));
            ui.checkbox(&mut self.draft, "Draft on GitHub");
            let safe = [&self.title, &self.body].iter().all(|text| !vriksh_core::secrets::surely_holds_one(text));
            ui.horizontal(|ui| {
                if ui.add_enabled(ready && safe && !self.title.trim().is_empty(), look::primary("Create on GitHub")).clicked() {
                    self.create(ui.ctx());
                }
                if ui.add_enabled(ready, Button::new("Back")).clicked() {
                    self.creating = false;
                }
            });
            ui.label(RichText::new("Push this branch before creating the pull request.").color(dim()));
        } else if let Some(review) = &self.review {
            let number = review.number;
            ui.horizontal(|ui| {
                ui.hyperlink_to(format!("#{number} on GitHub"), format!("https://github.com/{}/pull/{number}", self.repo));
                if ui.add_enabled(ready, Button::new("Back")).clicked() {
                    self.review = None;
                }
            });
            if let Some(review) = &self.review {
                ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 380.).max(100.)).overlay(ui, |ui| {
                    ui.label(RichText::new(&review.details.title).strong());
                    ui.label(RichText::new(format!("{} into {}", review.details.head, review.details.base)).color(dim()));
                    ui.add(Label::new(vriksh_core::secrets::hide_typed(&review.details.body)).wrap().selectable(true));
                    ui.separator();
                    let mut patch = egui::text::LayoutJob::default();
                    let font = egui::TextStyle::Monospace.resolve(ui.style());
                    for line in review.patch.split_inclusive('\n') {
                        let sign = if line.starts_with('+') {
                            vriksh_core::snapshots::Sign::Added
                        } else if line.starts_with('-') {
                            vriksh_core::snapshots::Sign::Removed
                        } else {
                            vriksh_core::snapshots::Sign::Same
                        };
                        patch.append(line, 0., egui::TextFormat { font_id: font.clone(), color: files::diff_style(sign).1, ..Default::default() });
                    }
                    ui.add(Label::new(patch).wrap().selectable(true));
                });
                ui.add(
                    egui::TextEdit::multiline(&mut self.feedback)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .char_limit(8000)
                        .hint_text("Review comment"),
                );
                let safe = !vriksh_core::secrets::surely_holds_one(&self.feedback);
                let mut review_as = None;
                ui.horizontal_wrapped(|ui| {
                    let written = !self.feedback.trim().is_empty();
                    for (label, flag, needs_comment) in [
                        ("Post review comment", "--comment", true),
                        ("Approve on GitHub", "--approve", false),
                        ("Request changes", "--request-changes", true),
                    ] {
                        if ui.add_enabled(ready && safe && (!needs_comment || written), Button::new(label)).clicked() {
                            review_as = Some(flag);
                        }
                    }
                });
                if let Some(flag) = review_as {
                    let feedback = self.feedback.trim().to_owned();
                    self.run(ui.ctx(), move |project, repo| {
                        let number = number.to_string();
                        let mut args = vec!["pr", "review", &number, flag];
                        if !feedback.is_empty() {
                            args.extend(["--body-file", "-"]);
                        }
                        gh(project, repo, &args, (!feedback.is_empty()).then_some(feedback.as_str()))?;
                        Ok(Update::Reviewed)
                    });
                }
            }
        } else {
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, Button::new("Refresh")).clicked() {
                    self.list(ui.ctx());
                }
                if ui.add_enabled(ready && !self.branch.is_empty(), Button::new("New pull request")).clicked() {
                    self.creating = true;
                }
            });
            if ready && self.rows.is_empty() && self.problem.is_none() {
                ui.label("No open pull requests.");
            }
            let mut pick = None;
            ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 250.).max(100.)).overlay(ui, |ui| {
                for row in &self.rows {
                    let draft = if row.draft { " · Draft" } else { "" };
                    if ui.add_enabled(ready, Button::new(format!("#{} {}{draft}", row.number, row.title)).wrap()).clicked() {
                        pick = Some(row.number);
                    }
                }
            });
            if let Some(number) = pick {
                self.read(ui.ctx(), number);
            }
        }
    }
}

impl Pulls {
    fn new(project: &Path, repo: String, branch: String) -> Self {
        Self {
            repo,
            project: project.into(),
            branch,
            rows: Vec::new(),
            review: None,
            pending: None,
            problem: None,
            status: None,
            creating: false,
            base: String::new(),
            title: String::new(),
            body: String::new(),
            draft: true,
            feedback: String::new(),
        }
    }
}

impl VrikshApp {
    pub(super) fn open_pulls(&mut self, project: &Path, repo: String, branch: String) {
        let mut pulls = Pulls::new(project, repo, branch);
        pulls.list(&self.ctx);
        self.pull_requests = Some(pulls);
    }

    pub(super) fn pull_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut pulls) = self.pull_requests.take() else { return };
        pulls.poll();
        let modal = egui::Modal::new(egui::Id::unique("pull requests")).frame(Frame::popup(&ctx.global_style()).inner_margin(16)).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 90.).clamp(240., 660.));
            ui.heading("Pull requests");
            ui.label(RichText::new(&pulls.repo).color(dim()));
            pulls.show(ui);
            ui.button("Close").clicked()
        });
        if !modal.inner {
            self.pull_requests = Some(pulls);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::step_five_tests::{sample, shot};
    use egui_kittest::kittest::Queryable;

    #[test]
    fn pull_request_list_and_create_form() {
        assert_eq!(repository("https://github.com/garden/tools"), Some("garden/tools"));
        assert!(repository("https://github.com/garden/tools/extra").is_none());
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().to_owned();
        let mut h = sample(folder.path(), move |app| {
            let mut pulls = Pulls::new(&project, "garden/tools".into(), "planting".into());
            pulls.rows.push(Pull { number: 7, title: "Plant the peas".into(), draft: true });
            app.pull_requests = Some(pulls);
        });
        h.get_by_label("#7 Plant the peas · Draft");
        shot(&mut h, "pull-requests");
        h.get_by_label("New pull request").click();
        h.run_steps(6);
        h.get_by_label("Create on GitHub");
        shot(&mut h, "pull-create");
        let app = h.state_mut().as_mut().unwrap();
        let pulls = app.pull_requests.as_mut().unwrap();
        pulls.creating = false;
        pulls.review = Some(Review {
            number: 7,
            details: Details {
                title: "Plant the peas".into(),
                body: "Plant before the last frost.".into(),
                base: "main".into(),
                head: "planting".into(),
            },
            patch: "diff --git a/garden.txt b/garden.txt\n-Wait until June\n+Plant the peas in March".into(),
        });
        h.run_steps(6);
        h.get_by_label("Post review comment");
        shot(&mut h, "pull-review");
    }
}
