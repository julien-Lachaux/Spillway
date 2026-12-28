//! What `ssh` says on its standard error. It writes a byte that is not ASCII as `\` and three
//! octal digits: `H\364te inconnu` on a French Windows, whose messages are not in UTF-8.

use spillway_routing::plain;

/// One line of `ssh`, with its letters back. Only a letter replaces a code: never a control
/// character, nor one that could not be seen. The rest of the line is not cleaned.
pub fn words(line: &[u8]) -> String {
    let line = String::from_utf8_lossy(line);
    let mut out = String::with_capacity(line.len());
    let mut rest = &*line;
    while let Some(at) = rest.find('\\') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let mut bytes = Vec::new();
        let mut after = from;
        while let Some(byte) = code(after) {
            bytes.push(byte);
            after = &after[4..];
        }
        if bytes.is_empty() {
            // `ssh` doubles a `\` of its own: what follows is not a code.
            let kept = if from.starts_with(r"\\") { 2 } else { 1 };
            out.push_str(&from[..kept]);
            rest = &from[kept..];
            continue;
        }
        let codes = &from[..from.len() - after.len()];
        let letters = String::from_utf8(bytes)
            .or_else(|e| system(e.as_bytes()).ok_or(e))
            .ok()
            .filter(|l| !l.contains(|c: char| c.is_ascii()) && plain(l) == *l);
        out.push_str(letters.as_deref().unwrap_or(codes));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The byte of the code that `text` starts with, unless it is ASCII.
fn code(text: &str) -> Option<u8> {
    let digits = text.strip_prefix('\\')?.get(..3)?;
    if !digits.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return None;
    }
    u8::from_str_radix(digits, 8).ok().filter(|b| !b.is_ascii())
}

/// In the code page of the messages of Windows.
#[cfg(windows)]
fn system(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MB_ERR_INVALID_CHARS};

    let length = i32::try_from(bytes.len()).ok()?;
    // Never more units than bytes.
    let mut wide = vec![0u16; bytes.len()];
    // SAFETY: both buffers have the length that is given.
    let written = unsafe {
        MultiByteToWideChar(
            CP_ACP,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            length,
            wide.as_mut_ptr(),
            length,
        )
    };
    let written = usize::try_from(written).ok().filter(|n| *n > 0)?;
    String::from_utf16(&wide[..written]).ok()
}

#[cfg(not(windows))]
fn system(_: &[u8]) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> String {
        words(line.as_bytes())
    }

    #[test]
    fn letters_come_back() {
        assert_eq!(read(r"H\303\264te \303\251teint"), "Hôte éteint");
        assert_eq!(read(r"\\\303\264"), r"\\ô");
        assert_eq!(read("no code"), "no code");
    }

    #[test]
    fn what_is_not_a_letter_stays_a_code() {
        for line in [
            // An escape, a line feed, and a letter of ASCII.
            r"\033[31m",
            r"a\012b",
            r"\101",
            // In UTF-8: a control character, and a mark that turns the text around.
            r"\302\205",
            r"\342\200\256",
            // A path, whose `\` is doubled, and what only looks like a code.
            r"C:\\303\\264",
            r"\30",
            r"\",
            r"\477",
            r"\30é",
        ] {
            assert_eq!(read(line), line);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_code_page_of_windows_is_read() {
        use windows_sys::Win32::Globalization::GetACP;

        // SAFETY: it takes nothing.
        if unsafe { GetACP() } == 1252 {
            assert_eq!(read(r"H\364te inconnu"), "Hôte inconnu");
            // A control character there.
            assert_eq!(read(r"\201"), r"\201");
        }
        assert!(!read(r"H\364te \201").contains(char::is_control));
    }
}
