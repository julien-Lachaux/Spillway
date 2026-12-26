//! A long-running service of the environment as a Quadlet unit of the account: systemd starts it
//! and restarts it, without root. Only the proxy needs one.

use crate::{EngineError, ImageId, NetworkName};

/// Where the user's Quadlet units are, from the home folder.
const UNIT_DIR: &str = ".config/containers/systemd";

/// The HTTP entry point of the environment. It is published on the loopback address only: the
/// type cannot ask for another one.
#[derive(Debug, Clone)]
pub struct ProxyUnit<'a> {
    /// Name of the service, without `.service`.
    pub name: &'a str,
    pub container_name: &'a str,
    /// First line of the file: what tells that the file is the caller's.
    pub marker: &'a str,
    pub image: &'a ImageId,
    pub network: &'a NetworkName,
    pub host_port: u16,
    pub container_port: u16,
    /// Read-only bind mounts: source on the environment, target in the container.
    pub mounts: &'a [(&'a str, &'a str)],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitFile {
    /// From the home folder of the account.
    pub path: String,
    /// What `systemctl --user` calls it.
    pub service: String,
    pub content: String,
}

/// A path that means itself in a unit file: no separator, specifier, quote or line break.
fn plain_path(path: &str) -> bool {
    path.starts_with('/')
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'))
}

/// Where the unit of `name` is written, from the home folder.
pub fn unit_path(name: &str) -> String {
    format!("{UNIT_DIR}/{name}.container")
}

pub fn proxy_unit(unit: &ProxyUnit<'_>) -> Result<UnitFile, EngineError> {
    let mut volumes = String::new();
    for (source, target) in unit.mounts {
        if !plain_path(source) || !plain_path(target) {
            return Err(EngineError::InvalidSpec(format!(
                "a unit file cannot mount {source:?}: letters, digits, '/._-' only"
            )));
        }
        // `z`: with SELinux enforcing, a container cannot read a file of the home folder until it
        // is relabelled; without SELinux, Podman ignores it. Shared, not private (`Z`): route
        // files are added while the proxy runs.
        volumes.push_str(&format!("Volume={source}:{target}:ro,z\n"));
    }
    let ProxyUnit {
        name,
        container_name,
        marker,
        image,
        network,
        host_port,
        container_port,
        ..
    } = unit;
    let content = format!(
        "{marker}\n\
         [Unit]\n\
         Description=HTTP entry point of the Spillway workspaces\n\n\
         [Container]\n\
         ContainerName={container_name}\n\
         Image={}\n\
         Network={}\n\
         PublishPort=127.0.0.1:{host_port}:{container_port}\n\
         {volumes}\
         ReadOnly=true\n\
         Tmpfs=/tmp\n\
         DropCapability=ALL\n\
         NoNewPrivileges=true\n\
         PodmanArgs=--memory=256m --cpus=1 --pids-limit=256\n\n\
         [Service]\n\
         Restart=always\n\
         RestartSec=5\n\n\
         [Install]\n\
         WantedBy=default.target\n",
        image.as_str(),
        network.as_str(),
    );
    Ok(UnitFile {
        path: unit_path(name),
        service: format!("{name}.service"),
        content,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(source: &str) -> Result<UnitFile, EngineError> {
        let image = ImageId::new("sha256:0123abcd").unwrap();
        let network = NetworkName::new("edge").unwrap();
        proxy_unit(&ProxyUnit {
            name: "traefik",
            container_name: "spillway-proxy",
            marker: "# mine",
            image: &image,
            network: &network,
            host_port: 8880,
            container_port: 8080,
            mounts: &[(source, "/etc/traefik/routes")],
        })
    }

    #[test]
    fn the_unit_listens_on_the_loopback_and_is_confined() {
        let unit = build("/home/a/routes").unwrap();
        assert_eq!(unit.path, ".config/containers/systemd/traefik.container");
        assert_eq!(unit.service, "traefik.service");
        assert!(unit.content.starts_with("# mine\n"));
        for line in [
            "Image=sha256:0123abcd",
            "Network=edge",
            "PublishPort=127.0.0.1:8880:8080",
            "Volume=/home/a/routes:/etc/traefik/routes:ro,z",
            "DropCapability=ALL",
            "NoNewPrivileges=true",
        ] {
            assert!(unit.content.lines().any(|l| l == line), "{line}");
        }
        assert_eq!(unit.content.matches("PublishPort").count(), 1);
    }

    #[test]
    fn a_path_that_would_change_the_unit_is_refused() {
        for bad in ["routes", "/a b", "/a:b", "/a%h", "/a\nPublishPort=80:80"] {
            assert!(build(bad).is_err(), "{bad:?}");
        }
    }
}
