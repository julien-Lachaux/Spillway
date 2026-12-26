//! The system calls of the containers Spillway creates: the engine's own profile, with sockets only of
//! the families that a network namespace isolates. The profile of many versions lets `AF_VSOCK`
//! through, which reaches the machine that hosts a virtual one, whatever the network.

use std::path::Path;

use serde_json::{json, Value};

use crate::EngineError;

const MAX_BYTES: u64 = 1024 * 1024;
const NETLINK: u32 = 16;
const NETLINK_AUDIT: u32 = 9;
/// `AF_UNIX`, `AF_INET`, `AF_INET6`.
const FAMILIES: [u32; 3] = [1, 2, 10];

/// The profile to give at the creation of a container, from the one the engine would use.
pub(super) fn profile(engine: Option<&Path>) -> Result<String, EngineError> {
    let refused = |why: &str| EngineError::Runtime {
        message: format!("no container is created: the engine's seccomp profile {why}"),
    };
    let path = engine.ok_or_else(|| refused("is not enabled"))?;
    let text = std::fs::File::open(path)
        .and_then(|file| {
            use std::io::Read;
            let mut text = String::new();
            file.take(MAX_BYTES).read_to_string(&mut text)?;
            Ok(text)
        })
        .map_err(|_| refused("cannot be read"))?;
    restricted(&text).ok_or_else(|| refused("is not one that refuses what it does not list"))
}

fn restricted(profile: &str) -> Option<String> {
    let mut profile: Value = serde_json::from_str(profile).ok()?;
    if profile["defaultAction"] != "SCMP_ACT_ERRNO" {
        return None;
    }
    let calls = profile["syscalls"].as_array_mut()?;
    for rule in calls.iter_mut() {
        // An older form of the profile.
        if rule.get("name").is_some_and(|name| name != "") {
            return None;
        }
        // `socketcall` is the same for 32-bit programs, with arguments that no filter can read.
        let names = rule["names"].as_array_mut()?;
        names.retain(|name| name != "socket" && name != "socketcall");
    }
    calls.retain(|rule| rule["names"] != json!([]));
    let argument = |index: u32, value: u32, op: &str| json!({"index": index, "value": value, "valueTwo": 0, "op": op});
    let mut allow = |args: Value| {
        calls.push(
            json!({"names": ["socket"], "action": "SCMP_ACT_ALLOW", "args": args,
            "comment": "", "includes": {}, "excludes": {}}),
        );
    };
    for family in FAMILIES {
        allow(json!([argument(0, family, "SCMP_CMP_EQ")]));
    }
    // As the engine's: not the audit of the kernel.
    allow(json!([
        argument(0, NETLINK, "SCMP_CMP_EQ"),
        argument(2, NETLINK_AUDIT, "SCMP_CMP_NE")
    ]));
    Some(profile.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/seccomp.json");

    #[test]
    fn sockets_are_only_of_the_isolated_families() {
        let found: Value = serde_json::from_str(&restricted(FIXTURE).unwrap()).unwrap();
        let rules = found["syscalls"].as_array().unwrap();
        assert_eq!(rules[0]["names"], json!(["accept", "read"]));
        let sockets: Vec<&Value> = rules
            .iter()
            .filter(|r| r["names"].as_array().unwrap().contains(&json!("socket")))
            .collect();
        let families: Vec<&Value> = sockets.iter().map(|r| &r["args"][0]["value"]).collect();
        assert_eq!(families, [&json!(1), &json!(2), &json!(10), &json!(16)]);
        assert!(sockets.iter().all(|r| r["action"] == "SCMP_ACT_ALLOW"));
        assert!(!found.to_string().contains("socketcall"));
        // The rest is the engine's.
        assert_eq!(found["archMap"][0]["architecture"], "SCMP_ARCH_X86_64");
    }

    #[test]
    fn a_profile_that_is_not_understood_is_refused() {
        for bad in [
            "",
            "{}",
            r#"{"defaultAction":"SCMP_ACT_ALLOW","syscalls":[]}"#,
            r#"{"defaultAction":"SCMP_ACT_ERRNO"}"#,
            r#"{"defaultAction":"SCMP_ACT_ERRNO","syscalls":[{"name":"socket"}]}"#,
        ] {
            assert!(restricted(bad).is_none(), "{bad}");
        }
        assert!(profile(None).is_err());
        assert!(profile(Some(Path::new("/not/there"))).is_err());
    }
}
