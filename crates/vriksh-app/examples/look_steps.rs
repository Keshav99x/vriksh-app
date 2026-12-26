//! Draws the section with the steps of an agent, what was saved, and the question about a project.md, with made-up words.
//!
//! look_steps <picture folder> [scale: 1.5 stands for 150%]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::{app::VrikshApp, look, programs::Programs};
    use vriksh_core::agent::*;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;

    let folder = PathBuf::from(std::env::args().nth(1).expect("a folder for the pictures"));
    let scale: f32 = std::env::args().nth(2).map_or(1.0, |n| n.parse().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let data = tempfile::tempdir().unwrap();
    let nowhere = || Some(PathBuf::from("made-up/agent.exe"));
    let programs = Programs { claude: nowhere(), codex: nowhere(), opencode: nowhere(), memory: Some(data.path().join("memory")), ..Programs::default() };
    let open = || {
        let (chats, programs, mut ready) = (data.path().join("chats.db"), programs.clone(), false);
        let mut h = Harness::builder().with_size([1180.0, 780.0]).with_pixels_per_point(scale).with_render_cursor(false).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    vriksh_core::store::Store::open(&chats).unwrap().add_first_five().unwrap();
                    VrikshApp::new(ui.ctx(), &chats, programs.clone(), Default::default()).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(4);
        h
    };
    let mut h = open();
    let percent = (scale * 100.0) as u32;
    let shot = |h: &mut Harness<'static, Option<VrikshApp>>, what: &str| h.render().unwrap().save(folder.join(format!("{what}-{percent}.png"))).unwrap();
    // Made before, so that no picture has the name of a real folder.
    std::fs::create_dir(data.path().join("memory")).unwrap();
    let project = data.path().join("bird-table");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("project.md"), "# Bird table\n\nPlans and wood list.\n").unwrap();
    let tell = |h: &mut Harness<'static, Option<VrikshApp>>, event: Event| {
        let a = h.state_mut().as_mut().unwrap();
        a.tabs[0].apply(&a.store, event);
        a.tabs[0].problem = None;
        h.run_steps(3);
    };
    let click = |h: &mut Harness<'static, Option<VrikshApp>>, label: &str| {
        h.get_by_label(label).click();
        h.run_steps(30);
        // Without the light of the pointer.
        h.hover_at(egui::pos2(700.0, 20.0));
        h.run_steps(30);
    };
    let command = |n: usize, what: &str, status| Event::Tool { item: format!("t{n}"), title: "Run a command".into(), detail: format!("\"C:\\\\Program Files\\\\PowerShell\\\\pwsh.exe\" -Command '{what}'"), status };
    let a = h.state_mut().as_mut().unwrap();
    a.tabs[0].chat.project = project.display().to_string();
    a.tabs[0].sent(&a.store, "Add a roof to the plan, and use only oak from now on".into());
    tell(&mut h, Event::Text { item: "a".into(), delta: "I will look at the plan first.".into() });
    let all = ["Get-ChildItem -Force", "git status --short", "Get-Content plan.md", "Get-Content wood.csv", "rg -n roof ."];
    for (n, what) in all.into_iter().enumerate() {
        tell(&mut h, command(n, what, ToolStatus::Running));
        if n + 1 < all.len() {
            let mut done = command(n, what, if n == 1 { ToolStatus::Failed } else { ToolStatus::Done });
            if let (Event::Tool { detail, .. }, true) = (&mut done, n == 1) {
                detail.push_str("\n\nfatal: not a git repository");
            }
            tell(&mut h, done);
        }
    }
    h.run_steps(30);
    shot(&mut h, "steps-running");
    tell(&mut h, command(4, all[4], ToolStatus::Done));
    tell(&mut h, Event::Tool { item: "e".into(), title: "Change a file".into(), detail: "plan.md\n- No roof\n+ A roof of oak".into(), status: ToolStatus::Done });
    let ask = Ask::Permission { title: "Run a command".into(), detail: "Remove-Item old-plan.md".into(), reason: "The new plan takes its place.".into(), can_remember: true };
    tell(&mut h, Event::Ask { id: "q".into(), ask });
    h.run_steps(30);
    shot(&mut h, "steps-question");
    tell(&mut h, Event::AskWithdrawn { id: "q".into() });
    let ask = Ask::Permission { title: "Run a command".into(), detail: "curl https://birds.example/plan --header \"Authorization: Bearer made-up-4711\"".into(), reason: "It puts the plan online.".into(), can_remember: false };
    tell(&mut h, Event::Ask { id: "k".into(), ask });
    h.run_steps(30);
    shot(&mut h, "key-hidden");
    click(&mut h, "Show");
    shot(&mut h, "key-shown");
    tell(&mut h, Event::AskWithdrawn { id: "k".into() });
    let reply = "The plan has a roof now, all of it in oak.\n```vriksh-notes\n{\"why\": \"decision\", \"facts\": {\"Goal\": \"A bird table for the garden\", \"Wood\": \"Oak\"}, \"state\": \"The plan has a roof. The wood list is next.\", \"preferences\": [\"Only oak\"], \"changes\": [\"A roof in plan.md\"]}\n```";
    tell(&mut h, Event::Text { item: "b".into(), delta: reply.into() });
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(30);
    shot(&mut h, "steps-whose-page");
    click(&mut h, "Add below");
    shot(&mut h, "steps-closed");
    let whole = "Ran 5 commands, edited 1 file, 1 failed";
    click(&mut h, whole);
    click(&mut h, "git status --short");
    shot(&mut h, "steps-open");
    click(&mut h, whole);
    click(&mut h, "Saved to project.md");
    shot(&mut h, "steps-saved");
    h.state_mut().as_mut().unwrap().new_version = Some(true);
    h.run_steps(30);
    shot(&mut h, "new-version");
    h.state_mut().as_mut().unwrap().new_version = None;
    let page = std::fs::read_to_string(project.join("project.md")).unwrap();
    std::fs::write(project.join("project.md"), format!("{}\n{page}", "A long line about the wood and the tools.\n".repeat(90))).unwrap();
    h.state_mut().as_mut().unwrap().tabs[0].look_at_length();
    h.run_steps(30);
    shot(&mut h, "page-long");
    click(&mut h, "Move old text to context.md");
    shot(&mut h, "page-moved");
    let a = h.state_mut().as_mut().unwrap();
    a.new_version = Some(false);
    a.tabs[0].sent(&a.store, "Remember that my workshop is only open on Saturdays".into());
    let reply = "Vriksh will ask you below whether to keep that.\n```vriksh-notes\n{\"why\": \"asked\", \"about_me\": [\"The workshop is only open on Saturdays\"]}\n```";
    tell(&mut h, Event::Text { item: "c".into(), delta: reply.into() });
    tell(&mut h, Event::TurnEnded { outcome: Outcome::Finished, message: String::new() });
    h.run_steps(30);
    shot(&mut h, "steps-fact");
}
