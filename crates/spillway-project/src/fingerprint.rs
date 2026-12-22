//! SHA-256 fingerprints: exact bytes for binaries, line-ending-neutral for managed files.

use std::io::{self, Read};

use sha2::{Digest, Sha256};

/// A SHA-256 being computed.
#[derive(Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    pub fn hex(self) -> String {
        self.0
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// Lowercase hexadecimal SHA-256 of everything `reader` gives.
pub fn of_reader(mut reader: impl Read) -> io::Result<String> {
    let mut hasher = Hasher::default();
    let mut buf = vec![0; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return Ok(hasher.hex()),
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Fingerprint of a managed file: its UTF-8 text with `CRLF` turned into `LF`, so that a checkout
/// with `core.autocrlf` keeps the same one. `None` when the content is not UTF-8.
pub fn of_text(content: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(content).ok()?;
    let mut hasher = Hasher::default();
    hasher.update(text.replace("\r\n", "\n").as_bytes());
    Some(hasher.hex())
}

/// Whether `s` is a SHA-256 as we write it: 64 lowercase hexadecimal digits.
pub fn is_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn known_values() {
        assert_eq!(of_text(b"").unwrap(), EMPTY);
        assert_eq!(of_text(b"abc").unwrap(), ABC);
        assert_eq!(of_reader(&b"abc"[..]).unwrap(), ABC);
    }

    #[test]
    fn crlf_and_lf_give_the_same_text_fingerprint_only() {
        assert_eq!(of_text(b"a\r\nb\r\n"), of_text(b"a\nb\n"));
        assert_ne!(of_text(b"a\rb"), of_text(b"a\nb"));
        assert_ne!(
            of_reader(&b"a\r\n"[..]).unwrap(),
            of_reader(&b"a\n"[..]).unwrap()
        );
    }

    #[test]
    fn non_utf8_text_is_refused() {
        assert_eq!(of_text(&[0xff, 0xfe]), None);
    }

    #[test]
    fn sha256_shape() {
        assert!(is_sha256(ABC));
        assert!(!is_sha256(&ABC.to_uppercase()));
        assert!(!is_sha256(&ABC[1..]));
        assert!(!is_sha256(&format!("{}g", &ABC[1..])));
    }
}
