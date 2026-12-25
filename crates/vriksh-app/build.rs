//! Puts the icon and the name into the program, for File Explorer, the taskbar and Task Manager.

const ICON: &str = "../../assets/logo/vriksh.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut about = winresource::WindowsResource::new();
        about.set_icon_with_id(ICON, "1").set("ProductName", "Vriksh").set("FileDescription", "Vriksh");
        about.compile().expect("the icon could not be put into the program");
    }
}
