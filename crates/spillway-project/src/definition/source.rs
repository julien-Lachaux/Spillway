//! TOML text to JSON tree, with the line of every value.

use serde_json::{Map, Number, Value};
use toml::de::{DeTable, DeValue};
use toml::Spanned;
use toml_parser::decoder::Encoding;
use toml_parser::parser::EventReceiver;
use toml_parser::{ErrorSink, Span};

use super::{too_deep_message, Report, MAX_DEPTH, TOO_DEEP_HINT};

/// Byte offset to 1-based line number.
pub(super) struct Lines(Vec<usize>);

impl Lines {
    pub(super) fn new(text: &str) -> Self {
        Lines(text.match_indices('\n').map(|(i, _)| i).collect())
    }

    pub(super) fn line(&self, offset: usize) -> u32 {
        let before = self.0.partition_point(|&newline| newline < offset);
        u32::try_from(before + 1).unwrap_or(u32::MAX)
    }
}

pub(super) struct ParseError {
    pub(super) line: Option<u32>,
    pub(super) message: String,
}

pub(super) struct Document<'i> {
    root: DeTable<'i>,
    lines: Lines,
}

impl<'i> Document<'i> {
    /// Call [`too_deep_at`] first: dropping a very deep tree could exhaust the stack.
    pub(super) fn parse(text: &'i str) -> Result<Self, ParseError> {
        let lines = Lines::new(text);
        match DeTable::parse(text) {
            Ok(root) => Ok(Document {
                root: root.into_inner(),
                lines,
            }),
            // Only the bare message: the full display quotes the source line.
            Err(error) => Err(ParseError {
                line: error.span().map(|span| lines.line(span.start)),
                message: error.message().replace('\n', ", "),
            }),
        }
    }

    /// The JSON tree, or `None` (and errors in the report) when TOML values have no JSON form.
    pub(super) fn to_tree(&self, report: &mut Report<'_>) -> Option<Value> {
        let errors = report.errors;
        let tree = table(&self.root, &mut Vec::new(), report);
        (report.errors == errors).then_some(tree)
    }

    /// Line of the key (tables, fields) or of the value (list items) at `path`.
    pub(super) fn line_of(&self, path: &[String]) -> Option<u32> {
        let (first, rest) = path.split_first()?;
        let (key, mut value) = self.root.get_key_value(first.as_str())?;
        let mut offset = key.span().start;
        for segment in rest {
            match value.get_ref() {
                DeValue::Table(entries) => {
                    let (key, next) = entries.get_key_value(segment.as_str())?;
                    offset = key.span().start;
                    value = next;
                }
                DeValue::Array(items) => {
                    value = items.get(segment.parse::<usize>().ok()?)?;
                    offset = value.span().start;
                }
                _ => return None,
            }
        }
        Some(self.lines.line(offset))
    }
}

fn table(entries: &DeTable<'_>, path: &mut Vec<String>, report: &mut Report<'_>) -> Value {
    let mut map = Map::new();
    for (key, item) in entries.iter() {
        path.push(key.get_ref().to_string());
        map.insert(key.get_ref().to_string(), value(item, path, report));
        path.pop();
    }
    Value::Object(map)
}

fn value(item: &Spanned<DeValue<'_>>, path: &mut Vec<String>, report: &mut Report<'_>) -> Value {
    let refuse = |report: &mut Report<'_>, message: &str, hint: &str| {
        report.error(path, "definition_parse_error", message, hint);
        Value::Null
    };
    match item.get_ref() {
        DeValue::String(text) => Value::String(text.to_string()),
        DeValue::Boolean(flag) => Value::Bool(*flag),
        DeValue::Integer(number) => match i64::from_str_radix(number.as_str(), number.radix()) {
            Ok(number) => Value::Number(number.into()),
            Err(_) => refuse(
                report,
                "the integer does not fit in 64 bits",
                "use a smaller number",
            ),
        },
        DeValue::Float(number) => match number.as_str().parse().ok().and_then(Number::from_f64) {
            Some(number) => Value::Number(number),
            None => refuse(
                report,
                "the number is not finite",
                "write an ordinary number",
            ),
        },
        DeValue::Datetime(_) => refuse(
            report,
            "TOML dates and times are not accepted",
            "write it as a string, between quotes",
        ),
        // `path` has one segment per level below the root, which is level 1.
        DeValue::Array(_) | DeValue::Table(_) if path.len() >= MAX_DEPTH => {
            report.error(
                path,
                "definition_too_deep",
                &too_deep_message(),
                TOO_DEEP_HINT,
            );
            Value::Null
        }
        DeValue::Table(entries) => table(entries, path, report),
        DeValue::Array(items) => {
            let mut list = Vec::with_capacity(items.len());
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string());
                list.push(value(item, path, report));
                path.pop();
            }
            Value::Array(list)
        }
    }
}

/// Offset of the first value nested too deep, found without building any tree.
///
/// It counts what is visible locally (headers, dotted keys, brackets), so it never exceeds the
/// real depth; [`Document::to_tree`] does the exact check on a tree this scan keeps small.
pub(super) fn too_deep_at(text: &str) -> Option<usize> {
    let tokens = toml_parser::Source::new(text).lex().into_vec();
    let mut scan = DepthScan {
        base: 1,
        value: 1,
        ..DepthScan::default()
    };
    toml_parser::parser::parse_document(&tokens, &mut scan, &mut ());
    scan.found
}

#[derive(Default)]
struct DepthScan {
    /// Level of the table or list being read.
    base: usize,
    /// Level holding the next value (deeper than `base` after a dotted key).
    value: usize,
    keys: usize,
    parents: Vec<usize>,
    found: Option<usize>,
}

impl DepthScan {
    fn check(&mut self, level: usize, span: Span) -> bool {
        if level > MAX_DEPTH {
            self.found.get_or_insert(span.start());
        }
        level <= MAX_DEPTH
    }

    fn header(&mut self, extra: usize, span: Span) {
        self.parents.clear();
        self.base = 1 + self.keys + extra;
        self.value = self.base;
        self.keys = 0;
        self.check(self.base, span);
    }

    fn open(&mut self, span: Span) -> bool {
        self.parents.push(self.base);
        self.base = self.value + 1;
        self.value = self.base;
        self.keys = 0;
        self.check(self.base, span)
    }

    fn close(&mut self) {
        self.base = self.parents.pop().unwrap_or(self.base);
        self.value = self.base;
        self.keys = 0;
    }
}

impl EventReceiver for DepthScan {
    fn std_table_open(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.keys = 0;
    }
    fn std_table_close(&mut self, span: Span, _: &mut dyn ErrorSink) {
        self.header(0, span);
    }
    fn array_table_open(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.keys = 0;
    }
    fn array_table_close(&mut self, span: Span, _: &mut dyn ErrorSink) {
        self.header(1, span);
    }
    fn inline_table_open(&mut self, span: Span, _: &mut dyn ErrorSink) -> bool {
        self.open(span)
    }
    fn inline_table_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.close();
    }
    fn array_open(&mut self, span: Span, _: &mut dyn ErrorSink) -> bool {
        self.open(span)
    }
    fn array_close(&mut self, _: Span, _: &mut dyn ErrorSink) {
        self.close();
    }
    fn simple_key(&mut self, _: Span, _: Option<Encoding>, _: &mut dyn ErrorSink) {
        self.keys += 1;
    }
    fn key_val_sep(&mut self, span: Span, _: &mut dyn ErrorSink) {
        self.value = self.base + self.keys.saturating_sub(1);
        self.keys = 0;
        self.check(self.value, span);
    }
}
