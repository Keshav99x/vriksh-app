//! The keys of added servers. They lie in the Credential Manager of Windows, which locks them to this Windows user, and
//! nowhere else: not in the database, not in a project, not in a chat.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
use windows_sys::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

/// More does not fit into one entry of Windows.
pub const LONGEST: usize = 2560;

/// No key of a server can have this name, because of the line in it.
const PASS: &str = "sign-in/";

type Kept = HashMap<String, String>;

#[derive(Clone)]
pub enum Keys {
    Windows,
    /// Only until the app ends, for tests and for trying things out.
    Here(Arc<Mutex<Kept>>),
}

impl Default for Keys {
    fn default() -> Self {
        Self::Here(Arc::default())
    }
}

/// No value ever gets into anything that is printed.
impl fmt::Debug for Keys {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(if matches!(self, Self::Windows) { "Windows" } else { "Here" })
    }
}

fn place(server: i64, name: &str) -> String {
    format!("Vriksh/added server {server}/{name}")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Keys {
    pub fn set(&self, server: i64, name: &str, value: &str) -> io::Result<()> {
        if value.len() > LONGEST {
            return Err(io::Error::other("it is too long"));
        }
        let place = place(server, name);
        if let Self::Here(kept) = self {
            lock(kept).insert(place, value.to_owned());
            return Ok(());
        }
        let (mut target, mut user, mut blob) = (wide(&place), wide("Vriksh"), value.as_bytes().to_vec());
        // SAFETY: all of it is plain data, for which zero is a good value.
        let mut entry: CREDENTIALW = unsafe { std::mem::zeroed() };
        entry.Type = CRED_TYPE_GENERIC;
        entry.TargetName = target.as_mut_ptr();
        entry.UserName = user.as_mut_ptr();
        entry.CredentialBlobSize = blob.len() as u32;
        entry.CredentialBlob = blob.as_mut_ptr();
        entry.Persist = CRED_PERSIST_LOCAL_MACHINE;
        // SAFETY: the pointers above stay good until after the call.
        if unsafe { CredWriteW(&entry, 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// `None` if there is none.
    pub fn get(&self, server: i64, name: &str) -> io::Result<Option<String>> {
        let place = place(server, name);
        if let Self::Here(kept) = self {
            return Ok(lock(kept).get(&place).cloned());
        }
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the name ends with a zero, and Windows writes one pointer.
        if unsafe { CredReadW(wide(&place).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) { Ok(None) } else { Err(error) };
        }
        // SAFETY: Windows gave a whole entry, which is copied before it is given back.
        let value = unsafe {
            let entry = &*found;
            let bytes = if entry.CredentialBlobSize == 0 { Vec::new() } else { std::slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize).to_vec() };
            CredFree(found.cast());
            bytes
        };
        String::from_utf8(value).map(Some).map_err(|_| io::Error::other("it is not text"))
    }

    pub fn remove(&self, server: i64, name: &str) -> io::Result<()> {
        let place = place(server, name);
        if let Self::Here(kept) = self {
            lock(kept).remove(&place);
            return Ok(());
        }
        // SAFETY: the name ends with a zero.
        if unsafe { CredDeleteW(wide(&place).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Keeps the sign-in at a server, which can be longer than one entry. The first entry tells how long it is, so that
    /// one that was only half written is never used.
    pub fn set_pass(&self, server: i64, pass: &str) -> io::Result<()> {
        self.remove_pass(server)?;
        let parts: Vec<String> = pass.chars().collect::<Vec<_>>().chunks(LONGEST / 4).map(|part| part.iter().collect()).collect();
        for (at, part) in parts.iter().enumerate() {
            self.set(server, &format!("{PASS}{}", at + 1), part)?;
        }
        self.set(server, &format!("{PASS}0"), &format!("{} {}", parts.len(), pass.len()))
    }

    pub fn pass(&self, server: i64) -> io::Result<Option<String>> {
        let Some(said) = self.get(server, &format!("{PASS}0"))? else { return Ok(None) };
        let (parts, length) = said.split_once(' ').and_then(|(p, l)| Some((p.parse::<usize>().ok()?, l.parse::<usize>().ok()?))).unwrap_or_default();
        let mut all = String::new();
        for at in 1..=parts.min(100) {
            all.push_str(&self.get(server, &format!("{PASS}{at}"))?.unwrap_or_default());
        }
        Ok(Some(all).filter(|all| all.len() == length && length > 0))
    }

    pub fn remove_pass(&self, server: i64) -> io::Result<()> {
        self.remove(server, &format!("{PASS}0"))?;
        let mut at = 1;
        while self.get(server, &format!("{PASS}{at}"))?.is_some() {
            self.remove(server, &format!("{PASS}{at}"))?;
            at += 1;
        }
        Ok(())
    }
}

#[test]
fn a_long_sign_in_is_whole_or_not_there() {
    let keys = Keys::default();
    let long = "ü".repeat(3000);
    keys.set_pass(1, &long).unwrap();
    assert_eq!(keys.pass(1).unwrap().as_deref(), Some(&*long));
    assert_eq!(keys.pass(2).unwrap(), None);
    keys.set(1, "sign-in/2", "other").unwrap();
    assert_eq!(keys.pass(1).unwrap(), None, "a part of another one");
    keys.set_pass(1, "short").unwrap();
    assert_eq!(keys.pass(1).unwrap().as_deref(), Some("short"));
    keys.remove_pass(1).unwrap();
    let Keys::Here(kept) = &keys else { panic!() };
    assert!(lock(kept).is_empty());
}
