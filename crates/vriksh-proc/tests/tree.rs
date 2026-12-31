#![cfg(windows)]
use vriksh_proc::AgentProcess;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// A shell that starts a long-running child, like an agent running a command.
fn tree() -> (AgentProcess, u32) {
    let script = "$p = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -NoNewWindow -RedirectStandardOutput NUL; [Console]::Out.WriteLine(\"pid $($p.Id)\"); Wait-Process -Id $p.Id";
    let mut p = AgentProcess::spawn(
        Command::new("powershell.exe").args(["-NoProfile", "-Command", script]).stdin(Stdio::null()).stdout(Stdio::piped()),
    )
    .unwrap();
    let out = BufReader::new(p.child.stdout.take().unwrap());
    let pid = out.lines().map_while(Result::ok).find_map(|l| l.trim().strip_prefix("pid ")?.parse().ok()).expect("child pid");
    (p, pid)
}

fn running(pid: u32) -> bool {
    let o = Command::new("tasklist").args(["/NH", "/FI", &format!("PID eq {pid}")]).output().unwrap();
    String::from_utf8_lossy(&o.stdout).contains(&pid.to_string())
}

fn gone(pid: u32) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if !running(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn stop_ends_grandchildren() {
    let (mut p, pid) = tree();
    assert!(running(pid));
    assert!(p.active().unwrap() >= 2);
    let (_, job) = tree().0.into_parts();
    let now = SystemTime::now();
    assert!(job.started_after(now - Duration::from_secs(60)).unwrap() >= 1);
    assert_eq!(job.started_after(now + Duration::from_secs(1)).unwrap(), 0);
    p.stop().unwrap();
    assert!(gone(pid));
    assert_eq!(p.active().unwrap(), 0);
}

#[test]
fn drop_ends_grandchildren() {
    let (p, pid) = tree();
    assert!(running(pid));
    drop(p);
    assert!(gone(pid));
}
