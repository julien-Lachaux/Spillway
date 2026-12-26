//! Where no channel is written yet: nothing can be asked.

use std::ffi::OsStr;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::time::Duration;

pub fn usable(_: &Path) -> Result<(), String> {
    Err(
        "on this system, the application cannot ask for the passphrase of a key: load the key in \
         ssh-agent, and for the operator key turn that option on in the configuration"
            .into(),
    )
}

pub enum Listener {}

impl Listener {
    pub fn new() -> io::Result<Self> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn address(&self) -> &OsStr {
        match *self {}
    }

    pub fn accept(&self, _: Duration) -> io::Result<Option<Never>> {
        match *self {}
    }
}

/// Nobody ever asks.
pub enum Never {}

impl Never {
    pub fn parent(&self) -> Option<u32> {
        match *self {}
    }

    pub fn wait_until_read(self) {
        match self {}
    }
}

impl Read for Never {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        match *self {}
    }
}

impl Write for Never {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        match *self {}
    }

    fn flush(&mut self) -> io::Result<()> {
        match *self {}
    }
}

pub fn parent_of(_: u32) -> Option<u32> {
    None
}

pub fn connect(_: &OsStr, _: Duration) -> io::Result<impl Read + Write> {
    Err::<Never, _>(ErrorKind::Unsupported.into())
}
