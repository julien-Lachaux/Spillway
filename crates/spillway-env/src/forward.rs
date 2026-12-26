//! `spillway-env forward <name>:<port>`: the program of the front of an isolated workspace
//! (`spillway_engine::application`). It hands every connection of the proxy to the one container
//! of the project that serves, and gives that container no way to the network of the proxy.
//!
//! It reads nothing of what goes through, and has no secret. Both sides may be hostile.

use std::io;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::{application, gateway};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const MAX_CONNECTIONS: usize = 256;
/// Threads that resolve the name. The container has few processes.
const RESOLVERS: usize = 4;
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// Serve until killed.
pub fn run(target: &str) -> Result<(), ContractError> {
    let failed = |why: String| ContractError::new(ErrorCode::NotConfigured, why);
    let valid = target
        .rsplit_once(':')
        .is_some_and(|(name, port)| !name.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0));
    if !valid {
        return Err(ContractError::invalid("forward takes <name>:<port>"));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(RESOLVERS)
        .enable_all()
        .build()
        .map_err(|e| failed(e.to_string()))?;
    runtime
        .block_on(async {
            let address = (Ipv4Addr::UNSPECIFIED, application::FRONT_PORT);
            let listener = TcpListener::bind(address).await?;
            println!("{}", gateway::READY);
            serve(listener, target.into()).await
        })
        .map_err(|e| failed(format!("cannot listen: {e}")))
}

async fn serve(listener: TcpListener, target: Arc<str>) -> io::Result<()> {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(slot) = Arc::clone(&slots).acquire_owned().await else {
            return Ok(());
        };
        // A client gone before it is accepted, or no descriptor left for an instant.
        let Ok((mut client, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let target = Arc::clone(&target);
        tokio::spawn(async move {
            // Closed without an answer when the application does not listen (yet): the proxy then
            // says so itself.
            let connect = tokio::time::timeout(CONNECT_LIMIT, TcpStream::connect(&*target));
            if let Ok(Ok(mut server)) = connect.await {
                let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
            }
            drop(slot);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn a_target_is_a_name_and_a_port() {
        for bad in ["", "app", "app:", ":80", "app:0", "app:99999", "app:x"] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn bytes_go_both_ways_and_an_absent_application_closes() {
        let app = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = app.local_addr().unwrap().to_string();
        let front = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = front.local_addr().unwrap();
        tokio::spawn(serve(front, target.as_str().into()));

        let mut client = TcpStream::connect(address).await.unwrap();
        client.write_all(b"ping").await.unwrap();
        let (mut server, _) = app.accept().await.unwrap();
        let mut read = [0; 4];
        server.read_exact(&mut read).await.unwrap();
        assert_eq!(&read, b"ping");
        server.write_all(b"pong").await.unwrap();
        drop(server);
        let mut answer = Vec::new();
        client.read_to_end(&mut answer).await.unwrap();
        assert_eq!(answer, b"pong");

        drop(app);
        let mut client = TcpStream::connect(address).await.unwrap();
        let mut answer = Vec::new();
        let _ = client.read_to_end(&mut answer).await;
        assert!(answer.is_empty());
    }
}
