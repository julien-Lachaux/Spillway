//! A model's JSON answer. Untrusted: bounded before parsing, then only ever data.

use std::fmt;

use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::toml::to_toml;
use crate::definition::{
    self, render_for_model, validate_toml, validate_tree, Context, Level, Problem,
    CURRENT_SCHEMA_VERSION, MAX_BYTES, MAX_DEPTH,
};

/// The TOML definition of a valid draft, or what is wrong with the answer. `label` names the
/// answer in the problems.
pub fn read_answer(label: &str, bytes: &[u8]) -> Result<String, Vec<Problem>> {
    if bytes.len() > MAX_BYTES {
        return Err(vec![definition::too_large(label)]);
    }
    let refuse = |line, code, message: &str, hint| {
        let mut problem = definition::file_problem(label, code, message, hint);
        problem.line = line;
        vec![problem]
    };
    const ONLY_JSON: &str = "reply with one JSON object only: no text around it, no comment";
    let text = std::str::from_utf8(bytes).map_err(|_| {
        refuse(
            None,
            "definition_parse_error",
            "the answer is not valid UTF-8",
            "send it as UTF-8 text",
        )
    })?;
    let (skipped, json) = unwrap(text);
    if too_deep(json) {
        return Err(refuse(
            None,
            "definition_too_deep",
            &definition::too_deep_message(),
            definition::TOO_DEEP_HINT,
        ));
    }
    let Strict(mut tree) = serde_json::from_str(json).map_err(|error| {
        let full = error.to_string();
        // The position is given apart, counted in the whole answer.
        let message = full.rsplit_once(" at line ").map_or(&*full, |(m, _)| m);
        let line = u32::try_from(skipped + error.line()).ok();
        refuse(
            line,
            "definition_parse_error",
            &format!(
                "invalid JSON at line {}, column {}: {message}",
                skipped + error.line(),
                error.column()
            ),
            ONLY_JSON,
        )
    })?;

    let mut problems = wrong_version(label, &mut tree);
    problems.extend(validate_tree(
        label,
        &tree,
        Level::Draft,
        &Context::default(),
    ));
    // A draft may miss decisions, but not name agents that nothing would ever write.
    problems.extend(definition::unknown_keys(label, &tree));
    for problem in &mut problems {
        if problem.code == "schema_version_missing" {
            problem.hint = version_hint();
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let toml = to_toml(&tree);
    // The TOML form can pass the size limit when the JSON did not.
    let mut problems = validate_toml(label, &toml, Level::Draft);
    if problems.is_empty() {
        return Ok(toml);
    }
    for problem in &mut problems {
        problem.line = None; // A line of a file nobody has.
    }
    Err(problems)
}

/// The message to send back to the model as is.
pub fn correction(problems: &[Problem]) -> String {
    format!(
        "{}\nReply with the whole corrected JSON object, and nothing else.\n",
        render_for_model(problems)
    )
}

fn version_hint() -> String {
    format!("write \"schema_version\": {CURRENT_SCHEMA_VERSION}")
}

/// Any other version is a slip of the model, not an old or a newer definition: report it as such,
/// and correct it so that the rest is checked in the same pass.
fn wrong_version(label: &str, tree: &mut Value) -> Vec<Problem> {
    match tree.get_mut("schema_version") {
        Some(found) if *found != CURRENT_SCHEMA_VERSION => {
            *found = CURRENT_SCHEMA_VERSION.into();
            let mut problem = definition::file_problem(
                label,
                "schema_violation",
                &format!("must be {CURRENT_SCHEMA_VERSION} (rule: const)"),
                &version_hint(),
            );
            problem.pointer = "/schema_version".into();
            vec![problem]
        }
        _ => vec![],
    }
}

/// The JSON text without what models often put around it (byte order mark, blank space, one code
/// fence), and the number of lines skipped before it.
fn unwrap(text: &str) -> (usize, &str) {
    let trimmed = text.trim_start_matches('\u{feff}').trim();
    let inside = trimmed
        .strip_prefix("```")
        .and_then(|rest| rest.strip_suffix("```"))
        .and_then(|rest| rest.split_once('\n'))
        .filter(|(language, _)| language.trim().chars().all(char::is_alphanumeric))
        .map(|(_, json)| json);
    let json = inside.unwrap_or(trimmed);
    // `json` is a slice of `text`: what precedes it is the difference of their starts.
    let before = &text[..json.as_ptr() as usize - text.as_ptr() as usize];
    (before.matches('\n').count(), json)
}

/// Whether lists and objects are nested over the limit, found without building anything.
fn too_deep(json: &str) -> bool {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for byte in json.bytes() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            _ if in_string => {}
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > MAX_DEPTH {
            return true;
        }
    }
    false
}

/// A JSON value where no object has the same key twice, and `300.0` is `300`.
struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor).map(Strict)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E: Error>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<Value, E> {
        // Below 2^53 every integer has an exact form.
        const EXACT: f64 = 9_007_199_254_740_992.0;
        Ok(if value.fract() == 0.0 && value.abs() < EXACT {
            (value as i64).into()
        } else {
            value.into()
        })
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut list = Vec::new();
        while let Some(Strict(item)) = items.next_element()? {
            list.push(item);
        }
        Ok(Value::Array(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let mut map = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            if map.contains_key(&key) {
                return Err(A::Error::custom(format!(
                    "the key \"{}\" appears twice in the same object",
                    definition::shorten(&key)
                )));
            }
            let Strict(value) = entries.next_value()?;
            map.insert(key, value);
        }
        Ok(Value::Object(map))
    }
}
