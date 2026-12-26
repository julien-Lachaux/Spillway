//! What runs inside a sandbox ends with what started it (`specs/spec-sandbox-mode.md`).
//!
//! The tool that confines asks the kernel for that, but the kernel forgets it when a program
//! starts under another security profile: AppArmor's own profile for bubblewrap, in Ubuntu 26.04,
//! changes it for what bubblewrap runs. So the first program inside asks again.

use std::io;

/// End this process as soon as its parent ends. An error too when that already happened.
///
/// The parent is outside and has no number here. But it ends before this only when the supervisor
/// of the session does, and then nobody reads the output any more.
#[cfg(target_os = "linux")]
pub fn end_with_parent() -> io::Result<()> {
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use rustix::process::{set_parent_process_death_signal, Signal};

    set_parent_process_death_signal(Some(Signal::KILL))?;
    let output = io::stdout();
    let mut output = [PollFd::new(&output, PollFlags::empty())];
    poll(&mut output, Some(&Timespec::default()))?;
    if output[0].revents().contains(PollFlags::ERR) {
        return Err(io::Error::other("nobody waits for this program any more"));
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn end_with_parent() -> io::Result<()> {
    Err(io::Error::other("the sandbox only exists on Linux"))
}
