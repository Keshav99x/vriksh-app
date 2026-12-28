//! Tries a real program of an agent with the stand-in for the model: `try_agent codex path\to\codex.exe [mode] [setting of Codex]…`. It uses no account.

use std::sync::atomic::AtomicBool;
use vriksh_core::agent::AgentKind;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind = AgentKind::from_id(&args[0]).expect("claude, codex, opencode or grok");
    let folder = tempfile::tempdir().unwrap();
    let begun = std::time::Instant::now();
    #[cfg(windows)]
    let spawner = vriksh_core::session::Jobs;
    #[cfg(unix)]
    let spawner = groups::Groups;
    let mode = args.get(2).map_or(vriksh_core::trial::asking(kind), String::as_str);
    let own: Vec<&str> = args.iter().skip(3).map(String::as_str).collect();
    let tried = vriksh_core::trial::run_in(kind, mode, args[1].as_ref(), folder.path(), &own, &spawner, &AtomicBool::new(false));
    println!("{} {mode} in {:.1} s: {tried:?}", kind.name(), begun.elapsed().as_secs_f32());
}

#[cfg(unix)]
mod groups {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};
    use vriksh_core::session::{Spawner, Tree};

    pub struct Groups;
    struct Group(u32);

    impl Spawner for Groups {
        fn spawn(&self, command: &mut Command) -> std::io::Result<(Child, Box<dyn Tree>)> {
            let child = command.process_group(0).spawn()?;
            let group = Group(child.id());
            Ok((child, Box::new(group)))
        }
    }

    impl Tree for Group {
        fn end(&self) {
            let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", self.0)]).output();
        }
    }
}
