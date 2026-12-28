//! `serve` and `rpc`. `serve` is the only writer of the state: `rpc` reads the files itself and
//! hands every mutation to it over a local socket, private to the account.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::Value;
use spillway_common::request::{Request, MAX_LONG_REQUEST_BYTES};
use spillway_orchestrator::activation::{self, Switches};
use spillway_orchestrator::api;
#[cfg(unix)]
use spillway_orchestrator::approval;
use spillway_orchestrator::environments::Remote;
use spillway_orchestrator::error::{self, Failure};
use spillway_orchestrator::store::{default_root, Store};

/// `/`, except in the tests of a debug build: a caller must not choose where it is.
fn machine_root() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("SPILLWAY_TEST_ROOT") {
        return root.into();
    }
    "/".into()
}

fn store() -> Result<Store, Failure> {
    let root = default_root(&|name| std::env::var_os(name))?;
    let switches = Switches::of_machine(&machine_root());
    Ok(Store { root, switches })
}

/// What the operator account decides goes to its own folder: `serve` runs under another account
/// and only reads it.
#[cfg(unix)]
fn as_operator(store: &Store, request: &Request) -> Option<Result<Value, Failure>> {
    let uid = rustix::process::geteuid().as_raw();
    let own = store.switches.owned_by(uid)?;
    let now = jiff::Timestamp::now();
    match request.command.as_str() {
        "rule.enable" => Some(activation::set(own, request, now)),
        "task.approve" => Some(approval::give(own, request, now)),
        _ => None,
    }
}

#[cfg(not(unix))]
fn as_operator(_: &Store, _: &Request) -> Option<Result<Value, Failure>> {
    None
}

fn print(line: &str) {
    // A closed pipe is not an error.
    let _ = writeln!(std::io::stdout(), "{line}");
}

pub fn version() -> ExitCode {
    match serde_json::to_string(&api::version()) {
        Ok(line) => print(&line),
        Err(e) => {
            eprintln!("spillway-orchestrator version: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// One JSON request on stdin, one JSON result line.
pub fn rpc() -> ExitCode {
    let mut input = Vec::new();
    let read = std::io::stdin()
        .take(MAX_LONG_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut input);
    let answer = read
        .map_err(|e| Failure::runtime(format!("cannot read the request: {e}")))
        .and_then(|_| Ok(Request::parse(&input)?))
        .and_then(|request| {
            let store = store()?;
            if let Some(done) = as_operator(&store, &request) {
                Ok(error::line(&done))
            } else if api::is_mutation(&request.command)? {
                forward(&store, &input)
            } else {
                let data = api::read(&store, &Remote, &request);
                Ok(error::line(&data))
            }
        });
    let (line, status) = answer.unwrap_or_else(|f| error::line(&Err(f)));
    print(&line);
    ExitCode::from(status)
}

/// `attached`: end with the program that holds the standard input, however that one ends. Nothing
/// is undone: the state is in the files, and the sessions of the agents are not its children.
pub fn serve(attached: bool) -> ExitCode {
    if attached {
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
    }
    match store().and_then(|store| listen(&store)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            eprintln!("spillway-orchestrator serve: {}", f.message);
            ExitCode::from(f.exit_status())
        }
    }
}

#[cfg(unix)]
pub use unix::{forward, listen};

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::net::Shutdown;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    use spillway_common::envelope::Reply;
    use spillway_log::journal::{default_path as journal_path, new_id};
    use spillway_orchestrator::scheduler::Scheduler;
    use spillway_routing::{default_path, load, Matrix};

    use super::*;

    /// A client that stops talking must not hold the only writer.
    const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
    const SERVER_TIMEOUT: Duration = Duration::from_secs(30);

    fn matrix() -> Result<Matrix, Failure> {
        let refused = |why: String| Failure::new("not_configured", why);
        let path = default_path(&|name| std::env::var_os(name)).map_err(refused)?;
        load(&path)
            .map_err(|_| refused("the matrix cannot be used: run 'spillway routing check'".into()))
    }

    /// Time between two looks at the tasks. Debug builds read a shorter one, for the tests.
    fn pause() -> Duration {
        cfg!(debug_assertions)
            .then(|| std::env::var("SPILLWAY_TEST_TICK_MS").ok()?.parse().ok())
            .flatten()
            .map_or(Duration::from_secs(5), Duration::from_millis)
    }

    fn schedule(store: &Store, writer: &Mutex<()>, journal: &std::path::Path) {
        let scheduler = Scheduler {
            store,
            writer,
            environments: &Remote,
            matrix: &matrix,
            journal,
            now: &jiff::Timestamp::now,
        };
        loop {
            if let Err(f) = scheduler.tick() {
                eprintln!("spillway-orchestrator serve: {}", f.message);
            }
            std::thread::sleep(pause());
        }
    }

    fn answer(
        store: &Store,
        writer: &Mutex<()>,
        journal: &std::path::Path,
        input: &[u8],
    ) -> Result<serde_json::Value, Failure> {
        let request = Request::parse(input)?;
        if !api::is_mutation(&request.command)? {
            return api::read(store, &Remote, &request);
        }
        let _writing = writer.lock().unwrap_or_else(PoisonError::into_inner);
        let now = jiff::Timestamp::now();
        let cx = api::Context {
            now: &now.to_string(),
            time: now,
            new_id: &|| new_id(now),
            matrix: &matrix,
            environments: &Remote,
            journal,
        };
        api::mutate(store, &cx, &request)
    }

    fn handle(
        store: &Store,
        writer: &Mutex<()>,
        journal: &std::path::Path,
        mut stream: UnixStream,
    ) -> std::io::Result<()> {
        stream.set_read_timeout(Some(CLIENT_TIMEOUT))?;
        stream.set_write_timeout(Some(CLIENT_TIMEOUT))?;
        let mut input = Vec::new();
        (&mut stream)
            .take(MAX_LONG_REQUEST_BYTES as u64 + 1)
            .read_to_end(&mut input)?;
        let (line, _) = error::line(&answer(store, writer, journal, &input));
        writeln!(stream, "{line}")
    }

    pub fn listen(store: &Store) -> Result<(), Failure> {
        if rustix::process::geteuid().is_root() {
            return Err(Failure::new("not_permitted", "it never runs as root"));
        }
        let uid = rustix::process::geteuid().as_raw();
        if store.switches.owned_by(uid).is_some() {
            return Err(Failure::new(
                "not_permitted",
                "it never runs under the operator account: what it starts could decide for them",
            ));
        }
        store.prepare()?;
        // Held until the process ends.
        let _lock = store.serve_lock(&jiff::Timestamp::now().to_string())?;
        let socket = store.socket();
        let failed = |e: std::io::Error| {
            Failure::runtime(format!("cannot listen on {}: {e}", socket.display()))
        };
        // Left by a process that stopped: the lock says that nothing listens on it.
        match fs::remove_file(&socket) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(failed(e)),
            _ => {}
        }
        let listener = UnixListener::bind(&socket).map_err(failed)?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).map_err(failed)?;
        let journal = journal_path().map_err(|why| Failure::new("not_configured", why))?;
        let writer = Mutex::new(());
        eprintln!("serving {}", store.root.display());
        if let Some(warning) = api::shared_environment(&Remote) {
            eprintln!("spillway-orchestrator serve: warning: {warning}");
        }
        std::thread::scope(|threads| {
            threads.spawn(|| schedule(store, &writer, &journal));
            for stream in listener.incoming() {
                if let Err(e) = stream.and_then(|s| handle(store, &writer, &journal, s)) {
                    eprintln!("spillway-orchestrator serve: a request was lost: {e}");
                }
            }
        });
        Ok(())
    }

    pub fn forward(store: &Store, input: &[u8]) -> Result<(String, u8), Failure> {
        let mut stream = UnixStream::connect(store.socket()).map_err(|_| {
            Failure::runtime("the orchestrator is not running: start 'spillway-orchestrator serve'")
        })?;
        let mut reply = String::new();
        stream
            .set_read_timeout(Some(SERVER_TIMEOUT))
            .and_then(|()| stream.set_write_timeout(Some(SERVER_TIMEOUT)))
            .and_then(|()| stream.write_all(input))
            .and_then(|()| stream.shutdown(Shutdown::Write))
            .and_then(|()| stream.read_to_string(&mut reply))
            .map_err(|e| Failure::runtime(format!("no answer from 'serve': {e}")))?;
        let line = reply.trim_end();
        let status = Reply::parse_line(line)
            .ok_or_else(|| {
                Failure::runtime("'serve' gave no answer: the change may or may not be made")
            })?
            .exit_status();
        Ok((line.to_string(), status))
    }
}

#[cfg(not(unix))]
pub fn listen(_: &Store) -> Result<(), Failure> {
    Err(Failure::runtime("'serve' needs a Unix system"))
}

#[cfg(not(unix))]
pub fn forward(_: &Store, _: &[u8]) -> Result<(String, u8), Failure> {
    Err(Failure::runtime("'serve' needs a Unix system"))
}
