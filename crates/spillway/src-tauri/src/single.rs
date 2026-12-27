//! One application at a time: a second launch shows the window of the one that runs, which may be
//! hidden, then ends. Whatever the second one was given is not sent: asking is all it can do.

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(not(any(windows, target_os = "linux")))]
use other as system;
#[cfg(windows)]
use windows as system;

pub use system::Running;

pub enum Launch {
    /// To keep until the window can be shown, then to answer with. A launch that comes before that
    /// waits for the answer.
    First(Running),
    /// The application already runs, and was asked to show itself.
    Second,
}

/// Which launch this one is. Without a way to know, it is a first one: a second window is better
/// than none.
pub fn claim() -> Launch {
    system::claim()
}

/// A name on the session bus. Written here on the `dbus` crate, which the application uses anyway:
/// `tauri-plugin-single-instance` needs a `zbus` older than the fix of RUSTSEC-2026-0724.
#[cfg(target_os = "linux")]
mod linux {
    use std::thread;
    use std::time::Duration;

    use dbus::blocking::stdintf::org_freedesktop_dbus::RequestNameReply;
    use dbus::blocking::Connection;
    use dbus::channel::{MatchingReceiver, Sender};
    use dbus::message::MatchRule;

    use super::Launch;
    use crate::desktop::IDENTIFIER;

    // Those of the plugin: an application from before this module understands them.
    const PATH: &str = "/dev/spillway/desktop/SingleInstance";
    const INTERFACE: &str = "org.SingleInstance.DBus";
    const SHOW: &str = "ExecuteCallback";
    /// The one that runs may still be starting.
    const ANSWER: Duration = Duration::from_secs(5);

    /// `None` when there is no bus, or when the one that runs does not answer.
    pub struct Running(Option<Connection>);

    fn name() -> String {
        format!("{IDENTIFIER}.SingleInstance")
    }

    pub fn claim() -> Launch {
        match Connection::new_session() {
            Ok(session) => claim_on(session, ANSWER),
            Err(e) => {
                eprintln!("no session bus, another window may be open: {e}");
                Launch::First(Running(None))
            }
        }
    }

    pub(super) fn claim_on(session: Connection, wait: Duration) -> Launch {
        // Neither taken from another nor waited for.
        match session.request_name(name(), false, false, true) {
            Ok(RequestNameReply::Exists) => {}
            Ok(_) => return Launch::First(Running(Some(session))),
            Err(e) => {
                eprintln!("the session bus refused the name of the application: {e}");
                return Launch::First(Running(None));
            }
        }
        // Its arguments and its folder, for the plugin.
        let nothing = (Vec::<String>::new(), String::new());
        let first = session.with_proxy(name(), PATH, wait);
        match first.method_call::<(), _, _, _>(INTERFACE, SHOW, nothing) {
            Ok(()) => Launch::Second,
            Err(e) => {
                eprintln!("the application that runs did not answer: {e}");
                Launch::First(Running(None))
            }
        }
    }

    impl Running {
        /// `show` the window at each launch, until the application ends.
        pub fn answer(self, show: impl Fn() + Send + 'static) {
            let Some(session) = self.0 else { return };
            let asked = MatchRule::new_method_call()
                .with_path(PATH)
                .with_interface(INTERFACE)
                .with_member(SHOW);
            session.start_receive(
                asked,
                Box::new(move |message, session| {
                    show();
                    let _ = session.send(message.method_return());
                    true
                }),
            );
            // An error is a bus that closed: the desktop session is ending.
            thread::spawn(move || while session.process(Duration::from_secs(3600)).is_ok() {});
        }
    }
}

/// An event that the first launch creates and the next ones set, in the session of this account.
#[cfg(windows)]
mod windows {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null;
    use std::thread;

    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    use super::Launch;
    use crate::desktop::IDENTIFIER;

    /// `None` when Windows refuses the event.
    pub struct Running(Option<OwnedHandle>);

    pub fn claim() -> Launch {
        claim_as(&format!("Local\\{IDENTIFIER}.show"))
    }

    pub(super) fn claim_as(name: &str) -> Launch {
        let name: Vec<u16> = OsStr::new(name).encode_wide().chain([0]).collect();
        // It goes back to unset by itself once seen.
        // SAFETY: `name` ends with a zero and outlives the call; the other pointer may be null.
        let (event, known) = unsafe {
            let event = CreateEventW(null(), 0, 0, name.as_ptr());
            (event, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        if event.is_null() {
            return Launch::First(Running(None));
        }
        // SAFETY: a handle that was just opened, and that nothing else closes.
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        if !known {
            return Launch::First(Running(Some(event)));
        }
        // SAFETY: no pointer but the handle, which is open. Windows lets only the program that the
        // operator just used bring a window to the front: this one hands that over.
        let asked = unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event.as_raw_handle())
        };
        if asked == 0 {
            return Launch::First(Running(None));
        }
        Launch::Second
    }

    impl Running {
        /// `show` the window at each launch, until the application ends.
        pub fn answer(self, show: impl Fn() + Send + 'static) {
            let Some(event) = self.0 else { return };
            thread::spawn(move || {
                // SAFETY: the handle is open as long as this thread owns it.
                while unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) }
                    == WAIT_OBJECT_0
                {
                    show();
                }
            });
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod other {
    pub struct Running;

    pub fn claim() -> super::Launch {
        super::Launch::First(Running)
    }

    impl Running {
        pub fn answer(self, _: impl Fn() + Send + 'static) {}
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;

    use super::{Launch, Running};

    fn first(launch: Launch) -> Running {
        match launch {
            Launch::First(running) => running,
            Launch::Second => panic!("taken for a second launch"),
        }
    }

    fn shown_by(running: Running) -> Receiver<()> {
        let (tell, shown) = channel();
        running.answer(move || tell.send(()).unwrap());
        shown
    }

    fn once(shown: &Receiver<()>) {
        shown.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(shown.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use std::io::{BufRead, BufReader};
        use std::process::{Child, Command, Stdio};
        use std::thread;
        use std::time::{Duration, Instant};

        use dbus::blocking::Connection;
        use dbus::channel::Channel;

        use super::super::linux::claim_on;
        use super::super::Launch;
        use super::{first, once, shown_by};

        const WAIT: Duration = Duration::from_secs(10);

        /// A bus of its own, never the one of the desktop.
        struct Bus(Child, String);

        impl Bus {
            fn start() -> Option<Self> {
                let mut bus = Command::new("dbus-daemon");
                bus.args(["--session", "--nofork", "--print-address"]);
                let Ok(mut child) = bus.stdout(Stdio::piped()).spawn() else {
                    assert!(std::env::var_os("CI").is_none(), "no dbus-daemon");
                    eprintln!("skipped: no dbus-daemon on this machine");
                    return None;
                };
                let mut address = String::new();
                let mut said = BufReader::new(child.stdout.take().unwrap());
                said.read_line(&mut address).unwrap();
                Some(Self(child, address.trim().into()))
            }

            fn session(&self) -> Connection {
                let mut channel = Channel::open_private(&self.1).unwrap();
                channel.register().unwrap();
                channel.into()
            }
        }

        impl Drop for Bus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        #[test]
        fn each_next_launch_shows_the_window_of_the_first() {
            let Some(bus) = Bus::start() else { return };
            let running = first(claim_on(bus.session(), WAIT));
            // It comes while the first one starts.
            let session = bus.session();
            let early = thread::spawn(move || matches!(claim_on(session, WAIT), Launch::Second));
            thread::sleep(Duration::from_millis(200));
            let shown = shown_by(running);
            assert!(early.join().unwrap());
            once(&shown);
            assert!(matches!(claim_on(bus.session(), WAIT), Launch::Second));
            once(&shown);
        }

        #[test]
        fn a_first_launch_that_does_not_answer_does_not_hold_the_next_one() {
            let Some(bus) = Bus::start() else { return };
            let _silent = first(claim_on(bus.session(), WAIT));
            let asked = Instant::now();
            first(claim_on(bus.session(), Duration::from_millis(300)));
            assert!(asked.elapsed() < WAIT);
        }

        #[test]
        fn the_name_is_free_again_once_the_first_one_ended() {
            let Some(bus) = Bus::start() else { return };
            drop(first(claim_on(bus.session(), WAIT)));
            let running = first(claim_on(bus.session(), WAIT));
            let shown = shown_by(running);
            assert!(matches!(claim_on(bus.session(), WAIT), Launch::Second));
            once(&shown);
        }
    }

    #[cfg(windows)]
    #[test]
    fn each_next_launch_shows_the_window_of_the_first() {
        use super::windows::claim_as;

        let name = format!("Local\\spillway-test-{}", std::process::id());
        let running = first(claim_as(&name));
        // It comes while the first one starts.
        assert!(matches!(claim_as(&name), Launch::Second));
        let shown = shown_by(running);
        once(&shown);
        assert!(matches!(claim_as(&name), Launch::Second));
        once(&shown);
    }
}
