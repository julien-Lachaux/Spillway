//! What changed between two texts, line by line, for the review of a covered file. The texts come
//! from an agent: nothing here interprets them, and characters that would hide something are
//! written out by the caller.

use serde::Serialize;

/// Unchanged lines shown around a change.
const CONTEXT: usize = 3;
/// Above, the changed part is given as removed then added: exact, only less fine.
const MAX_CELLS: usize = 4_000_000;
const NO_NEWLINE: &str = "\\ No newline at end of file";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Line {
    Same {
        text: String,
    },
    Added {
        text: String,
    },
    Removed {
        text: String,
    },
    /// Unchanged lines that are not shown.
    Skipped {
        count: usize,
    },
}

/// Two texts that differ only by their last line break have different lines.
fn lines(text: &str) -> Vec<&str> {
    let mut all: Vec<&str> = text.split('\n').collect();
    if all.last() == Some(&"") {
        all.pop();
    } else {
        all.push(NO_NEWLINE);
    }
    all
}

/// Every line, unchanged.
pub fn whole(text: &str) -> Vec<Line> {
    let same = |text: &&str| Line::Same {
        text: (*text).into(),
    };
    lines(text).iter().map(same).collect()
}

/// The lines removed from `before` and added in `after`, with those around them.
pub fn diff(before: &str, after: &str) -> Vec<Line> {
    let (a, b) = (lines(before), lines(after));
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (rest_a, rest_b) = (&a[start..], &b[start..]);
    let end = rest_a
        .iter()
        .rev()
        .zip(rest_b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let same = |text: &&str| Line::Same {
        text: (*text).into(),
    };
    let mut all: Vec<Line> = a[..start].iter().map(same).collect();
    middle(
        &rest_a[..rest_a.len() - end],
        &rest_b[..rest_b.len() - end],
        &mut all,
    );
    all.extend(a[a.len() - end..].iter().map(same));
    folded(all)
}

fn middle(a: &[&str], b: &[&str], out: &mut Vec<Line>) {
    let removed = |text: &str| Line::Removed { text: text.into() };
    let added = |text: &str| Line::Added { text: text.into() };
    let width = b.len() + 1;
    if (a.len() + 1).saturating_mul(width) > MAX_CELLS {
        out.extend(a.iter().map(|l| removed(l)));
        out.extend(b.iter().map(|l| added(l)));
        return;
    }
    // The length of the longest common sequence of what is left from (i, j).
    let mut longest = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            longest[i * width + j] = if a[i] == b[j] {
                longest[(i + 1) * width + j + 1] + 1
            } else {
                longest[(i + 1) * width + j].max(longest[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(Line::Same { text: a[i].into() });
            (i, j) = (i + 1, j + 1);
        } else if j == b.len()
            || (i < a.len() && longest[(i + 1) * width + j] >= longest[i * width + j + 1])
        {
            out.push(removed(a[i]));
            i += 1;
        } else {
            out.push(added(b[j]));
            j += 1;
        }
    }
}

/// Without the unchanged lines far from any change.
fn folded(all: Vec<Line>) -> Vec<Line> {
    let mut near = vec![false; all.len()];
    for (at, line) in all.iter().enumerate() {
        if !matches!(line, Line::Same { .. }) {
            let last = (at + CONTEXT).min(all.len() - 1);
            near[at.saturating_sub(CONTEXT)..=last].fill(true);
        }
    }
    let mut out = Vec::new();
    for (line, near) in all.into_iter().zip(near) {
        match out.last_mut() {
            _ if near => out.push(line),
            Some(Line::Skipped { count }) => *count += 1,
            _ => out.push(Line::Skipped { count: 1 }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One letter per kind, as `diff -u` writes them.
    fn shown(before: &str, after: &str) -> Vec<String> {
        diff(before, after)
            .into_iter()
            .map(|line| match line {
                Line::Same { text } => format!(" {text}"),
                Line::Added { text } => format!("+{text}"),
                Line::Removed { text } => format!("-{text}"),
                Line::Skipped { count } => format!("@{count}"),
            })
            .collect()
    }

    #[test]
    fn added_and_removed_lines_are_told_apart() {
        assert_eq!(
            shown("a\nb\nc\n", "a\nx\nc\nd\n"),
            [" a", "-b", "+x", " c", "+d"]
        );
        assert_eq!(shown("", "a\n"), ["+a"]);
        assert_eq!(shown("a\n", ""), ["-a"]);
        assert_eq!(shown("a\n", "a\n"), ["@1"]);
    }

    #[test]
    fn a_last_line_break_is_a_change() {
        assert_eq!(shown("a", "a\n"), [" a", "-\\ No newline at end of file"]);
        assert_eq!(whole("a\n").len(), 1);
        assert_eq!(whole("").len(), 0);
    }

    #[test]
    fn unchanged_lines_far_from_a_change_are_counted() {
        let before: String = (0..20).map(|i| format!("{i}\n")).collect();
        let after = before.replace("10\n", "ten\n");
        assert_eq!(
            shown(&before, &after),
            ["@7", " 7", " 8", " 9", "-10", "+ten", " 11", " 12", " 13", "@6"]
        );
    }

    #[test]
    fn a_change_too_large_to_compare_is_still_whole() {
        let side = |mark: &str| -> String { (0..3000).map(|i| format!("{mark}{i}\n")).collect() };
        let all = diff(&side("a"), &side("b"));
        let count = |added: bool| {
            let wanted = |l: &&Line| match l {
                Line::Added { .. } => added,
                Line::Removed { .. } => !added,
                _ => false,
            };
            all.iter().filter(wanted).count()
        };
        assert_eq!((count(false), count(true)), (3000, 3000));
    }
}
