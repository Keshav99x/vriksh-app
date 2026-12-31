use super::*;
use egui_kittest::Harness;

pub(super) fn sample(folder: &Path, init: impl FnOnce(&mut VrikshApp) + 'static) -> Harness<'static, Option<VrikshApp>> {
    let folder = folder.to_owned();
    let mut init = Some(init);
    let mut ready = false;
    let mut h = Harness::builder().with_size([1280., 820.]).allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<VrikshApp>| {
            if !std::mem::replace(&mut ready, true) {
                look::apply(ui.ctx());
                egui_extras::install_image_loaders(ui.ctx());
                return;
            }
            let a = app.get_or_insert_with(|| {
                let chats = folder.join("chats.db");
                let programs = Programs { data: Some(folder.clone()), ..Programs::default() };
                Store::open(&chats).unwrap().add_first_five().unwrap();
                VrikshApp::new(ui.ctx(), &chats, programs, Default::default()).unwrap()
            });
            if let Some(init) = init.take() {
                init(a);
            }
            a.draw(ui);
        },
        None,
    );
    h.run_steps(15);
    h
}

pub(super) fn shot(h: &mut Harness<'_, Option<VrikshApp>>, name: &str) {
    if let Some(folder) = std::env::var_os("SHOTS") {
        h.run_steps(20);
        h.render().unwrap().save(PathBuf::from(folder).join(format!("{name}.png"))).unwrap();
    }
}
