//! A named pipe that only this account can open, and only from this machine.

use std::ffi::{c_void, OsStr, OsString};
use std::fs::OpenOptions;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::null_mut;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    LocalFree, ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_LISTENING, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_ANONYMOUS,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    PIPE_NOWAIT, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BUFFER_BYTES: u32 = 8 * 1024;
const PAUSE: Duration = Duration::from_millis(5);
/// The first version that can be told to always use `SSH_ASKPASS`.
const OLDEST: (u32, u32) = (8, 4);

/// Whether this `ssh` can ask this way: it is the one of Windows, and not too old.
/// Another one would wait for a passphrase on a console that nobody sees.
pub fn usable(ssh: &Path) -> Result<(), String> {
    let mut command = Command::new(ssh);
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    let said = command
        .arg("-V")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot start ssh: {e}"))?;
    let said = String::from_utf8_lossy(&said.stderr);
    if version(&said).is_some_and(|found| found >= OLDEST) {
        return Ok(());
    }
    Err(format!(
        "the ssh of this workstation ({}) cannot ask the application for the passphrase: it takes \
         the OpenSSH of Windows, {}.{} or later. Update it, or turn the ssh-agent option on in \
         the configuration",
        spillway_routing::plain(said.lines().next().unwrap_or("unknown version")),
        OLDEST.0,
        OLDEST.1,
    ))
}

/// From `OpenSSH_for_Windows_9.5p1, LibreSSL 3.8.2`.
fn version(said: &str) -> Option<(u32, u32)> {
    let rest = said.trim_start().strip_prefix("OpenSSH_for_Windows_")?;
    let (major, rest) = rest.split_once('.')?;
    let digits = rest.find(|c: char| !c.is_ascii_digit());
    let minor = &rest[..digits.unwrap_or(rest.len())];
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// Memory that Windows allocated for its answer.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: allocated by the call that gave it, and freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// The security identifier of this account, as text.
fn account() -> io::Result<String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: `token` receives a handle that is closed by `OwnedHandle`.
    let token = unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(token)
    };
    // `u64`: aligned for `TOKEN_USER`. An identifier has 68 bytes at most.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the size given is the one of the buffer, which outlives the pointer read in it.
    unsafe {
        let size = size_of_val(&buffer) as u32;
        let raw = token.as_raw_handle();
        if GetTokenInformation(
            raw,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut length,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text: *mut u16 = null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let _text = Local(text.cast());
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        let text = OsString::from_wide(std::slice::from_raw_parts(text, length));
        text.into_string()
            .map_err(|_| ErrorKind::InvalidData.into())
    }
}

pub struct Listener {
    address: OsString,
    pipe: OwnedHandle,
}

impl Listener {
    pub fn new() -> io::Result<Self> {
        // A name that cannot be foreseen, so that nobody takes it to get in the way.
        let random = || RandomState::new().build_hasher().finish();
        let address = OsString::from(format!(
            r"\\.\pipe\spillway-askpass-{}-{:016x}{:016x}",
            std::process::id(),
            random(),
            random()
        ));
        // This account and nobody else, whatever the folder of the pipes says.
        let access = wide(OsStr::new(&format!("D:P(A;;GRGW;;;{})", account()?)));
        let mut descriptor = null_mut();
        // SAFETY: the texts end with 0 and outlive the calls, as does the descriptor.
        let pipe = unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                access.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let _descriptor = Local(descriptor);
            let security = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let pipe = CreateNamedPipeW(
                wide(&address).as_ptr(),
                // Fails if it exists: nobody prepared it.
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                BUFFER_BYTES,
                BUFFER_BYTES,
                0,
                &security,
            );
            if pipe == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(pipe)
        };
        Ok(Self { address, pipe })
    }

    pub fn address(&self) -> &OsStr {
        &self.address
    }

    /// `None`: nobody for now.
    pub fn accept(&self, patience: Duration) -> io::Result<Option<Asking<'_>>> {
        // SAFETY: the pipe is open, and does not wait.
        if unsafe { ConnectNamedPipe(self.pipe.as_raw_handle(), null_mut()) } != 0 {
            return Ok(None);
        }
        let error = io::Error::last_os_error();
        let asking = Asking {
            pipe: &self.pipe,
            patience,
        };
        match code(&error) {
            ERROR_PIPE_CONNECTED => Ok(Some(asking)),
            // Came and went: dropping it makes room for the next.
            ERROR_NO_DATA => Ok(None),
            ERROR_PIPE_LISTENING => {
                std::mem::forget(asking);
                Ok(None)
            }
            _ => Err(error),
        }
    }
}

fn code(error: &io::Error) -> u32 {
    error.raw_os_error().unwrap_or_default().cast_unsigned()
}

/// The other end, at the side of the application. Sent away when dropped.
pub struct Asking<'a> {
    pipe: &'a OwnedHandle,
    patience: Duration,
}

impl Asking<'_> {
    /// What started the process at the other end. The pipe only opens for this account.
    pub fn parent(&self) -> Option<u32> {
        let mut pid = 0;
        // SAFETY: the pipe is open.
        let known = unsafe { GetNamedPipeClientProcessId(self.pipe.as_raw_handle(), &mut pid) };
        (known != 0).then(|| parent_of(pid)).flatten()
    }

    /// What was written is lost if the other end is sent away before it reads it.
    pub fn wait_until_read(mut self) {
        let _ = self.read(&mut [0]);
    }
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        // SAFETY: the pipe is open.
        unsafe { DisconnectNamedPipe(self.pipe.as_raw_handle()) };
    }
}

impl Read for Asking<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let until = Instant::now() + self.patience;
        let room = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        loop {
            let mut read = 0;
            // SAFETY: `room` is not more than the buffer has.
            let done = unsafe {
                let pipe = self.pipe.as_raw_handle();
                ReadFile(pipe, buffer.as_mut_ptr(), room, &mut read, null_mut())
            };
            if done != 0 && read > 0 {
                return Ok(read as usize);
            }
            let error = io::Error::last_os_error();
            match code(&error) {
                ERROR_BROKEN_PIPE => return Ok(0),
                // Nothing yet.
                ERROR_NO_DATA => {}
                _ if done != 0 => {}
                _ => return Err(error),
            }
            if Instant::now() >= until {
                return Err(ErrorKind::TimedOut.into());
            }
            thread::sleep(PAUSE);
        }
    }
}

impl Write for Asking<'_> {
    /// The buffer of the pipe has room for all that is ever written: 0 is an error.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let mut written = 0;
        // SAFETY: `length` is not more than there is to read.
        let done = unsafe {
            let pipe = self.pipe.as_raw_handle();
            WriteFile(pipe, bytes.as_ptr(), length, &mut written, null_mut())
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(written as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The process that started another one, if it still runs. Windows keeps the number of a parent
/// that ended, and may have given it to a younger process since: the ages tell.
pub fn parent_of(pid: u32) -> Option<u32> {
    let parent = noted_parent_of(pid)?;
    (started(parent)? <= started(pid)?).then_some(parent)
}

fn noted_parent_of(pid: u32) -> Option<u32> {
    // SAFETY: the snapshot is closed by `OwnedHandle`; the entry has the size it says.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return None;
        }
        let all = OwnedHandle::from_raw_handle(all);
        let mut one: PROCESSENTRY32W = std::mem::zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all.as_raw_handle(), &mut one);
        while more != 0 {
            if one.th32ProcessID == pid {
                return Some(one.th32ParentProcessID);
            }
            more = Process32NextW(all.as_raw_handle(), &mut one);
        }
    }
    None
}

/// When a process was started, in units of 100 ns.
fn started(pid: u32) -> Option<u64> {
    let none = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let [mut created, mut ended, mut kernel, mut user] = [none; 4];
    // SAFETY: the process is closed by `OwnedHandle`; the times are written in the variables.
    let known = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(process);
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut ended,
            &mut kernel,
            &mut user,
        )
    };
    (known != 0).then(|| u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}

/// To the application, from the program that `ssh` starts.
pub fn connect(address: &OsStr, patience: Duration) -> io::Result<impl Read + Write> {
    let until = Instant::now() + patience;
    loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            // Whoever holds the pipe cannot act as this account.
            .security_qos_flags(SECURITY_ANONYMOUS)
            .open(address);
        match opened {
            // The one before has not been sent away yet.
            Err(e) if code(&e) == ERROR_PIPE_BUSY && Instant::now() < until => thread::sleep(PAUSE),
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_the_parent_of_the_one_it_starts() {
        let mut child = Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let parent = parent_of(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(parent, Some(std::process::id()));
    }

    #[test]
    fn the_version_of_the_ssh_of_windows_is_read() {
        for (said, expected) in [
            ("OpenSSH_for_Windows_8.1p1, LibreSSL 3.0.2", Some((8, 1))),
            (
                "OpenSSH_for_Windows_9.5p1, LibreSSL 3.8.2\r\n",
                Some((9, 5)),
            ),
            (
                "OpenSSH_for_Windows_10.0p2 Win32-OpenSSH-GitHub",
                Some((10, 0)),
            ),
            ("OpenSSH_9.9p1, OpenSSL 3.2.4", None),
            ("", None),
        ] {
            assert_eq!(version(said), expected, "{said}");
        }
    }
}
