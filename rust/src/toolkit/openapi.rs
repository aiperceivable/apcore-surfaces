// OpenAPI $ref resolution and schema extraction utilities.
//
// Standalone functions for resolving JSON $ref pointers and extracting
// input/output schemas from OpenAPI operation objects.

use percent_encoding::percent_decode_str;
use serde_json::{json, Map, Value};
use tracing::warn;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SchemaReferenceMode {
    Legacy,
    Effective,
}

/// Decode a JSON Pointer token per RFC 6901.
///
/// `~1` → `/` and `~0` → `~` (order matters — `~1` must be decoded before `~0`
/// to prevent `~01` from becoming `/` instead of `~1`).
fn decode_pointer_token(token: &str) -> std::borrow::Cow<'_, str> {
    if token.contains('~') {
        std::borrow::Cow::Owned(token.replace("~1", "/").replace("~0", "~"))
    } else {
        std::borrow::Cow::Borrowed(token)
    }
}

/// Resolve a JSON `$ref` pointer like `#/components/schemas/Foo`.
///
/// Decodes RFC 6901 escape sequences in path segments (`~1` → `/`, `~0` → `~`).
/// Returns the resolved schema, or an empty object on failure.
pub fn resolve_ref(ref_string: &str, openapi_doc: &Value) -> Value {
    resolve_schema_reference(ref_string, openapi_doc, SchemaReferenceMode::Legacy)
}

/// Read a same-document URI fragment before applying the containing object's type rules.
pub(crate) fn resolve_local_pointer<'a>(
    reference: &str,
    document: &'a Value,
) -> Result<&'a Value, &'static str> {
    let fragment = reference
        .strip_prefix('#')
        .ok_or("expected a same-document JSON Pointer")?;
    let pointer = percent_decode_str(fragment)
        .decode_utf8()
        .map_err(|_| "fragment is not valid UTF-8")?;
    if !pointer.starts_with('/') {
        return Err("expected a same-document JSON Pointer");
    }
    document.pointer(&pointer).ok_or("pointer target not found")
}

pub(crate) fn display_effective_reference(reference: &str) -> &str {
    if reference.starts_with('#') {
        reference
    } else {
        "<external-ref>"
    }
}

fn resolve_schema_reference(
    ref_string: &str,
    openapi_doc: &Value,
    mode: SchemaReferenceMode,
) -> Value {
    if mode == SchemaReferenceMode::Effective {
        if let Ok(value) = resolve_local_pointer(ref_string, openapi_doc) {
            if value.is_object() || value.is_boolean() {
                return value.clone();
            }
        }
        warn!(
            ref_string = display_effective_reference(ref_string),
            "resolve_ref: pointer does not identify a schema"
        );
        return json!({});
    }
    if !ref_string.starts_with("#/") {
        warn!(
            ref_string,
            "resolve_ref: ignoring non-local $ref (must start with '#/')"
        );
        return json!({});
    }

    let parts: Vec<&str> = ref_string[2..].split('/').collect();
    let mut current = openapi_doc;

    for part in parts {
        let decoded = decode_pointer_token(part);
        match current.get(decoded.as_ref()) {
            Some(next) => current = next,
            None => {
                warn!(
                    ref_string,
                    part, "resolve_ref: path segment not found in document"
                );
                return json!({});
            }
        }
    }

    if current.is_object() {
        current.clone()
    } else {
        warn!(
            ref_string,
            "resolve_ref: resolved value is not an object — returning empty schema"
        );
        json!({})
    }
}

/// If `schema` contains a `$ref`, resolve it; otherwise return as-is.
pub fn resolve_schema(schema: &Value, openapi_doc: Option<&Value>) -> Value {
    if let (Some(doc), Some(ref_str)) = (openapi_doc, schema.get("$ref").and_then(|v| v.as_str())) {
        resolve_ref(ref_str, doc)
    } else {
        schema.clone()
    }
}

/// Recursively resolve all `$ref` pointers in a schema.
///
/// Handles `$ref`, `allOf`, `anyOf`, `oneOf`, `items`, `prefixItems`,
/// `properties`, `patternProperties`, `additionalProperties`, `not`,
/// and `if`/`then`/`else`.
/// Depth-limited: resolves through depth 16 (cuts off at depth > 16),
/// matching the Python and TypeScript implementations.
pub fn deep_resolve_refs(schema: &Value, openapi_doc: &Value, depth: usize) -> Value {
    deep_resolve_schema_refs(schema, openapi_doc, depth, SchemaReferenceMode::Legacy)
}

pub(crate) fn deep_resolve_schema_refs(
    schema: &Value,
    openapi_doc: &Value,
    depth: usize,
    mode: SchemaReferenceMode,
) -> Value {
    if depth > 16 {
        warn!(depth, "deep_resolve_refs: depth limit reached — returning schema as-is to prevent infinite recursion");
        return schema.clone();
    }

    // Keep sibling annotations visible to consumers that read the resolved
    // schema directly, such as apcore's x-sensitive redaction lookup.
    if let Some(ref_str) = schema.get("$ref").and_then(|v| v.as_str()) {
        let target = resolve_schema_reference(ref_str, openapi_doc, mode);
        let resolved = deep_resolve_schema_refs(&target, openapi_doc, depth + 1, mode);
        let siblings: serde_json::Map<String, Value> = schema
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(k, _)| k.as_str() != "$ref")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if siblings.is_empty() {
            return resolved;
        }
        // Siblings are walked at the SAME depth: following the reference has
        // already consumed a level and they are not a second hop.
        let walked = deep_resolve_schema_refs(&Value::Object(siblings), openapi_doc, depth, mode);
        if let Value::Object(walked) = walked {
            return merge_schema_ref_siblings(resolved, walked, mode);
        }
        return resolved;
    }

    let mut result = schema.clone();

    if let Some(obj) = result.as_object_mut() {
        // Resolve inside allOf/anyOf/oneOf
        for key in &["allOf", "anyOf", "oneOf"] {
            if let Some(Value::Array(items)) = obj.get(*key).cloned() {
                let resolved: Vec<Value> = items
                    .iter()
                    .map(|item| deep_resolve_schema_refs(item, openapi_doc, depth + 1, mode))
                    .collect();
                obj.insert(key.to_string(), Value::Array(resolved));
            }
        }

        // Resolve array items (single schema) and tuple items (array of schemas)
        if let Some(items) = obj.get("items").cloned() {
            if items.is_object() {
                obj.insert(
                    "items".to_string(),
                    deep_resolve_schema_refs(&items, openapi_doc, depth + 1, mode),
                );
            } else if let Value::Array(arr) = items {
                let resolved: Vec<Value> = arr
                    .iter()
                    .map(|item| deep_resolve_schema_refs(item, openapi_doc, depth + 1, mode))
                    .collect();
                obj.insert("items".to_string(), Value::Array(resolved));
            }
        }

        // Resolve prefixItems (JSON Schema 2020-12 tuple items)
        if let Some(Value::Array(prefix)) = obj.get("prefixItems").cloned() {
            let resolved: Vec<Value> = prefix
                .iter()
                .map(|item| deep_resolve_schema_refs(item, openapi_doc, depth + 1, mode))
                .collect();
            obj.insert("prefixItems".to_string(), Value::Array(resolved));
        }

        // Resolve nested properties
        if let Some(Value::Object(props)) = obj.get("properties").cloned() {
            let resolved: serde_json::Map<String, Value> = props
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        deep_resolve_schema_refs(&v, openapi_doc, depth + 1, mode),
                    )
                })
                .collect();
            obj.insert("properties".to_string(), Value::Object(resolved));
        }

        // Resolve patternProperties (same shape as properties but keyed by regex)
        if let Some(Value::Object(pat_props)) = obj.get("patternProperties").cloned() {
            let resolved: serde_json::Map<String, Value> = pat_props
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        deep_resolve_schema_refs(&v, openapi_doc, depth + 1, mode),
                    )
                })
                .collect();
            obj.insert("patternProperties".to_string(), Value::Object(resolved));
        }

        // Resolve additionalProperties when it is a schema (not a boolean)
        if let Some(add_props) = obj.get("additionalProperties").cloned() {
            if add_props.is_object() {
                obj.insert(
                    "additionalProperties".to_string(),
                    deep_resolve_schema_refs(&add_props, openapi_doc, depth + 1, mode),
                );
            }
        }

        // Resolve not / if / then / else (applicator keywords)
        for key in &["not", "if", "then", "else"] {
            if let Some(sub) = obj.get(*key).cloned() {
                if sub.is_object() {
                    obj.insert(
                        key.to_string(),
                        deep_resolve_schema_refs(&sub, openapi_doc, depth + 1, mode),
                    );
                }
            }
        }
    }

    result
}

fn merge_schema_ref_siblings(
    resolved: Value,
    mut siblings: Map<String, Value>,
    mode: SchemaReferenceMode,
) -> Value {
    match resolved {
        Value::Object(mut target) => {
            if mode == SchemaReferenceMode::Effective
                && siblings.keys().any(|key| !is_schema_annotation(key))
            {
                return intersect_schemas(target, siblings);
            }
            target.extend(siblings);
            Value::Object(target)
        }
        Value::Bool(true) => Value::Object(siblings),
        Value::Bool(false) => {
            // Keep sibling annotations while retaining the always-false assertion.
            let mut all_of = vec![Value::Bool(false)];
            if let Some(Value::Array(existing)) = siblings.remove("allOf") {
                all_of.extend(existing);
            }
            siblings.insert("allOf".to_string(), Value::Array(all_of));
            Value::Object(siblings)
        }
        other => other,
    }
}

fn is_schema_annotation(key: &str) -> bool {
    matches!(
        key,
        "title"
            | "description"
            | "$comment"
            | "default"
            | "examples"
            | "example"
            | "deprecated"
            | "readOnly"
            | "writeOnly"
            | "externalDocs"
    ) || key.starts_with("x-")
}

fn intersect_schemas(target: Map<String, Value>, mut siblings: Map<String, Value>) -> Value {
    for (key, value) in &target {
        // Keeping an explicit top-level type is redundant with allOf, but
        // consumers use it to decide how to present the input.
        if is_schema_annotation(key) || key == "type" {
            siblings.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    // Keep siblings adjacent to the applicator so unevaluatedProperties
    // can see the properties evaluated by the reference target.
    let mut all_of = vec![Value::Object(target)];
    if let Some(Value::Array(existing)) = siblings.remove("allOf") {
        all_of.extend(existing);
    }
    siblings.insert("allOf".to_string(), Value::Array(all_of));
    Value::Object(siblings)
}

/// Extract input schema from an OpenAPI operation.
///
/// Combines query/path parameters and request body properties into a
/// single `{"type": "object", "properties": ..., "required": ...}` schema.
pub fn extract_input_schema(operation: &Value, openapi_doc: Option<&Value>) -> Value {
    let parameters = operation
        .get("parameters")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let body = extract_json_body_schema(operation, openapi_doc);
    extract_input_schema_from_parameters(
        parameters,
        body.as_ref(),
        openapi_doc,
        SchemaReferenceMode::Legacy,
    )
}

/// Resolve the JSON body schema used by both flat extraction and routing metadata.
pub(crate) fn extract_json_body_schema(
    operation: &Value,
    openapi_doc: Option<&Value>,
) -> Option<Value> {
    let content = operation.pointer("/requestBody/content")?.as_object()?;
    // Keep the first accepted JSON variant in document order.
    let (_, entry) = content.iter().find(|(kind, _)| {
        kind.starts_with("application/json") || kind.as_str() == "application/vnd.api+json"
    })?;
    Some(resolve_schema(entry.get("schema")?, openapi_doc))
}

pub(crate) fn extract_input_schema_from_parameters<'a>(
    parameters: impl Iterator<Item = &'a Value>,
    body_schema: Option<&Value>,
    openapi_doc: Option<&Value>,
    mode: SchemaReferenceMode,
) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required: Vec<Value> = Vec::new();

    for param in parameters {
        if !matches!(
            param.get("in").and_then(Value::as_str),
            Some("query" | "path")
        ) {
            continue;
        }
        let Some(name) = param.get("name").and_then(Value::as_str) else {
            continue;
        };
        let schema = param
            .get("schema")
            .map(|schema| match mode {
                SchemaReferenceMode::Legacy => resolve_schema(schema, openapi_doc),
                SchemaReferenceMode::Effective => schema.clone(),
            })
            .unwrap_or_else(|| json!({"type": "string"}));
        properties.insert(name.to_string(), schema);

        if param.get("required").and_then(Value::as_bool) == Some(true) {
            required.push(Value::String(name.to_string()));
        }
    }

    if let Some(body_schema) = body_schema {
        if let Some(props) = body_schema.get("properties").and_then(Value::as_object) {
            properties.extend(
                props
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        if let Some(req) = body_schema.get("required").and_then(Value::as_array) {
            required.extend(req.iter().cloned());
        }
    }

    // Recursively resolve $ref inside individual properties
    if let Some(doc) = openapi_doc {
        let resolved_props: serde_json::Map<String, Value> = properties
            .into_iter()
            .map(|(k, v)| (k, deep_resolve_schema_refs(&v, doc, 0, mode)))
            .collect();
        properties = resolved_props;
    }

    // Deduplicate required list while preserving order (params + body can overlap).
    // Key by the value's own JSON serialization rather than `as_str().unwrap_or("")` —
    // the latter collides distinct non-string entries (e.g. `123` and `true`) onto the
    // same empty-string key, silently dropping all but the first.
    let mut seen = std::collections::HashSet::new();
    required.retain(|v| seen.insert(v.to_string()));

    json!({
        "type": "object",
        "properties": Value::Object(properties),
        "required": Value::Array(required),
    })
}

/// Extract output schema from OpenAPI operation responses.
///
/// Returns the output JSON Schema, or a default empty object schema.
///
/// Accepts any 2xx status code (200–299), matching the TypeScript implementation
/// which filters on /^2\d\d$/. Codes are checked in lexicographic order so
/// 200 is preferred over 201, 201 over 202, and so on.
pub fn extract_output_schema(operation: &Value, openapi_doc: Option<&Value>) -> Value {
    extract_output_schema_with_mode(operation, openapi_doc, SchemaReferenceMode::Legacy)
}

pub(crate) fn extract_output_schema_with_mode(
    operation: &Value,
    openapi_doc: Option<&Value>,
    mode: SchemaReferenceMode,
) -> Value {
    let responses = match operation.get("responses") {
        Some(r) => r,
        None => return json!({"type": "object", "properties": {}}),
    };

    // Collect all 2xx response keys and sort them so lower codes take priority.
    let responses_obj = match responses.as_object() {
        Some(obj) => obj,
        None => return json!({"type": "object", "properties": {}}),
    };
    let mut success_codes: Vec<&str> = responses_obj
        .keys()
        .filter_map(|k| {
            let k_str = k.as_str();
            if k_str.len() == 3
                && k_str.starts_with('2')
                && k_str.chars().skip(1).all(|c| c.is_ascii_digit())
            {
                Some(k_str)
            } else {
                None
            }
        })
        .collect();
    success_codes.sort();

    for status_code in &success_codes {
        let json_content = responses
            .get(*status_code)
            .and_then(|r| r.get("content"))
            .and_then(|c| c.as_object())
            .and_then(|m| {
                m.iter()
                    .find(|(k, _)| {
                        k.starts_with("application/json")
                            || k.as_str() == "application/vnd.api+json"
                    })
                    .map(|(_, v)| v)
            });
        if let Some(schema) = json_content.and_then(|jc| jc.get("schema")) {
            return resolve_output_schema(schema, openapi_doc, mode);
        }
    }

    json!({"type": "object", "properties": {}})
}

fn resolve_output_schema(
    schema: &Value,
    openapi_doc: Option<&Value>,
    mode: SchemaReferenceMode,
) -> Value {
    let initial = match mode {
        SchemaReferenceMode::Legacy => resolve_schema(schema, openapi_doc),
        SchemaReferenceMode::Effective => schema.clone(),
    };
    let resolved = match openapi_doc {
        Some(doc) => deep_resolve_schema_refs(&initial, doc, 0, mode),
        None => initial,
    };
    if mode == SchemaReferenceMode::Effective {
        return match resolved {
            Value::Bool(true) => json!({}),
            Value::Bool(false) => json!({"not": {}}),
            other => other,
        };
    }
    resolved
}

#[cfg(test)]
mod tests;
