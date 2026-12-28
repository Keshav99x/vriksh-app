//! Runs an agent program inside a Windows Job Object. Closing the job ends the program and every
//! process it started, including when Vriksh itself crashes.
#![cfg(windows)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::*;

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The job that holds a program and everything it starts. Dropping it ends them all.
pub struct Job(OwnedHandle);

impl Job {
    fn new() -> io::Result<Job> {
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(OwnedHandle::from_raw_handle(h));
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
        let job = Job::new()?;
        unsafe {
            let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let h = OwnedHandle::from_raw_handle(h);
            check(AssignProcessToJobObject(job.0.as_raw_handle(), h.as_raw_handle()))?;
        }
        Ok(job)
    }

    /// Ends everything in the job at once.
    pub fn end(&self) -> io::Result<()> {
        unsafe { check(TerminateJobObject(self.0.as_raw_handle(), 1)) }
    }

    /// How many processes in the job are still running.
    pub fn active(&self) -> io::Result<u32> {
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            check(QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                std::ptr::null_mut(),
            ))?;
            Ok(info.ActiveProcesses)
        }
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
        let job = Job::new()?;
        let mut child = cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn()?;
        let started = unsafe { check(AssignProcessToJobObject(job.0.as_raw_handle(), child.as_raw_handle())) }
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
