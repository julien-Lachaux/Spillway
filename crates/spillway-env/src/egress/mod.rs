//! `spillway-env egress <list>`: the proxy that a gateway container runs, the only way out of the
//! containers of an isolated project (`spillway_engine::gateway`, `specs/spec-hostile-agent.md`).
//!
//! The gateway of a sandbox is the same program on a Unix socket (`egress <list> <socket>`,
//! `specs/spec-sandbox-mode.md`).
//!
//! It serves `CONNECT <name>:443` for the names of the operator's list, and nothing else. The name
//! must lead to public addresses only, and the TLS client must then ask for that same name: an
//! address shared by many sites does not open the others. Nothing is decrypted, so what a site
//! does with the request is out of its sight.
//!
//! It reads nothing else of the machine and has no secret. Whoever talks to it is hostile.

mod domains;
mod hello;

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::{clean_text, gateway};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub use domains::Domains;
use hello::Hello;

use crate::connections::{self, Listener};
use crate::lifeline;

const HTTPS: u16 = 443;
/// Threads that resolve names. The container has few processes.
const RESOLVERS: usize = 4;
const MAX_HEAD_BYTES: usize = 8 * 1024;
/// Time to say what is wanted, then to say hello.
const ASK_LIMIT: Duration = Duration::from_secs(15);
const CONNECT_LIMIT: Duration = Duration::from_secs(15);

type Lookup = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;

/// What the proxy decides with. Only the tests change more than the list.
struct Policy {
    domains: Domains,
    port: u16,
    resolve: fn(String) -> Lookup,
    reachable: fn(IpAddr) -> bool,
}

impl Policy {
    fn new(domains: Domains) -> Self {
        Self {
            domains,
            port: HTTPS,
            resolve: |name| {
                Box::pin(async move {
                    let found = tokio::net::lookup_host((name, HTTPS)).await?;
                    Ok(found.map(|address| address.ip()).collect())
                })
            },
            reachable: is_public,
        }
    }
}

/// Whether the address is of the public Internet: not the container's, the environment's, a private
/// network's (Tailscale's included), nor one that embeds such an address.
fn is_public(address: IpAddr) -> bool {
    let v4 = |ip: Ipv4Addr| {
        let [a, b, c, _] = ip.octets();
        !matches!(
            (a, b, c),
            (0 | 10 | 127 | 224..=255, _, _)
                | (100, 64..=127, _)
                | (169, 254, _)
                | (172, 16..=31, _)
                | (192, 168, _)
                | (192, 0, 0 | 2)
                | (192, 88, 99)
                | (198, 18 | 19, _)
                | (198, 51, 100)
                | (203, 0, 113)
        )
    };
    let v6 = |ip: Ipv6Addr| {
        let [a, b, ..] = ip.segments();
        // Global unicast, without the special ranges (Teredo among them), the documentation's
        // and 6to4.
        (0x2000..=0x3fff).contains(&a)
            && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
            && a != 0x2002
            && a != 0x3fff
    };
    match address {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => v4(ip),
            None => v6(ip),
        },
    }
}

/// Serve until killed. `list` is the path of the operator's list, as the gateway sees it. With
/// `socket`, a Unix socket is made there and nothing listens on the network: the gateway of a
/// sandbox.
pub fn run(list: &str, socket: Option<&str>) -> Result<(), ContractError> {
    let failed = |why: String| ContractError::new(ErrorCode::NotConfigured, why);
    if socket.is_some() {
        lifeline::end_with_parent()
            .map_err(|e| failed(format!("cannot end with the session: {e}")))?;
    }
    let text =
        std::fs::read_to_string(list).map_err(|e| failed(format!("cannot read the list: {e}")))?;
    let domains = Domains::parse(&text).map_err(|why| failed(format!("allowed domains: {why}")))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(RESOLVERS)
        .enable_all()
        .build()
        .map_err(|e| failed(e.to_string()))?;
    runtime
        .block_on(async {
            let policy = Arc::new(Policy::new(domains));
            if let Some(socket) = socket {
                let listener = unix_listener(socket)?;
                println!("{}", gateway::READY);
                return serve(listener, policy).await;
            }
            let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port())).await?;
            println!("{}", gateway::READY);
            serve(listener, policy).await
        })
        .map_err(|e| failed(format!("cannot listen: {e}")))
}

#[cfg(unix)]
fn unix_listener(path: &str) -> io::Result<impl Listener> {
    tokio::net::UnixListener::bind(path)
}

#[cfg(not(unix))]
fn unix_listener(_path: &str) -> io::Result<TcpListener> {
    Err(io::ErrorKind::Unsupported.into())
}

fn port() -> u16 {
    // Test seam: the port may be taken where the tests run.
    #[cfg(debug_assertions)]
    if let Some(port) = std::env::var("SPILLWAY_TEST_GATEWAY_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
    {
        return port;
    }
    gateway::PORT
}

async fn serve(listener: impl Listener, policy: Arc<Policy>) -> io::Result<()> {
    connections::serve(listener, |client| {
        let policy = Arc::clone(&policy);
        async move {
            if let Err(refusal) = handle(client, &policy).await {
                println!("gateway: refused: {}", clean_text(&refusal, 300));
            }
        }
    })
    .await
}

/// One connection. The error is why it was refused, for the log; a connection that breaks is not
/// one.
async fn handle(
    mut client: impl AsyncRead + AsyncWrite + Unpin,
    policy: &Policy,
) -> Result<(), String> {
    let asked = tokio::time::timeout(ASK_LIMIT, read_head(&mut client)).await;
    let Ok(Ok((head, early))) = asked else {
        return Ok(());
    };
    let target = match target(&head, policy) {
        Ok(name) => match addresses(&name, policy).await {
            Ok(addresses) => connect(&name, &addresses, policy.port)
                .await
                .map(|server| (name, server))
                .map_err(|why| ("502 Bad Gateway", why)),
            Err(why) => Err(("403 Forbidden", why)),
        },
        Err(why) => Err(("403 Forbidden", why)),
    };
    let (name, mut server) = match target {
        Ok(found) => found,
        Err((status, why)) => {
            let body = format!("spillway gateway: {why}\n");
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = client.write_all(answer.as_bytes()).await;
            return Err(why);
        }
    };
    let ready = client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
    if ready.await.is_err() {
        return Ok(());
    }
    let hello = tokio::time::timeout(ASK_LIMIT, read_hello(&mut client, early)).await;
    let Ok(Ok((bytes, hello))) = hello else {
        return Ok(());
    };
    match hello {
        Hello::Named(asked) if domains::host_name(&asked).as_deref() == Some(name.as_str()) => {}
        Hello::Named(asked) => return Err(format!("{name}: the client then asked for {asked}")),
        Hello::Partial | Hello::Unnamed => {
            return Err(format!("{name}: not a TLS client that names its server"))
        }
    }
    if server.write_all(&bytes).await.is_ok() {
        let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
    }
    Ok(())
}

/// The head of the request, and what came after it.
async fn read_head(client: &mut (impl AsyncRead + Unpin)) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut bytes = Vec::new();
    loop {
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let early = bytes.split_off(end + 4);
            return Ok((bytes, early));
        }
        if bytes.len() > MAX_HEAD_BYTES || client.read_buf(&mut bytes).await? == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
}

async fn read_hello(
    client: &mut (impl AsyncRead + Unpin),
    mut bytes: Vec<u8>,
) -> io::Result<(Vec<u8>, Hello)> {
    loop {
        let found = hello::read(&bytes);
        if found != Hello::Partial || bytes.len() > hello::MAX_BYTES {
            return Ok((bytes, found));
        }
        if client.read_buf(&mut bytes).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
}

/// The allowed name that the request wants to connect to.
fn target(head: &[u8], policy: &Policy) -> Result<String, String> {
    let head = String::from_utf8_lossy(head);
    let line = head.lines().next().unwrap_or_default();
    let mut words = line.split(' ');
    let (Some("CONNECT"), Some(authority)) = (words.next(), words.next()) else {
        return Err("only HTTPS goes out (CONNECT)".into());
    };
    let (host, port) = authority.rsplit_once(':').unwrap_or((authority, ""));
    let Some(name) = domains::host_name(host) else {
        return Err(format!("{host}: not a domain name"));
    };
    if port.parse() != Ok(policy.port) {
        return Err(format!("{name}: port {port} is not the HTTPS one"));
    }
    if !policy.domains.allow(&name) {
        return Err(format!(
            "{name}: not in the operator's list for this environment (egress.toml)"
        ));
    }
    Ok(name)
}

/// The addresses of a name. One that is not public refuses them all: the name is not what the
/// operator meant.
async fn addresses(name: &str, policy: &Policy) -> Result<Vec<IpAddr>, String> {
    let found = tokio::time::timeout(CONNECT_LIMIT, (policy.resolve)(name.to_string())).await;
    let found = match found {
        Ok(Ok(found)) if !found.is_empty() => found,
        _ => return Err(format!("{name}: no address")),
    };
    if found.iter().all(|address| (policy.reachable)(*address)) {
        Ok(found)
    } else {
        Err(format!("{name}: leads to a private address"))
    }
}

async fn connect(name: &str, addresses: &[IpAddr], port: u16) -> Result<TcpStream, String> {
    let attempt = async {
        for address in addresses {
            if let Ok(server) = TcpStream::connect(SocketAddr::new(*address, port)).await {
                return Some(server);
            }
        }
        None
    };
    match tokio::time::timeout(CONNECT_LIMIT, attempt).await {
        Ok(Some(server)) => Ok(server),
        _ => Err(format!("{name}: cannot connect")),
    }
}

#[cfg(test)]
mod tests;
