//! Pictures of the first start, of connecting an agent and of the Accounts menu, with stand-in agents and made-up names.
//!
//! look_add <picture folder>

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use vriksh_app::backdrop::{sample, Area};
    use vriksh_app::{app::VrikshApp, glass::Glass, install, look, programs::Programs};
    use vriksh_core::agent::AgentKind;
    use egui_kittest::{kittest::Queryable, Harness};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    type Window = Harness<'static, Option<VrikshApp>>;
    const SIZE: [f32; 2] = [1180.0, 780.0];
    const SCALE: f32 = 2.0;
    // Only what the pictures are about, and nothing of the PC they are made on.
    for name in AgentKind::ALL.into_iter().flat_map(vriksh_core::agent::left_out) {
        std::env::remove_var(name);
    }
    let folder = std::path::absolute(std::env::args().nth(1).expect("a folder for the pictures")).unwrap();
    let work = folder.join(format!("made-up-{}", std::process::id()));
    let tools = work.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let built = std::env::current_exe().unwrap();
    let find = |name: &str| built.ancestors().map(|a| a.join(name)).find(|p| p.is_file()).expect("build the stand-ins first");
    let make = |kind: AgentKind, version: &str| -> PathBuf {
        let program = tools.join(format!("{}.exe", kind.id()));
        std::fs::copy(find(match kind {
            AgentKind::Codex => "fake-codex.exe",
            AgentKind::Grok => "fake-grok.exe",
            _ => "fake-agent.exe",
        }), &program).unwrap();
        std::fs::write(program.with_extension("version"), version).unwrap();
        std::fs::write(program.with_extension("account"), "maya@example.com").unwrap();
        program
    };
    let (claude, codex, opencode) = (make(AgentKind::Claude, "2.1.358"), make(AgentKind::Codex, "0.180.0"), make(AgentKind::OpenCode, "1.18.13"));
    let grok = make(AgentKind::Grok, "1.0.116");
    let desk = work.join("desk.png");
    image::RgbImage::from_fn(640, 400, |x, y| {
        let (x, y) = (x as f32 / 640.0, y as f32 / 400.0);
        image::Rgb([0.1 + 0.8 * x * y, 0.15 + 0.4 * (1.0 - x) * y, 0.5 + 0.4 * (1.0 - y)].map(|c| (c * 255.0) as u8))
    })
    .save(&desk)
    .unwrap();
    let open = |name: &str, programs: Programs| -> Window {
        let data = work.join(name);
        std::fs::create_dir_all(&data).unwrap();
        let programs = Programs { data: Some(data.clone()), sources: install::sources(), ..programs };
        let (desk, mut ready) = (desk.clone(), false);
        let mut h = Harness::builder().with_size(SIZE).with_pixels_per_point(SCALE).allow_missing_glyphs().wgpu().build_ui_state(
            move |ui, app: &mut Option<VrikshApp>| {
                if !std::mem::replace(&mut ready, true) {
                    look::apply(ui.ctx());
                    egui_extras::install_image_loaders(ui.ctx());
                    return;
                }
                app.get_or_insert_with(|| {
                    let area = Area { x: 0.0, y: 0.0, w: SIZE[0] * SCALE, h: SIZE[1] * SCALE };
                    let glass = Glass::over(ui.ctx(), sample(&desk, area).unwrap(), area);
                    VrikshApp::new(ui.ctx(), &data.join("chats.db"), programs.clone(), glass).unwrap()
                })
                .draw(ui);
            },
            None,
        );
        h.run_steps(6);
        h
    };
    let shot = |h: &mut Window, name: &str| {
        h.run_steps(12);
        h.render().unwrap().save(folder.join(format!("{name}.png"))).unwrap();
    };
    let see = |h: &mut Window, words: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        while h.query_all_by_label_contains(words).next().is_none() {
            assert!(Instant::now() < end, "waited too long for “{words}”");
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        h.run_steps(4);
    };
    let click = |h: &mut Window, label: &str| {
        see(h, label);
        h.get_by_label(label).click();
        h.run_steps(4);
    };

    // A PC with nothing at all, and one with two agents.
    let mut h = open("nothing", Programs::default());
    see(&mut h, "Connect your first agent");
    shot(&mut h, "add-1-first-start-nothing");
    drop(h);
    let mut h = open("start", Programs { claude: Some(claude.clone()), codex: Some(codex.clone()), ..Programs::default() });
    see(&mut h, "Codex found");
    std::thread::sleep(Duration::from_millis(400));
    shot(&mut h, "add-1-first-start");
    click(&mut h, "Add agent");
    shot(&mut h, "add-2-list");
    click(&mut h, "OpenCode");
    shot(&mut h, "add-3-install");
    h.state_mut().as_mut().unwrap().pretend_loading(23_400_000);
    h.run_steps(4);
    shot(&mut h, "add-4-installing");
    drop(h);

    let mut h = open("all", Programs { claude: Some(claude), codex: Some(codex), opencode: Some(opencode), grok: Some(grok), ..Programs::default() });
    let data = work.join("all");
    let finish = |id: &str, email: &str| {
        let home = if id == "codex-1" { data.join("sign-in/usual") } else { data.join("accounts").join(id) };
        std::fs::write(home.join("finish.new"), email).unwrap();
        std::fs::rename(home.join("finish.new"), home.join("finish.txt")).unwrap();
    };
    click(&mut h, "Add Claude Code");
    shot(&mut h, "add-5-which-sign-in");
    std::env::set_var("ANTHROPIC_BASE_URL", "http://127.0.0.1:9");
    click(&mut h, "Back");
    click(&mut h, "Claude Code");
    shot(&mut h, "add-5-windows-settings");
    std::env::remove_var("ANTHROPIC_BASE_URL");
    h.run_steps(4);
    click(&mut h, "Continue");
    click(&mut h, "Continue");
    click(&mut h, "Save");
    click(&mut h, "Done");
    let again = |h: &mut Window, kind: &str| {
        click(h, "Accounts");
        click(h, "Add agent");
        click(h, kind);
    };
    let accounts = [("codex-1", "maya@example.com", "Codex"), ("codex-2", "studio@example.com", "Codex studio"), ("codex-3", "studio@example.com", "Codex spare")];
    for (at, (id, email, name)) in accounts.into_iter().enumerate() {
        again(&mut h, "Codex");
        if at == 1 {
            shot(&mut h, "add-5-second-account");
        }
        click(&mut h, "Continue");
        see(&mut h, "opens its own sign-in");
        if at == 1 {
            shot(&mut h, "add-6-sign-in");
        }
        click(&mut h, "Sign in");
        see(&mut h, "Copy link");
        if at == 1 {
            shot(&mut h, "add-7-signing-in");
        }
        finish(id, email);
        see(&mut h, "Signed in as");
        if at > 0 {
            shot(&mut h, if at == 1 { "add-8-signed-in" } else { "add-8-same-account" });
        }
        click(&mut h, "Continue");
        h.get_by_label("Name").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Name").type_text(name);
        h.run_steps(3);
        if at == 1 {
            shot(&mut h, "add-9-name");
        }
        click(&mut h, "Save");
        if at == 1 {
            shot(&mut h, "add-10-ready");
        }
        click(&mut h, "Done");
    }
    again(&mut h, "OpenCode");
    click(&mut h, "Continue");
    click(&mut h, "Continue");
    click(&mut h, "Save");
    click(&mut h, "Done");
    for at in 1..=2 {
        click(&mut h, "Accounts");
        click(&mut h, "Add agent");
        if at == 1 {
            shot(&mut h, "grok-1-list");
        }
        click(&mut h, "Grok Build (formerly Cursor)");
        shot(&mut h, &format!("grok-2-which-sign-in-{at}"));
        click(&mut h, "Continue");
        if at == 2 {
            see(&mut h, "opens its own sign-in");
            shot(&mut h, "grok-3-sign-in");
            click(&mut h, "Sign in");
            see(&mut h, "opened a window of its own");
            shot(&mut h, "grok-4-signing-in");
            finish("grok-2", "studio@example.com");
        }
        see(&mut h, "Signed in");
        shot(&mut h, &format!("grok-5-signed-in-{at}"));
        click(&mut h, "Continue");
        click(&mut h, "Save");
        shot(&mut h, &format!("grok-6-ready-{at}"));
        click(&mut h, "Done");
    }
    click(&mut h, "Agent");
    shot(&mut h, "grok-7-agent-menu");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    click(&mut h, "Accounts");
    std::thread::sleep(Duration::from_millis(500));
    see(&mut h, "studio@example.com");
    shot(&mut h, "accounts-five");
    click(&mut h, "Options for Codex studio");
    shot(&mut h, "accounts-options");
    click(&mut h, "Rename");
    shot(&mut h, "accounts-rename");
    click(&mut h, "Cancel");
    click(&mut h, "Accounts");
    click(&mut h, "Options for Codex studio");
    click(&mut h, "Remove");
    shot(&mut h, "accounts-remove");
    click(&mut h, "Cancel");
    click(&mut h, "Agent");
    click(&mut h, "Codex");
    shot(&mut h, "agent-menu-five");
    drop(h);
    let _ = std::fs::remove_dir_all(&work);
}
