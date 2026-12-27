//! A socket in a folder that only this account can enter.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

pub fn usable(_: &Path) -> Result<(), String> {
    Ok(())
}

pub struct Listener {
    folder: PathBuf,
    address: PathBuf,
    /// `None` until the folder is there: it is removed in all cases.
    socket: Option<UnixListener>,
}

impl Listener {
    pub fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let name = format!(
            "spillway-askpass-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = base.join(name);
        let address = folder.join("ask");
        // Left by a process that had the same number.
        let _ = fs::remove_file(&address);
        let _ = fs::remove_dir(&folder);
        // Fails if it exists: nobody prepared it.
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let mut listener = Self {
            folder,
            address,
            socket: None,
        };
        let socket = UnixListener::bind(&listener.address)?;
        socket.set_nonblocking(true)?;
        listener.socket = Some(socket);
        Ok(listener)
    }

    pub fn address(&self) -> &OsStr {
        self.address.as_os_str()
    }

    /// `None`: nobody for now.
    pub fn accept(&self, patience: Duration) -> io::Result<Option<Asking>> {
        let Some(socket) = &self.socket else {
            return Err(ErrorKind::NotConnected.into());
        };
        match socket.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                patient(&stream, patience)?;
                Ok(Some(Asking(stream)))
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.address);
        let _ = fs::remove_dir(&self.folder);
    }
}

fn patient(stream: &UnixStream, patience: Duration) -> io::Result<()> {
    stream.set_read_timeout(Some(patience))?;
    stream.set_write_timeout(Some(patience))
}

/// The other end, at the side of the application.
pub struct Asking(UnixStream);

impl Asking {
    /// What started the process at the other end, if that process is of this account.
    pub fn parent(&self) -> Option<u32> {
        let peer = rustix::net::sockopt::socket_peercred(&self.0).ok()?;
        (peer.uid == rustix::process::geteuid())
            .then(|| parent_of(peer.pid.as_raw_nonzero().get().unsigned_abs()))
            .flatten()
    }

    /// Nothing to wait for: what was written stays readable after the end.
    pub fn wait_until_read(self) {}
}

impl Read for Asking {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Asking {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub fn parent_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name, in brackets, may hold anything.
    let mut after = stat.rsplit_once(')')?.1.split_whitespace();
    after.nth(1)?.parse().ok()
}

/// To the application, from the program that `ssh` starts.
pub fn connect(address: &OsStr, patience: Duration) -> io::Result<impl Read + Write> {
    let stream = UnixStream::connect(address)?;
    patient(&stream, patience)?;
    Ok(stream)
}
