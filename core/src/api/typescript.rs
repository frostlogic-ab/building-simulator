//! Turns the messages into TypeScript types for the app.
//!
//! It goes by way of their JSON Schemas, which follow what serde does. It knows
//! only the kinds of schema that the messages use, and panics on any other, so a
//! type can never come out wrong without anyone noticing.

use std::fmt::Write;

use schemars::generate::SchemaSettings;
use serde_json::{Map, Value};

use super::SUBPROTOCOL;
use super::protocol::{ClientMessage, ServerMessage};

const HEADER: &str = "\
// Made from core/src/api/protocol.rs. Do not change it here. To write it again:
// cargo run -p bsim-core --example write_api_types
";

/// The content of `app/src/shared/api.ts`.
///
/// # Panics
/// If a message has a type that this module does not know.
pub fn typescript() -> String {
    // A field that serde may leave out is optional.
    let settings = SchemaSettings::draft2020_12().for_serialize();
    let mut generator = settings.into_generator();
    generator.subschema_for::<ClientMessage>();
    generator.subschema_for::<ServerMessage>();

    let mut text = HEADER.to_owned();
    text += "\n/** The client offers this subprotocol, and the key as a second one. */\n";
    writeln!(text, "export const SUBPROTOCOL = '{SUBPROTOCOL}'").expect("a String takes any text");
    let mut definitions: Vec<_> = generator.take_definitions(true).into_iter().collect();
    definitions.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, schema) in definitions {
        let schema = fields(&schema);
        let value = type_of(schema, "");
        write!(
            text,
            "\n{}export type {name} ={}{value}\n",
            comment(schema, ""),
            if value.starts_with('\n') { "" } else { " " }
        )
        .expect("a String takes any text");
    }
    text
}

fn fields(schema: &Value) -> &Map<String, Value> {
    let fields = schema.as_object();
    fields.unwrap_or_else(|| panic!("not a schema that this module knows: {schema}"))
}

/// The description as a comment above a type or a field.
fn comment(schema: &Map<String, Value>, indent: &str) -> String {
    let Some(text) = schema.get("description").and_then(Value::as_str) else {
        return String::new();
    };
    let text = text.replace("*/", "*\\/");
    if text.contains('\n') {
        let lines = text.lines().map(|line| format!("{indent} * {line}"));
        let lines: Vec<_> = lines.map(|line| line.trim_end().to_owned()).collect();
        format!("{indent}/**\n{}\n{indent} */\n", lines.join("\n"))
    } else {
        format!("{indent}/** {text} */\n")
    }
}

fn type_of(schema: &Map<String, Value>, indent: &str) -> String {
    let mut parts = Vec::new();
    for (keyword, value) in schema {
        let part = match keyword.as_str() {
            "$ref" => {
                let path = value.as_str().unwrap_or_default();
                path.rsplit('/').next().unwrap_or_default().to_owned()
            }
            "oneOf" | "anyOf" => variants(value, indent),
            "enum" => union(value, literal),
            "const" => literal(value),
            // The value itself says more than its type.
            "type" if schema.contains_key("const") || schema.contains_key("enum") => continue,
            "type" if value.is_array() => union(value, |it| named(it, schema, indent)),
            "type" => named(value, schema, indent),
            // These say more about a "type", or cannot be said in TypeScript.
            "properties"
            | "required"
            | "additionalProperties"
            | "patternProperties"
            | "items"
            | "description"
            | "default"
            | "format"
            | "pattern"
            | "minimum"
            | "maximum"
            | "minLength"
            | "maxLength"
            | "minItems"
            | "maxItems" => continue,
            _ => panic!("the keyword {keyword} is not known: {schema:?}"),
        };
        parts.push(part);
    }
    assert!(!parts.is_empty(), "nothing says what this is: {schema:?}");
    // A union binds less tightly than an intersection.
    if parts.len() > 1 {
        for part in &mut parts {
            if part.contains("| ") {
                *part = format!("({part})");
            }
        }
    }
    parts.join(" & ")
}

fn union(options: &Value, type_of: impl Fn(&Value) -> String) -> String {
    let options = options.as_array().expect("a list of options");
    let options: Vec<_> = options.iter().map(type_of).collect();
    options.join(" | ")
}

/// A union with each option on a line of its own, if any has something to say.
fn variants(options: &Value, indent: &str) -> String {
    let inner = format!("{indent}  ");
    let is_plain = |it: &Value| comment(fields(it), "").is_empty();
    if options.as_array().is_some_and(|it| it.iter().all(is_plain)) {
        return union(options, |it| type_of(fields(it), indent));
    }
    let options = options.as_array().expect("a list of options").iter();
    let options = options.map(fields).map(|it| {
        let comment = comment(it, &inner);
        format!("\n{comment}{inner}| {}", type_of(it, &inner))
    });
    options.collect()
}

fn literal(value: &Value) -> String {
    match value {
        Value::String(text) => format!("'{text}'"),
        _ => value.to_string(),
    }
}

/// The type that the keyword "type" names.
fn named(name: &Value, schema: &Map<String, Value>, indent: &str) -> String {
    match name.as_str() {
        Some("string") => "string".to_owned(),
        Some("number" | "integer") => "number".to_owned(),
        Some("boolean") => "boolean".to_owned(),
        Some("null") => "null".to_owned(),
        Some("array") => {
            let items = type_of(fields(&schema["items"]), indent);
            if items.contains([' ', '\n']) {
                format!("({items})[]")
            } else {
                format!("{items}[]")
            }
        }
        Some("object") => object(schema, indent),
        _ => panic!("the type {name} is not known"),
    }
}

fn object(schema: &Map<String, Value>, indent: &str) -> String {
    let Some(properties) = schema.get("properties") else {
        // A map. Its keys can have a pattern, which TypeScript cannot check.
        let patterns = schema.get("patternProperties").map(fields);
        let values = patterns
            .and_then(|patterns| patterns.values().next())
            .or_else(|| schema.get("additionalProperties"))
            .unwrap_or_else(|| panic!("an object without fields: {schema:?}"));
        return format!("Record<string, {}>", type_of(fields(values), indent));
    };
    let required = schema.get("required").and_then(Value::as_array);
    let is_required = |name: &str| required.is_some_and(|it| it.iter().any(|it| it == name));
    let inner = format!("{indent}  ");
    let mut text = "{\n".to_owned();
    for (name, property) in fields(properties) {
        let property = fields(property);
        text += &comment(property, &inner);
        let value = type_of(property, &inner);
        text += &if is_required(name) {
            format!("{inner}{name}: {value}\n")
        } else {
            // serde leaves the field out instead of writing null.
            let value = value.strip_suffix(" | null").unwrap_or(&value);
            format!("{inner}{name}?: {value}\n")
        };
    }
    text + indent + "}"
}
