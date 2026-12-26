//! The server name a TLS client asks for, read in the clear part of its first message. Nothing is
//! decrypted. The bytes come from an isolated container: they are chosen to get out.

/// Longest first message looked at. Real ones have about 2 KiB.
pub const MAX_BYTES: usize = 32 * 1024;

const RECORD_HANDSHAKE: u8 = 22;
const CLIENT_HELLO: u8 = 1;
const EXTENSION_SERVER_NAME: usize = 0;
const HOST_NAME: usize = 0;

#[derive(Debug, PartialEq, Eq)]
pub enum Hello {
    /// The message is not complete yet.
    Partial,
    /// It is not the first message of a TLS client, or it names no server.
    Unnamed,
    Named(String),
}

/// Takes big-endian lengths and the bytes they count.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn number(&mut self, bytes: usize) -> Option<usize> {
        let taken = self.take(bytes)?;
        Some(taken.iter().fold(0, |n, b| (n << 8) | usize::from(*b)))
    }

    fn block(&mut self, length_bytes: usize) -> Option<Reader<'a>> {
        let length = self.number(length_bytes)?;
        self.take(length).map(Reader)
    }
}

pub fn read(bytes: &[u8]) -> Hello {
    // The message may be cut into several records.
    let mut message = Vec::new();
    let mut records = Reader(bytes);
    loop {
        let wanted = match message[..] {
            [kind, ..] if kind != CLIENT_HELLO => return Hello::Unnamed,
            [_, a, b, c, ..] => {
                Some(4 + ((usize::from(a) << 16) | (usize::from(b) << 8) | usize::from(c)))
            }
            _ => None,
        };
        if wanted.is_some_and(|wanted| message.len() >= wanted) {
            return server_name(&message[4..]).map_or(Hello::Unnamed, Hello::Named);
        }
        if records
            .0
            .first()
            .is_some_and(|kind| *kind != RECORD_HANDSHAKE)
        {
            return Hello::Unnamed;
        }
        let record = records.take(3).and_then(|_| records.block(2));
        match record {
            Some(Reader([])) => return Hello::Unnamed,
            Some(record) => message.extend_from_slice(record.0),
            None => return Hello::Partial,
        }
    }
}

fn server_name(body: &[u8]) -> Option<String> {
    let mut body = Reader(body);
    body.take(2 + 32)?; // version, random
    body.block(1)?; // session
    body.block(2)?; // ciphers
    body.block(1)?; // compressions
    let mut extensions = body.block(2)?;
    let mut found = None;
    while !extensions.0.is_empty() {
        let kind = extensions.number(2)?;
        let mut data = extensions.block(2)?;
        if kind != EXTENSION_SERVER_NAME {
            continue;
        }
        let mut names = data.block(2)?;
        // One name, once: what a server does with more is not known.
        if found.is_some() || names.number(1)? != HOST_NAME {
            return None;
        }
        let name = names.block(2)?;
        if !names.0.is_empty() || !data.0.is_empty() {
            return None;
        }
        found = Some(String::from_utf8(name.0.to_vec()).ok()?);
    }
    found
}

/// The first message of a client that asks for `names`, cut into records of `record` bytes.
#[cfg(test)]
pub fn sample(names: &[&str], record: usize) -> Vec<u8> {
    fn block(length_bytes: usize, data: &[u8]) -> Vec<u8> {
        let length = data.len().to_be_bytes();
        [&length[length.len() - length_bytes..], data].concat()
    }
    let mut extensions = vec![0, 23, 0, 0];
    for name in names {
        let entry = [&[0][..], &block(2, name.as_bytes())].concat();
        extensions.extend([&[0, 0][..], &block(2, &block(2, &entry))].concat());
    }
    let body = [
        &[3, 3][..],
        &[7; 32],
        &block(1, &[1; 32]),
        &block(2, &[0x13, 1]),
        &block(1, &[0]),
        &block(2, &extensions),
    ]
    .concat();
    let message = [&[1][..], &block(3, &body)].concat();
    message
        .chunks(record)
        .flat_map(|part| [&[22, 3, 1][..], &block(2, part)].concat())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_read_however_the_message_is_cut() {
        for record in [1, 3, 50, 16384] {
            let bytes = sample(&["api.example.com"], record);
            assert_eq!(read(&bytes), Hello::Named("api.example.com".into()));
            for end in 0..bytes.len() {
                assert_eq!(read(&bytes[..end]), Hello::Partial, "{record} {end}");
            }
        }
    }

    #[test]
    fn what_is_not_a_plain_hello_has_no_name() {
        let good = sample(&["api.example.com"], 16384);
        assert_eq!(read(&sample(&[], 16384)), Hello::Unnamed);
        assert_eq!(
            read(&sample(&["a.example.com", "b.example.com"], 16384)),
            Hello::Unnamed
        );
        assert_eq!(read(b"GET / HTTP/1.1\r\n\r\n"), Hello::Unnamed);
        assert_eq!(read(b"SSH-2.0-x\r\n"), Hello::Unnamed);
        // An empty record, again and again, is no progress.
        assert_eq!(read(&[22, 3, 1, 0, 0]), Hello::Unnamed);
        // Another handshake message.
        let mut other = good.clone();
        other[5] = 2;
        assert_eq!(read(&other), Hello::Unnamed);
        // Lengths that lie never panic, whatever byte is wrong.
        for at in 0..good.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut wrong = good.clone();
                wrong[at] = value;
                read(&wrong);
            }
        }
    }
}
