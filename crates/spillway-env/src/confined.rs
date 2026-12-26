//! `spillway-env confined <socket> <argv…>`: the first process of the sandbox of an agent
//! (`specs/spec-sandbox-mode.md`). The sandbox has no network: this gives programs that know
//! `HTTPS_PROXY` a proxy on the loopback, which hands every connection to the gateway outside
//! through its Unix socket. Then it runs the agent, and ends with it.
//!
//! Its end is the end of everything in the sandbox. Until then it reaps what the agent leaves
//! behind. It holds nothing that the agent does not have.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rustix::process::{wait, WaitOptions};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::gateway;
use tokio::net::UnixStream;

use crate::{connections, lifeline};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// Run `argv` to its end. Returns its exit status, as a shell gives it.
pub fn run(socket: &str, argv: &[String]) -> Result<u8, ContractError> {
    let [program, args @ ..] = argv else {
        return Err(ContractError::invalid("confined takes <socket> <argv...>"));
    };
    let failed = |what: &str, e: io::Error| {
        ContractError::new(ErrorCode::RuntimeError, format!("{what}: {e}"))
    };
    lifeline::end_with_parent().map_err(|e| failed("cannot end with the session", e))?;
    // Before the agent, which may need it at once.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, gateway::PORT))
        .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
        .map_err(|e| failed("cannot listen", e))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| failed("cannot start", e))?;
    let socket = PathBuf::from(socket);
    std::thread::spawn(move || {
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener)?;
            forward(listener, &socket).await
        })
    });
    let child = Command::new(program)
        .args(args)
        .spawn()
        .map_err(|e| failed("cannot run the agent", e))?;
    let child = i32::try_from(child.id()).ok();
    loop {
        match wait(WaitOptions::empty()) {
            Ok(Some((pid, status))) if Some(pid.as_raw_nonzero().get()) == child => {
                let code = status
                    .exit_status()
                    .or_else(|| status.terminating_signal().map(|signal| 128 + signal));
                return Ok(code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1));
            }
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(failed("cannot wait for the agent", e.into())),
        }
    }
}

async fn forward(listener: tokio::net::TcpListener, socket: &Path) -> io::Result<()> {
    connections::serve(listener, |mut client| {
        let socket = socket.to_path_buf();
        async move {
            let connect = tokio::time::timeout(CONNECT_LIMIT, UnixStream::connect(socket));
            if let Ok(Ok(mut gateway)) = connect.await {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut gateway).await;
            }
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn the_loopback_leads_to_the_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("socket");
        let gateway = tokio::net::UnixListener::bind(&path).unwrap();
        let inside = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = inside.local_addr().unwrap();
        tokio::spawn(async move { forward(inside, &path).await });

        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client.write_all(b"asked").await.unwrap();
        let (mut server, _) = gateway.accept().await.unwrap();
        let mut bytes = [0; 5];
        server.read_exact(&mut bytes).await.unwrap();
        assert_eq!(&bytes, b"asked");
        server.write_all(b"answer").await.unwrap();
        drop(server);
        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert_eq!(answer, "answer");
    }

    #[test]
    fn a_program_is_needed() {
        assert!(run("/socket", &[]).is_err());
    }
}
