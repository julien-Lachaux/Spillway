//! Cleaning of text that a container may have written.

/// Longest log line kept, in characters. The rest of the line is dropped.
pub const MAX_LOG_LINE_CHARS: usize = 4096;

/// Remove control characters (terminal escapes included) and bidirectional overrides, turn
/// tabs into spaces, and keep at most `max_chars` characters.
pub fn clean_text(text: &str, max_chars: usize) -> String {
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_bidi_control(*c))
        .take(max_chars)
        .collect()
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escapes_and_bidi_overrides() {
        assert_eq!(
            clean_text("a\u{1b}[31mb\r\n\0\u{9b}c\u{202e}d\te", 100),
            "a[31mbcd e"
        );
    }

    #[test]
    fn caps_the_length_in_characters() {
        assert_eq!(clean_text(&"é".repeat(10_000), 5), "ééééé");
    }
}
