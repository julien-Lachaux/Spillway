//! The proxy over real sockets of the loopback, with a resolver of its own.

use super::*;

/// A proxy that takes the loopback for the Internet, and a server that answers what it receives.
/// `private.example.com` leads to a private address beside a public one.
async fn world() -> (SocketAddr, u16) {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = server.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = server.accept().await.unwrap();
            tokio::spawn(async move {
                let (mut reader, mut writer) = stream.split();
                let _ = tokio::io::copy(&mut reader, &mut writer).await;
            });
        }
    });
    let policy = Policy {
        domains: Domains::parse(
            "domains = [\"api.example.com\", \"private.example.com\", \"*.example.org\"]",
        )
        .unwrap(),
        port,
        resolve: |name| {
            Box::pin(async move {
                Ok(match name.as_str() {
                    "private.example.com" => vec!["127.0.0.1", "10.0.0.1"],
                    "gone.example.org" => vec![],
                    _ => vec!["127.0.0.1"],
                }
                .iter()
                .map(|a| a.parse().unwrap())
                .collect())
            })
        },
        reachable: |address| address.is_loopback(),
    };
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = proxy.local_addr().unwrap();
    tokio::spawn(serve(proxy, Arc::new(policy)));
    (address, port)
}

/// What the proxy answers to a request, up to the end of the head or of the connection.
async fn ask(proxy: SocketAddr, request: &str) -> (TcpStream, String) {
    let mut client = TcpStream::connect(proxy).await.unwrap();
    client.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        match client.read(&mut byte).await {
            Ok(1) => answer.push(byte[0]),
            _ => break,
        }
    }
    (client, String::from_utf8(answer).unwrap())
}

fn to(authority: &str) -> String {
    format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n")
}

#[tokio::test]
async fn an_allowed_name_is_reached_and_nothing_is_changed() {
    let (proxy, port) = world().await;
    for host in ["api.example.com", "API.example.com.", "a.b.example.org"] {
        let (mut client, answer) = ask(proxy, &to(&format!("{host}:{port}"))).await;
        assert!(answer.starts_with("HTTP/1.1 200 "), "{host}: {answer}");
        let sent = [hello::sample(&[host], 60), b"then anything".to_vec()].concat();
        client.write_all(&sent).await.unwrap();
        let mut back = vec![0; sent.len()];
        client.read_exact(&mut back).await.unwrap();
        assert_eq!(back, sent);
    }
}

#[tokio::test]
async fn a_client_that_does_not_wait_for_the_answer_is_served() {
    let (proxy, port) = world().await;
    let hello = hello::sample(&["api.example.com"], 16384);
    let mut client = TcpStream::connect(proxy).await.unwrap();
    let request = to(&format!("api.example.com:{port}"));
    let sent = [request.as_bytes(), &hello].concat();
    client.write_all(&sent).await.unwrap();
    let mut answer = vec![0; b"HTTP/1.1 200 Connection established\r\n\r\n".len() + hello.len()];
    client.read_exact(&mut answer).await.unwrap();
    assert!(answer.ends_with(&hello));
}

#[tokio::test]
async fn everything_else_is_refused_with_its_reason() {
    let (proxy, port) = world().await;
    for (request, why) in [
        (to(&format!("example.net:{port}")), "operator's list"),
        (
            to(&format!("api.example.com.evil.net:{port}")),
            "operator's list",
        ),
        (to("api.example.com:22"), "port 22"),
        (to("api.example.com"), "not the HTTPS one"),
        (to(&format!("127.0.0.1:{port}")), "not a domain name"),
        (to(&format!("[::1]:{port}")), "not a domain name"),
        (to(&format!("2130706433:{port}")), "not a domain name"),
        (to(&format!("localhost:{port}")), "not a domain name"),
        (
            to(&format!("private.example.com:{port}")),
            "private address",
        ),
        (to(&format!("gone.example.org:{port}")), "no address"),
        (
            "GET http://api.example.com/ HTTP/1.1\r\n\r\n".into(),
            "only HTTPS",
        ),
        ("POST / HTTP/1.1\r\n\r\n".into(), "only HTTPS"),
    ] {
        let (mut client, head) = ask(proxy, &request).await;
        assert!(head.starts_with("HTTP/1.1 403 "), "{request}: {head}");
        let mut body = String::new();
        client.read_to_string(&mut body).await.unwrap();
        assert!(body.contains(why), "{request}: {body}");
    }
}

#[tokio::test]
async fn the_tls_client_must_ask_for_the_name_it_connected_to() {
    let (proxy, port) = world().await;
    let request = to(&format!("api.example.com:{port}"));
    for sent in [
        hello::sample(&["evil.example.net"], 16384),
        // Allowed too, but not what was asked.
        hello::sample(&["www.example.org"], 16384),
        hello::sample(&[], 16384),
        b"SSH-2.0-client\r\n".to_vec(),
        b"GET / HTTP/1.1\r\nHost: evil.example.net\r\n\r\n".to_vec(),
    ] {
        let (mut client, answer) = ask(proxy, &request).await;
        assert!(answer.starts_with("HTTP/1.1 200 "));
        client.write_all(&sent).await.unwrap();
        let mut back = Vec::new();
        let _ = client.read_to_end(&mut back).await;
        assert_eq!(back, b"", "nothing reached the server");
    }
}

#[tokio::test]
async fn a_request_without_end_is_dropped() {
    let (proxy, _) = world().await;
    let mut client = TcpStream::connect(proxy).await.unwrap();
    // The proxy may close before all of it is sent.
    let _ = client.write_all(&vec![b'a'; 4 * MAX_HEAD_BYTES]).await;
    let mut back = Vec::new();
    let _ = client.read_to_end(&mut back).await;
    assert_eq!(back, b"");
}

#[test]
fn only_addresses_of_the_internet_are_public() {
    for address in [
        "1.1.1.1",
        "8.8.8.8",
        "100.63.0.1",
        "172.32.0.1",
        "2606:4700::1111",
        "::ffff:1.1.1.1",
    ] {
        assert!(is_public(address.parse().unwrap()), "{address}");
    }
    for address in [
        "0.0.0.0",
        "10.1.2.3",
        "100.100.1.1",
        "127.0.0.1",
        "169.254.169.254",
        "172.16.0.1",
        "192.168.1.1",
        "192.0.2.1",
        "198.18.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:100.100.1.1",
        "::7f00:1",
        "64:ff9b::a00:1",
        "2001::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "fc00::1",
        "fd7a:115c:a1e0::1",
        "fe80::1",
        "ff02::1",
    ] {
        assert!(!is_public(address.parse().unwrap()), "{address}");
    }
}
