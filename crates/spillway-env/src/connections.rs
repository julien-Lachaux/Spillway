//! Serving connections one task each, a bounded number at a time, whatever they come through.

use std::future::Future;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Semaphore;

const MAX_CONNECTIONS: usize = 256;

pub trait Listener {
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    fn next(&self) -> impl Future<Output = io::Result<Self::Stream>>;
}

impl Listener for tokio::net::TcpListener {
    type Stream = tokio::net::TcpStream;

    async fn next(&self) -> io::Result<Self::Stream> {
        self.accept().await.map(|(stream, _)| stream)
    }
}

#[cfg(unix)]
impl Listener for tokio::net::UnixListener {
    type Stream = tokio::net::UnixStream;

    async fn next(&self) -> io::Result<Self::Stream> {
        self.accept().await.map(|(stream, _)| stream)
    }
}

/// Give every connection to `each`, until killed.
pub async fn serve<L, W>(listener: L, each: impl Fn(L::Stream) -> W) -> io::Result<()>
where
    L: Listener,
    W: Future<Output = ()> + Send + 'static,
{
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let Ok(slot) = Arc::clone(&slots).acquire_owned().await else {
            return Ok(());
        };
        // A client gone before it is accepted, or no descriptor left for an instant.
        let Ok(client) = listener.next().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let work = each(client);
        tokio::spawn(async move {
            work.await;
            drop(slot);
        });
    }
}
