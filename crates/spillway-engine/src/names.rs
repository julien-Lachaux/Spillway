//! Validated names. Nothing reaches an engine's command line or API as a name without
//! passing through one of these types.

use std::fmt;

use serde::Serialize;

use crate::EngineError;

/// Longest workspace slug: `ws-<slug>-web` must fit in one 63-character DNS label.
pub const MAX_SLUG_LEN: usize = 53;

/// Longest name Spillway gives to an object.
const MAX_NAME_LEN: usize = 128;
/// Longest name accepted from an engine: generous, so that an odd name chosen by a project
/// does not hide its object from the cleanup, but bounded.
const MAX_OBSERVED_LEN: usize = 4096;

fn invalid(what: &str, rule: &str) -> EngineError {
    // The value itself is left out: it may come from a container.
    EngineError::InvalidSpec(format!("{what}: {rule}"))
}

fn is_name(text: &str, max: usize, upper: bool) -> bool {
    let alnum =
        |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || (upper && c.is_ascii_uppercase());
    text.len() <= max
        && text.starts_with(alnum)
        && text
            .chars()
            .all(|c| alnum(c) || matches!(c, '-' | '_' | '.'))
}

macro_rules! text_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

macro_rules! object_name {
    ($(#[$doc:meta])* $name:ident, $what:literal) => {
        text_type!($(#[$doc])* $name);

        impl $name {
            /// A name Spillway gives: `a-z0-9`, `-`, `_`, `.`, at most 128 characters,
            /// starting with a letter or a digit.
            pub fn new(name: impl Into<String>) -> Result<Self, EngineError> {
                let name = name.into();
                if is_name(&name, MAX_NAME_LEN, false) {
                    Ok(Self(name))
                } else {
                    Err(invalid($what, "expected a-z 0-9 - _ . starting with a letter or digit, 128 characters at most"))
                }
            }

            /// A name read back from an engine. Same alphabet plus upper case, which a
            /// project's own tools may use: refusing it would hide the object from cleanup.
            pub fn observed(name: impl Into<String>) -> Result<Self, EngineError> {
                let name = name.into();
                if is_name(&name, MAX_OBSERVED_LEN, true) {
                    Ok(Self(name))
                } else {
                    Err(EngineError::UntrustedOutput(concat!($what, " has unexpected characters or length").into()))
                }
            }
        }
    };
}

object_name!(ContainerName, "container name");
object_name!(NetworkName, "network name");
object_name!(VolumeName, "volume name");
object_name!(GroupName, "group name");

text_type!(
    /// One DNS label: a network alias.
    DnsLabel
);

impl DnsLabel {
    pub fn new(label: impl Into<String>) -> Result<Self, EngineError> {
        let label = label.into();
        let ok = (1..=63).contains(&label.len())
            && label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-');
        if ok {
            Ok(Self(label))
        } else {
            Err(invalid(
                "DNS label",
                "expected a-z 0-9 - (not at the ends), 63 characters at most",
            ))
        }
    }
}

text_type!(
    /// Engine identifier of a container.
    ContainerId
);

impl ContainerId {
    pub fn new(id: impl Into<String>) -> Result<Self, EngineError> {
        let id = id.into();
        if is_name(&id, MAX_NAME_LEN, true) {
            Ok(Self(id))
        } else {
            Err(EngineError::UntrustedOutput(
                "container id has unexpected characters or length".into(),
            ))
        }
    }
}

text_type!(
    /// Engine identifier of an image present on the environment.
    ImageId
);

impl ImageId {
    pub fn new(id: impl Into<String>) -> Result<Self, EngineError> {
        let id = id.into();
        if is_name(
            id.strip_prefix("sha256:").unwrap_or(&id),
            MAX_NAME_LEN,
            false,
        ) {
            Ok(Self(id))
        } else {
            Err(EngineError::UntrustedOutput(
                "image id has unexpected characters or length".into(),
            ))
        }
    }
}

text_type!(
    /// A fully qualified image reference: `registry/path[:tag][@sha256:digest]`.
    ///
    /// The registry is mandatory: a short name would let the engine's own configuration
    /// decide where the image comes from.
    ImageRef
);

impl ImageRef {
    pub fn new(reference: impl Into<String>) -> Result<Self, EngineError> {
        let reference = reference.into();
        if is_image_ref(&reference) {
            Ok(Self(reference))
        } else {
            Err(invalid(
                "image reference",
                "expected registry/path[:tag][@sha256:digest], registry included",
            ))
        }
    }

    /// Whether the image is pinned by digest.
    pub fn is_pinned(&self) -> bool {
        self.0.contains('@')
    }
}

fn is_image_ref(text: &str) -> bool {
    if text.len() > 512 {
        return false;
    }
    let (rest, digest) = match text.split_once('@') {
        Some((rest, digest)) => (rest, Some(digest)),
        None => (text, None),
    };
    let digest_ok = digest.is_none_or(|d| {
        d.strip_prefix("sha256:").is_some_and(|hex| {
            hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        })
    });
    let Some((registry, path)) = rest.split_once('/') else {
        return false;
    };
    let (path, tag) = match path.rsplit_once(':') {
        Some((path, tag)) => (path, Some(tag)),
        None => (path, None),
    };
    let tag_ok = tag.is_none_or(|t| {
        (1..=128).contains(&t.len())
            && !t.starts_with(['.', '-'])
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    });
    let (domain, port) = match registry.split_once(':') {
        Some((domain, port)) => (domain, Some(port)),
        None => (registry, None),
    };
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    let domain_ok = (domain == "localhost" || domain.contains('.') || port.is_some())
        && domain.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    let path_ok = path.split('/').all(|part| {
        is_name(part, 255, false) && part.ends_with(|c: char| c.is_ascii_alphanumeric())
    });
    digest_ok && tag_ok && port_ok && domain_ok && path_ok
}

/// The names of one workspace, all derived from its slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceNames {
    slug: String,
    prefix: String,
}

impl WorkspaceNames {
    pub fn new(slug: impl Into<String>) -> Result<Self, EngineError> {
        let slug = slug.into();
        if slug.len() > MAX_SLUG_LEN || DnsLabel::new(slug.as_str()).is_err() {
            return Err(invalid(
                "workspace slug",
                "expected a-z 0-9 - (not at the ends), 53 characters at most",
            ));
        }
        let prefix = format!("ws-{slug}");
        Ok(Self { slug, prefix })
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    /// `ws-<slug>`: the prefix of every object of the workspace.
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// `ws-<slug>-web`: the alias of the web entry point on the edge network.
    pub fn web_alias(&self) -> DnsLabel {
        DnsLabel(format!("{}-web", self.prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_names_are_strict_when_given_and_lenient_when_observed() {
        assert!(ContainerName::new("ws-demo_app.1").is_ok());
        for bad in ["", "-rm", ".x", "a b", "a/b", "a\n", "A", "é", "--all"] {
            assert!(ContainerName::new(bad).is_err(), "{bad:?}");
        }
        assert!(ContainerName::new("a".repeat(129)).is_err());
        assert!(VolumeName::observed("ws-demo_Data").is_ok());
        for bad in ["", "-f", "a b", "a;b", "a\u{1b}[0m", "$(x)"] {
            let err = NetworkName::observed(bad).unwrap_err();
            assert_eq!(err.variant(), "untrusted_output");
        }
        assert!(NetworkName::observed("a".repeat(5000)).is_err());
    }

    #[test]
    fn slug_length_keeps_the_alias_in_one_dns_label() {
        let longest = WorkspaceNames::new("a".repeat(53)).unwrap();
        assert_eq!(longest.web_alias().as_str().len(), 60);
        assert!(DnsLabel::new(longest.web_alias().as_str()).is_ok());
        for bad in ["", "-a", "a-", "A", "a_b", "a.b", &"a".repeat(54)] {
            assert!(WorkspaceNames::new(bad).is_err(), "{bad:?}");
        }
        assert_eq!(WorkspaceNames::new("demo").unwrap().prefix(), "ws-demo");
    }

    #[test]
    fn dns_labels() {
        assert!(DnsLabel::new("ws-demo-web").is_ok());
        for bad in ["", "a_b", "a.b", "-a", "a-", &"a".repeat(64)] {
            assert!(DnsLabel::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn image_references_need_a_registry() {
        let digest = "a".repeat(64);
        for ok in [
            "docker.io/library/alpine:3.22".to_string(),
            "localhost/app".into(),
            "registry.example.com:5000/team/app:1.0-rc_1".into(),
            format!("docker.io/library/alpine@sha256:{digest}"),
            format!("docker.io/library/alpine:3.22@sha256:{digest}"),
        ] {
            assert!(ImageRef::new(ok.as_str()).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "alpine",
            "library/alpine",
            "--privileged",
            "-v/x.y/z",
            "dir:/tmp/image",
            "oci-archive:/tmp/a.tar",
            "containers-storage:docker.io/a/b",
            "docker.io/a b",
            "docker.io/a:",
            "docker.io/A",
            "docker.io//a",
            "docker.io/../a",
            "docker.io/a@sha256:xyz",
            "docker.io/a:-t",
        ] {
            assert!(ImageRef::new(bad).is_err(), "{bad:?}");
        }
        assert!(ImageRef::new(format!("localhost/a@sha256:{digest}"))
            .unwrap()
            .is_pinned());
    }

    #[test]
    fn identifiers_reject_option_like_values() {
        assert!(ContainerId::new("-f").is_err());
        assert!(ContainerId::new("6e0ab36f1bb9").is_ok());
        assert!(ImageId::new("sha256:0123abcd").is_ok());
        assert!(ImageId::new("").is_err());
    }
}
