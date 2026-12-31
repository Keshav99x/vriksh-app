//! Runs an agent program inside a Windows Job Object. Closing the job ends the program and every
//! process it started, including when Vriksh itself crashes.
#![cfg(windows)]

use std::collections::HashMap;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::*;

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The job that holds a program and everything it starts. Dropping it ends them all.
pub struct Job {
    handle: OwnedHandle,
    /// The program that it was made for.
    first: u32,
}

impl Job {
    fn new() -> io::Result<Job> {
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job { handle: OwnedHandle::from_raw_handle(h), first: 0 };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            check(SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ))?;
            Ok(job)
        }
    }

    /// Holds a program that runs already, with everything that it starts from now on.
    pub fn around(pid: u32) -> io::Result<Job> {
        let mut job = Job::new()?;
        job.first = pid;
        unsafe {
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let h = OwnedHandle::from_raw_handle(h);
            check(AssignProcessToJobObject(job.handle.as_raw_handle(), h.as_raw_handle()))?;
        }
        Ok(job)
    }

    /// Ends everything in the job at once.
    pub fn end(&self) -> io::Result<()> {
        unsafe { check(TerminateJobObject(self.handle.as_raw_handle(), 1)) }
    }

    /// How many processes in the job were started for work after this time and still run. The program itself does not count, and
    /// neither do its own helpers, see [`works`].
    pub fn started_after(&self, time: SystemTime) -> io::Result<usize> {
        // The first two are the counts, and with many processes the list is longer.
        let mut list = vec![0_usize; 64];
        loop {
            let size = u32::try_from(size_of_val(list.as_slice())).map_err(io::Error::other)?;
            let read = unsafe { check(QueryInformationJobObject(self.handle.as_raw_handle(), JobObjectBasicProcessIdList, list.as_mut_ptr().cast(), size, std::ptr::null_mut())) };
            match read {
                Ok(()) => break,
                Err(error) if error.raw_os_error() == Some(ERROR_MORE_DATA as i32) && list.len() < 65_536 => list = vec![0; list.len() * 4],
                Err(error) => return Err(error),
            }
        }
        let ids = list.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
        // SAFETY: Windows has filled in the count, and no more ids than there is room for.
        let ids = unsafe { std::slice::from_raw_parts((&raw const (*ids).ProcessIdList).cast::<usize>(), (*ids).NumberOfProcessIdsInList as usize) };
        let (all, mut inside) = (parents()?, HashMap::new());
        for id in ids.iter().map(|id| u32::try_from(*id).unwrap_or_default()) {
            if let Some(at) = started(id)? {
                let (parent, name) = all.get(&id).cloned().unwrap_or_default();
                inside.insert(id, One { at, parent, name });
            }
        }
        Ok(inside.keys().filter(|id| works(&inside, self.first, **id, time)).count())
    }

    /// How many processes in the job are still running.
    pub fn active(&self) -> io::Result<u32> {
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            check(QueryInformationJobObject(
                self.handle.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            ))?;
            Ok(info.ActiveProcesses)
        }
    }
}

/// A process in a job.
struct One {
    at: SystemTime,
    parent: u32,
    name: String,
}

/// These come with the first command of an agent and stay until it ends. The commands that they run have processes of their own.
const HELPERS: [&str; 2] = ["conhost.exe", "codex-code-mode-host.exe"];
/// A tool server is often started by a small program, such as npx, which needs a few seconds before it starts the server itself.
const BEGINS: Duration = Duration::from_secs(30);

/// Whether a process does work that was begun after this time. What the program started before, such as its tool servers, does
/// not count, and neither does what they needed for their own start.
fn works(inside: &HashMap<u32, One>, first: u32, id: u32, time: SystemTime) -> bool {
    let (mut id, mut steps) = (id, 0);
    while let Some(one) = inside.get(&id).filter(|_| id != first) {
        if one.at <= time || steps == 0 && HELPERS.iter().any(|name| one.name.eq_ignore_ascii_case(name)) {
            return false;
        }
        // Windows gives the number of an ended process to a new one, which is then younger than its "child".
        let near = |parent: &&One| one.at.duration_since(parent.at).is_ok_and(|later| later < BEGINS);
        if one.parent == first || inside.get(&one.parent).filter(near).is_none() || steps > 100 {
            return true;
        }
        (id, steps) = (one.parent, steps + 1);
    }
    false
}

/// All processes of this PC, with the one that started each and the name of its file.
fn parents() -> io::Result<HashMap<u32, (u32, String)>> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snap = OwnedHandle::from_raw_handle(snap);
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut all = HashMap::new();
        let mut more = Process32FirstW(snap.as_raw_handle(), &mut p);
        while more != 0 {
            let end = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            all.insert(p.th32ProcessID, (p.th32ParentProcessID, String::from_utf16_lossy(&p.szExeFile[..end])));
            more = Process32NextW(snap.as_raw_handle(), &mut p);
        }
        Ok(all)
    }
}

/// When a process was started. `None` if it is gone.
fn started(pid: u32) -> io::Result<Option<SystemTime>> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) { Ok(None) } else { Err(error) };
        }
        let h = OwnedHandle::from_raw_handle(h);
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let [at, ended, kernel, user] = &mut times;
        check(GetProcessTimes(h.as_raw_handle(), at, ended, kernel, user))?;
        // In parts of 100 nanoseconds since the year 1601.
        let since = (u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime)).saturating_sub(116_444_736_000_000_000);
        Ok(Some(SystemTime::UNIX_EPOCH + Duration::from_nanos(since.saturating_mul(100))))
    }
}

/// A running agent. Dropping it stops the whole process tree.
pub struct AgentProcess {
    pub child: Child,
    job: Job,
}

impl AgentProcess {
    /// Starts `cmd` with no console window. It joins the job before its first instruction runs, so
    /// nothing it starts can escape.
    pub fn spawn(cmd: &mut Command) -> io::Result<AgentProcess> {
        let mut job = Job::new()?;
        let mut child = cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn()?;
        job.first = child.id();
        let started = unsafe { check(AssignProcessToJobObject(job.handle.as_raw_handle(), child.as_raw_handle())) }
            .and_then(|_| resume(child.id()));
        if let Err(e) = started {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok(AgentProcess { child, job })
    }

    /// How many processes of the tree are still running.
    pub fn active(&self) -> io::Result<u32> {
        self.job.active()
    }

    /// Ends the whole tree at once and waits for the main process.
    pub fn stop(&mut self) -> io::Result<ExitStatus> {
        self.job.end()?;
        self.child.wait()
    }

    /// The program and its job, for a caller that waits and stops on different threads.
    pub fn into_parts(self) -> (Child, Job) {
        (self.child, self.job)
    }
}

/// Lets a process started with CREATE_SUSPENDED run.
fn resume(pid: u32) -> io::Result<()> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snap = OwnedHandle::from_raw_handle(snap);
        let mut t: THREADENTRY32 = std::mem::zeroed();
        t.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut found = false;
        let mut more = Thread32First(snap.as_raw_handle(), &mut t);
        while more != 0 {
            if t.th32OwnerProcessID == pid {
                let h = OpenThread(THREAD_SUSPEND_RESUME, 0, t.th32ThreadID);
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let h = OwnedHandle::from_raw_handle(h);
                if ResumeThread(h.as_raw_handle()) == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                found = true;
            }
            more = Thread32Next(snap.as_raw_handle(), &mut t);
        }
        if found { Ok(()) } else { Err(io::Error::other("the new process has no thread to start")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_work_counts() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        // Number, seconds after the start, parent, name. The first answer comes after 5 seconds.
        let all = [
            (1, 0, 0, "claude.exe"),
            (2, 1, 1, "cmd.exe"),
            (3, 8, 2, "cmd.exe"),
            (4, 9, 3, "node.exe"),
            (5, 20, 1, "codex-code-mode-host.exe"),
            (6, 20, 5, "conhost.exe"),
            (7, 21, 5, "pwsh.exe"),
            (8, 60, 1, "bash.exe"),
            (9, 61, 8, "ping.exe"),
            (10, 300, 4, "chrome.exe"),
            (11, 40, 99, "left.exe"),
        ];
        let inside = all.map(|(id, at, parent, name): (u32, u64, u32, &str)| (id, One { at: start + Duration::from_secs(at), parent, name: name.into() }));
        let inside = HashMap::from(inside);
        let mut work: Vec<u32> = inside.keys().copied().filter(|id| works(&inside, 1, *id, start + Duration::from_secs(5))).collect();
        work.sort_unstable();
        // Not the tool server that began slowly, nor Codex's own helper. But the command in that helper, a browser that a tool
        // server opened later, and what lost the program that started it.
        assert_eq!(work, [7, 8, 9, 10, 11]);
    }
}
