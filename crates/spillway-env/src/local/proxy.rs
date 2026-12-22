//! The local proxy: Traefik, plain HTTP on the loopback, routes read from files. No
//! certificate, no API, and no access to the container engine.

/// First line of the files `setup` writes: a file without it is someone else's.
pub const MARKER: &str = "# Managed by 'spillway-env setup' - do not edit by hand.";
pub const UNIT: &str = "traefik";
pub const SERVICE: &str = "traefik.service";
/// Not `traefik`: starting the unit replaces the container of that name.
pub const CONTAINER: &str = "spillway-proxy";
pub const DEFAULT_IMAGE: &str = "docker.io/library/traefik:v3";
/// Inside the container; any user may listen there.
pub const CONTAINER_PORT: u16 = 8080;
pub const CONFIG_FILE: &str = ".config/spillway/traefik/traefik.yml";
pub const CONFIG_TARGET: &str = "/etc/traefik/traefik.yml";
pub const ROUTES_TARGET: &str = "/etc/traefik/routes";

pub fn static_config() -> String {
    format!(
        "{MARKER}\n\
         global:\n  checkNewVersion: false\n  sendAnonymousUsage: false\n\
         log:\n  level: INFO\n\
         entryPoints:\n  web:\n    address: \":{CONTAINER_PORT}\"\n\
         providers:\n  file:\n    directory: {ROUTES_TARGET}\n    watch: true\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proxy_serves_route_files_on_the_entry_point_the_routes_name() {
        let config = static_config();
        assert!(config.starts_with(MARKER));
        assert!(config.contains("  web:\n    address: \":8080\""));
        assert!(config.contains("directory: /etc/traefik/routes"));
        assert!(!config.contains("api:") && !config.contains("websecure"));
    }
}
