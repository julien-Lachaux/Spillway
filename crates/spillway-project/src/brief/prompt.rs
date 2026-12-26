//! The brief prompt, generated from the schema so that nobody has to keep the two in step.

use std::fmt::Write;

use serde_json::{Map, Value};

use crate::definition::{schema, MAX_BYTES};

/// The prompt to give to a model, with the person's starting prompt.
pub fn prompt() -> String {
    let mut prompt = generate(schema::schema());
    let at = prompt.find("\n## Smallest valid answer");
    prompt.insert_str(at.unwrap_or(prompt.len()), &catalogue());
    prompt
}

/// The only names the tables of agents and conventions accept: the installed catalogue's.
fn catalogue() -> String {
    let catalog = crate::catalog::keys();
    let list = |keys: &[String]| {
        let quoted: Vec<_> = keys.iter().map(|k| format!("`{k}`")).collect();
        quoted.join(", ")
    };
    format!(
        "\n## Catalogue keys\n\n\
         These tables accept these names only:\n\n\
         - `/agents` and `/agents/roles`: {}\n\
         - `/conventions`: {}\n",
        list(&catalog.agents),
        list(&catalog.conventions)
    )
}

/// A pure function of the schema: same schema, same bytes.
pub(super) fn generate(root: &Value) -> String {
    let mut prompt = Prompt {
        root,
        out: format!(
            "# Describe a project for Spillway\n\n\
             Describe the software project of the starting prompt, given with this message, as one \
             JSON object.\n\n\
             - Reply with the JSON object and nothing else: no text around it, no comment in it.\n\
             - Use only the fields listed below. Any other field is refused.\n\
             - Keep the answer under {MAX_BYTES} bytes.\n"
        ),
    };
    if let Some(text) = root["description"].as_str() {
        prompt.line(&format!("\n{text}"));
    }
    prompt.line("\n## Fields\n\nEach field is named by its JSON pointer.");
    prompt.fields(root, "", true);
    prompt.named_values();
    prompt.rules();
    let smallest = serde_json::to_string_pretty(&prompt.smallest(root)).unwrap_or_default();
    prompt.line(&format!(
        "\n## Smallest valid answer\n\n```json\n{smallest}\n```"
    ));
    prompt.out
}

struct Prompt<'s> {
    root: &'s Value,
    out: String,
}

impl<'s> Prompt<'s> {
    fn line(&mut self, text: &str) {
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// The target of a `$ref`, with its name; `None` for any other subschema.
    fn target(&self, node: &'s Value) -> Option<(&'s str, &'s Value)> {
        let pointer = node["$ref"].as_str()?.strip_prefix('#')?;
        let name = pointer.rsplit('/').next()?;
        Some((name, self.root.pointer(pointer)?))
    }

    fn resolve(&self, mut node: &'s Value) -> &'s Value {
        while let Some((_, target)) = self.target(node) {
            node = target;
        }
        node
    }

    /// Every field below `node`, an object at `pointer`. `certain`: a valid answer always has it.
    fn fields(&mut self, node: &'s Value, pointer: &str, certain: bool) {
        let node = self.resolve(node);
        let required = |name: &str| {
            let list = node["required"].as_array();
            list.is_some_and(|names| names.iter().any(|n| n == name))
        };
        for (name, field) in node["properties"].as_object().into_iter().flatten() {
            let presence = match (required(name), certain) {
                (true, true) => "required".to_string(),
                (true, false) => format!("required when `{pointer}` is present"),
                (false, _) => "optional".to_string(),
            };
            let at = format!("{pointer}/{name}");
            self.field(field, &at, &presence);
            self.below(field, &at, certain && required(name));
        }
    }

    /// The fields inside a field: of an object, of the entries of a map, of the items of a list.
    fn below(&mut self, field: &'s Value, pointer: &str, certain: bool) {
        let node = self.resolve(field);
        self.fields(node, pointer, certain);
        self.fields(
            &node["additionalProperties"],
            &format!("{pointer}/<key>"),
            false,
        );
        self.fields(&node["items"], &format!("{pointer}/<n>"), false);
    }

    fn field(&mut self, field: &'s Value, pointer: &str, presence: &str) {
        self.line(&format!("\n### `{pointer}` ({presence})\n"));
        self.line(&format!("- Value: {}", self.shape(field)));
        let node = self.resolve(field);
        if node["propertyNames"].is_object() {
            self.line(&format!(
                "- Each name: {}",
                self.shape(&node["propertyNames"])
            ));
        }
        if node["additionalProperties"].is_object() {
            self.line(&format!(
                "- Each value: {}",
                self.shape(&node["additionalProperties"])
            ));
        }
        self.about(field);
    }

    /// Description, default and examples of a subschema, or of what it refers to.
    fn about(&mut self, field: &'s Value) {
        let node = self.resolve(field);
        let own = |key: &str| field.get(key).or_else(|| node.get(key));
        if let Some(text) = own("description").and_then(Value::as_str) {
            self.line(&format!("- Meaning: {text}"));
        }
        if let Some(value) = own("default") {
            self.line(&format!("- Default: `{value}`"));
        }
        if let Some(examples) = own("examples").and_then(Value::as_array) {
            let list: Vec<_> = examples.iter().map(|e| format!("`{e}`")).collect();
            self.line(&format!("- Examples: {}", list.join(", ")));
        }
    }

    /// The accepted values in words.
    fn shape(&self, node: &'s Value) -> String {
        if let Some((name, target)) = self.target(node) {
            return if target["description"].is_string() {
                format!("`{name}` (see Named values)")
            } else {
                self.shape(target)
            };
        }
        if let Some(value) = node.get("const") {
            return format!("exactly `{value}`");
        }
        if let Some(values) = node["enum"].as_array() {
            let list: Vec<_> = values.iter().map(|v| format!("`{v}`")).collect();
            return format!("one of {}", list.join(", "));
        }
        if let Some(branches) = node["anyOf"].as_array() {
            let list: Vec<_> = branches.iter().map(|b| self.shape(b)).collect();
            return list.join("; or ");
        }
        let mut text = match node["type"].as_str() {
            Some("array") => "list",
            Some("boolean") => "`true` or `false`",
            Some("object") => "object",
            Some(name) => name,
            None => "string",
        }
        .to_string();
        let range = |least: &str, most: &str| {
            let one = |key: &str| node[key].as_i64();
            Some(match (one(least), one(most)) {
                (Some(least), Some(most)) => format!("{least} to {most}"),
                (Some(least), None) => format!("at least {least}"),
                (None, Some(most)) => format!("at most {most}"),
                (None, None) => return None,
            })
        };
        // Writing to a String cannot fail.
        for (least, most, unit) in [
            ("minimum", "maximum", ""),
            ("minLength", "maxLength", " characters"),
            ("minItems", "maxItems", " items"),
            ("minProperties", "maxProperties", " entries"),
        ] {
            if let Some(range) = range(least, most) {
                let _ = write!(text, ", {range}{unit}");
            }
        }
        if let Some(title) = node["title"].as_str() {
            let _ = write!(text, ", {title}");
        }
        if let Some(pattern) = node["pattern"].as_str() {
            let _ = write!(text, ", matching `{pattern}`");
        }
        if let Some(pattern) = node["not"]["pattern"].as_str() {
            let _ = write!(text, ", not matching `{pattern}`");
        }
        if node["uniqueItems"] == true {
            text.push_str(", never the same item twice");
        }
        let first = node["prefixItems"].as_array().into_iter().flatten();
        for (index, item) in first.enumerate() {
            let _ = write!(text, "; item {}: {}", index + 1, self.shape(item));
        }
        if node["items"].is_object() {
            let which = if node["prefixItems"].is_array() {
                "each other item"
            } else {
                "each item"
            };
            let _ = write!(text, "; {which}: {}", self.shape(&node["items"]));
        }
        text
    }

    fn named_values(&mut self) {
        let definitions = self.root["$defs"].as_object().into_iter().flatten();
        let named: Vec<_> = definitions
            .filter(|(_, node)| node["description"].is_string())
            .collect();
        if named.is_empty() {
            return;
        }
        self.line("\n## Named values");
        for (name, node) in named {
            self.line(&format!("\n### `{name}`\n"));
            self.line(&format!("- Value: {}", self.shape(node)));
            self.about(node);
        }
    }

    fn rules(&mut self) {
        let rules = self.root["allOf"].as_array().into_iter().flatten();
        let texts: Vec<_> = rules
            .filter_map(|rule| rule["description"].as_str())
            .collect();
        if texts.is_empty() {
            return;
        }
        self.line("\n## Rules between fields\n");
        for text in texts {
            self.line(&format!("- {text}"));
        }
    }

    /// The required fields only, each with its constant or its first example.
    fn smallest(&self, field: &'s Value) -> Value {
        let node = self.resolve(field);
        if let Some(value) = node.get("const") {
            return value.clone();
        }
        if let Some(example) = field["examples"].get(0).or_else(|| node["examples"].get(0)) {
            return example.clone();
        }
        let names = node["required"].as_array().into_iter().flatten();
        let map: Map<String, Value> = names
            .filter_map(Value::as_str)
            .map(|name| (name.to_string(), self.smallest(&node["properties"][name])))
            .collect();
        Value::Object(map)
    }
}
