//! Text from a repository, a forge, an environment or a model, shown to a person who decides from
//! what they read.

/// Whether `c` shows nothing, or changes the order of the text around it: what is read would not
/// be what is written. A joiner of emoji is one of them; a variation of a visible character is not.
pub fn is_hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{feff}'
        // Letters without a shape.
        | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{ffa0}'
        | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e01ef}')
}

/// The text on one line, with what a terminal would obey and what could not be seen spelled out.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() || is_hidden(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_seen_is_spelled_out() {
        assert_eq!(plain("a\n\x1b[31mb\u{202e}"), "a\\n\\u{1b}[31mb\\u{202e}");
        for c in [
            '\u{ad}',
            '\u{61c}',
            '\u{200d}',
            '\u{2063}',
            '\u{206a}',
            '\u{3164}',
            '\u{e0041}',
            '\u{e0100}',
        ] {
            let shown = format!("rm {}x", c.escape_unicode());
            assert_eq!(plain(&format!("rm {c}x")), shown);
        }
        // Accents, no-break spaces and the emoji style are plain text.
        for text in ["été 1\u{a0}?", "⚠\u{fe0f}", "한국어", "日本"] {
            assert_eq!(plain(text), text);
        }
    }
}
