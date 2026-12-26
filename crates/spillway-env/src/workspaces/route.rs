//! The proxy's route files (`~/.config/spillway/traefik/routes/`), and whether a URL answers.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::exec::{self, Spec};
use super::store::write_atomically;
use crate::machine::{read_bounded, Machine};

const MAX_ROUTE_BYTES: u64 = 64 * 1024;
/// Route files looked at.
const MAX_ROUTES: usize = 200;
const PROBE_LIMIT: Duration = Duration::from_secs(15);
/// Answers of the proxy when the application is not there (yet).
const NOT_READY: [u16; 4] = [404, 502, 503, 504];

pub struct Routes {
    dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteFile {
    pub file: PathBuf,
    pub host: Option<String>,
    /// The slug the file is named after (`ws-<slug>.yml`).
    pub slug: Option<String>,
}

impl Routes {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn file(&self, slug: &str) -> PathBuf {
        self.dir.join(format!("ws-{slug}.yml"))
    }

    /// `port`: where `ws-<slug>-web` listens.
    pub fn write(&self, slug: &str, host: &str, tls: bool, port: u16) -> io::Result<()> {
        let text = yaml(slug, host, tls, port);
        write_atomically(&self.file(slug), text.as_bytes(), 0o644)
    }

    pub fn remove(&self, slug: &str) -> io::Result<()> {
        match fs::remove_file(self.file(slug)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn list(&self) -> io::Result<Vec<RouteFile>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut found = Vec::new();
        for entry in entries.take(MAX_ROUTES) {
            let file = entry?.path();
            if !file.extension().is_some_and(|e| e == "yml" || e == "yaml") {
                continue;
            }
            let host = read_bounded(&file, MAX_ROUTE_BYTES)
                .ok()
                .and_then(|bytes| host_of(&String::from_utf8_lossy(&bytes)));
            let slug = file
                .file_stem()
                .and_then(OsStr::to_str)
                .and_then(|s| s.strip_prefix("ws-"))
                .map(str::to_string);
            found.push(RouteFile { file, host, slug });
        }
        found.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(found)
    }
}

fn yaml(slug: &str, host: &str, tls: bool, port: u16) -> String {
    let entry = if tls { "websecure" } else { "web" };
    format!(
        "# Managed by spillway-env - removed by 'spillway-env workspace down {slug}'.\n\
         http:\n  routers:\n    ws-{slug}:\n      rule: \"Host(`{host}`)\"\n      \
         entryPoints: [{entry}]\n      service: ws-{slug}\n  services:\n    ws-{slug}:\n      \
         loadBalancer:\n        servers:\n          - url: \"http://ws-{slug}-web:{port}\"\n"
    )
}

/// An HTTP host name, safe to give to another program.
pub fn is_host(text: &str) -> bool {
    (1..=253).contains(&text.len())
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
}

/// The host name of a URL or of an address, without scheme, port or final slash.
pub fn host_in(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.trim_end_matches('/');
    match rest.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        _ => rest,
    }
}

fn host_of(text: &str) -> Option<String> {
    let (_, rest) = text.split_once("Host(`")?;
    let (host, _) = rest.split_once('`')?;
    is_host(host).then(|| host.to_string())
}

pub fn responds(status: Option<u16>) -> bool {
    status.is_some_and(|s| !NOT_READY.contains(&s))
}

/// The HTTP status of `host` as the proxy of this machine serves it. `None`: no answer.
pub async fn probe(machine: &Machine, host: &str, tls: bool, port: u16) -> Option<u16> {
    let program = machine.program("curl")?;
    let scheme = if tls { "https" } else { "http" };
    let resolve = format!("{host}:{port}:127.0.0.1");
    let url = format!("{scheme}://{host}:{port}/");
    let args = [
        "--silent",
        "--output",
        "/dev/null",
        "--write-out",
        "%{http_code}",
        "--max-time",
        "10",
        "--noproxy",
        "*",
        "--resolve",
        &resolve,
        &url,
    ]
    .map(OsStr::new);
    let spec = Spec {
        program: &program,
        args: &args,
        cwd: Path::new("/"),
        env: &[],
        limit: PROBE_LIMIT,
    };
    let done = exec::capture(machine, &spec, 16).await.ok()?;
    let status = std::str::from_utf8(&done.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()?;
    (100..600).contains(&status).then_some(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_route_is_listed_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let routes = Routes::new(dir.path().join("routes"));
        assert!(routes.list().unwrap().is_empty());
        routes
            .write("demo-x", "demo-x.dev.example.com", true, 80)
            .unwrap();
        fs::write(dir.path().join("routes/hand.yml"), "rule: Host(`a b`)").unwrap();
        fs::write(dir.path().join("routes/other.txt"), "").unwrap();
        let found = routes.list().unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(
            (found[0].host.as_deref(), found[0].slug.as_deref()),
            (None, None)
        );
        assert_eq!(found[1].host.as_deref(), Some("demo-x.dev.example.com"));
        assert_eq!(found[1].slug.as_deref(), Some("demo-x"));
        let text = fs::read_to_string(&found[1].file).unwrap();
        assert!(text.contains("entryPoints: [websecure]"));
        assert!(text.contains("http://ws-demo-x-web:80"));
        routes.remove("demo-x").unwrap();
        routes.remove("demo-x").unwrap();
        assert_eq!(routes.list().unwrap().len(), 1);
    }

    #[test]
    fn hosts_and_statuses() {
        for bad in ["", "-a.b", "a b", "A.b", "a/b", "a:1"] {
            assert!(!is_host(bad), "{bad:?}");
        }
        assert!(responds(Some(200)) && responds(Some(401)));
        assert!(!responds(Some(502)) && !responds(None));
        for address in [
            "a.localhost",
            "a.localhost:8880",
            "http://a.localhost:8880/",
            "https://a.localhost",
        ] {
            assert_eq!(host_in(address), "a.localhost", "{address}");
        }
    }
}
