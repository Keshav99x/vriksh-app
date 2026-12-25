//! vriksh-probe <claude|codex|opencode|grok> <program> <empty folder> [model] [effort] [codex setting]
//!
//! Sends four very short live prompts, so it uses a little of the account's limits.

#[cfg(windows)]
mod live;

fn main() {
    #[cfg(windows)]
    std::process::exit(live::run());
    #[cfg(not(windows))]
    eprintln!("The connection test runs on Windows only.");
}
