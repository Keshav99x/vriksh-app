#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> eframe::Result {
    use vriksh_app::{app::VrikshApp, background, glass, look, programs, update};
    // The app starts itself like this to read documents, so that a bad file cannot take the window down.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [mode, project, model] = args.as_slice() {
        if mode == vriksh_app::tab::reading::READ_ONE {
            std::process::exit(vriksh_app::tab::reading::read_one(project.as_ref(), model.as_ref()));
        }
        if mode == vriksh_app::find::READ {
            std::process::exit(vriksh_app::find::read_documents(project.as_ref(), model.as_ref()));
        }
    }
    let say = |level, text: &str| rfd::MessageDialog::new().set_title("Vriksh").set_level(level).set_description(text).show();
    // A new version was started by the one before, which waits until it hears that this one runs.
    let started = match args.as_slice() {
        [mode, file] if mode == update::STARTED => Some(std::path::PathBuf::from(file)),
        _ => None,
    };
    let folder = programs::data_folder();
    if started.is_none() && background::show_running(&folder) {
        return Ok(());
    }
    if let (None, Ok(app)) = (&started, std::env::current_exe()) {
        match update::take(&app, &folder, update::PATIENCE) {
            update::Taken::Nothing => {}
            update::Taken::Runs => return Ok(()),
            update::Taken::Not(why) => drop(say(rfd::MessageLevel::Warning, &why)),
        }
    }
    match programs::take_over() {
        Ok(None) => {}
        Ok(Some(note)) => drop(say(rfd::MessageLevel::Info, &note)),
        Err(problem) => {
            say(rfd::MessageLevel::Error, &format!("Vriksh did not start, and nothing was changed.\n\n{problem}"));
            return Ok(());
        }
    }
    // A new version may take that long until its window is there, and then it answers.
    let held = match update::alone(&folder, started.is_some(), update::PATIENCE + std::time::Duration::from_secs(10), || background::show_running(&folder)) {
        update::Alone::Yes(held) => held,
        update::Alone::Shown => return Ok(()),
        update::Alone::Silent => {
            say(rfd::MessageLevel::Warning, "Vriksh is already open, but it does not answer. Wait a moment and try again, or end Vriksh.exe in the Task Manager first.");
            return Ok(());
        }
    };
    if let Ok(app) = std::env::current_exe() {
        update::tell_windows(&app);
    }
    let outside = background::Real::start(&folder);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_title("Vriksh")
            // Empty, so that no other icon is put over the one in the program. See `glass::show_icon`.
            .with_icon(egui::IconData::default())
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([760.0, 480.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    let ended = eframe::run_native(
        "Vriksh",
        options,
        Box::new(|cc| {
            look::apply(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let glass = glass::Glass::of(cc, &cc.egui_ctx);
            std::fs::create_dir_all(&folder)?;
            let mut app = VrikshApp::new(&cc.egui_ctx, &folder.join("chats.db"), programs::Programs::find(), glass)?;
            app.started = started;
            app.held = held;
            if let Some(outside) = outside {
                outside.wake(&cc.egui_ctx);
                app.outside = Some(Box::new(outside));
            }
            Ok(Box::new(app))
        }),
    );
    // There is no console to read it in.
    if let Err(error) = &ended {
        let drawing = matches!(error, eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..) | eframe::Error::OpenGL(_));
        let hint = if drawing { "\n\nVriksh needs a graphics driver with OpenGL 2 or newer. A new driver from the maker of the graphics card often helps." } else { "" };
        let text = format!("Vriksh could not start, and nothing was changed.\n\n{error}{hint}");
        say(rfd::MessageLevel::Error, &text);
    }
    ended
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Vriksh runs on Windows only.");
}
