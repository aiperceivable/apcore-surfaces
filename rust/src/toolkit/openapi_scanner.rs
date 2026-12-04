// OpenAPIScanner — turn an OpenAPI 3.x document into a `ScannedModule` list.
//
// Document-level traversal layered on top of the shipped operation-level
// primitives in `crate::toolkit::openapi` (`extract_input_schema`,
// `extract_output_schema`, `resolve_ref`) and
// `crate::toolkit::scanner::infer_annotations_from_method`.
//
// See `apcore-toolkit/docs/features/openapi-scanner.md` for the full V1
// specification, worked examples, and conformance corpus.
//
// # Why this is not a `BaseScanner` impl
//
// [`apcore-toolkit-rust#4`](https://github.com/aiperceivable/apcore-toolkit-rust/issues/4)
// anticipated `OpenAPIScanner` as the trait's first non-framework
// implementation, and two things stood in the way. One is fixed:
// `BaseScanner::scan` now returns `Result<Vec<ScannedModule>, Self::Error>`,
// so a scanner no longer has to swallow its errors. The other is kept by
// decision, not by limitation: `OpenAPIScanner`'s input is a document plus
// options (`spec`, `include`, `exclude`, `base_path_prefix`,
// `include_deprecated`, three optional hook closures), not a framework
// application, and no consumer in the ecosystem dispatches over
// `BaseScanner` implementations polymorphically. `axum-apcore`, the one
// Rust adapter that serves a route scanner and an OpenAPI scanner behind a
// single `dyn`, does so through its own scanner trait, binding the document
// into its OpenAPI scanner at construction.
//
// `OpenAPIScanner` therefore exposes an inherent `scan` method, and reuses
// the trait's free functions (`filter_modules`, `deduplicate_ids`,
// `infer_annotations_from_method`) directly, exactly as they are designed
// to be reused outside a `BaseScanner` impl.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::toolkit::openapi::{
    display_effective_reference, extract_input_schema, extract_output_schema_with_mode,
    resolve_local_pointer, resolve_ref, SchemaReferenceMode,
};
use crate::toolkit::openapi_parameters::{effective_input_schema, OpenApiProxyInputs};
use crate::toolkit::scanner::{deduplicate_ids, filter_modules, infer_annotations_from_method};
use crate::toolkit::types::ScannedModule;

/// Only these path-item keys are treated as HTTP operations (OpenAPI 3.x
/// Path Item Object). Everything else (`summary`, `parameters`, `servers`,
/// `$ref`, vendor `x-*` extensions, ...) is skipped.
const RECOGNIZED_METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

// `normalize_module_id` regexes. Every class is a literal ASCII range:
// `\d`, `\w` and `(?i)` are Unicode-aware in the `regex` crate (and in at
// least one of the Python / JavaScript engines), so they would let a
// non-ASCII letter or digit through in one SDK only.
static ACRONYM_BOUNDARY_RE: LazyLock<Regex> =
    // `([A-Z])`, not `([A-Z]+)`, to match the spec text. The output is the
    // same either way and the `regex` crate is linear-time for both; the spec
    // pins this form because the `+` form is quadratic in backtracking engines.
    LazyLock::new(|| Regex::new(r"([A-Z])([A-Z][a-z])").expect("valid regex"));
static WORD_BOUNDARY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([a-z0-9])([A-Z])").expect("valid regex"));
// In Unicode mode (the default) a negated class matches one whole code
// point, so each non-ASCII character becomes exactly one `_`.
static OUTSIDE_ID_ALPHABET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.]").expect("valid regex"));
/// One segment of an apcore Canonical ID (PROTOCOL_SPEC §2.7). `^…$`
/// without `(?m)` is a full match in the `regex` crate — unlike Python's
/// `$`, it does not also accept a trailing newline.
static LEGAL_SEGMENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_]*$").expect("valid regex"));
static ABS_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.\-]*://").expect("valid regex"));
static TEMPLATE_VAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{([^}]+)\}").expect("valid regex"));

/// Errors returned by [`OpenAPIScanner::scan`].
#[derive(Debug, thiserror::Error)]
pub enum ScannerError {
    /// The document is not OpenAPI 3.0.x / 3.1.x (missing `openapi` key,
    /// or `swagger: "2.0"`). This is a caller error, not spec noise —
    /// every other malformed-operation case degrades to a warning instead
    /// (see the Error Model in the spec doc).
    #[error("{0}")]
    InvalidSpec(String),
    /// An invalid `include`/`exclude` regex, inherited verbatim from
    /// [`filter_modules`]'s error contract.
    #[error(transparent)]
    Pattern(#[from] regex::Error),
}

/// Project `raw` into apcore's Canonical ID alphabet (`[a-z0-9_.]`),
/// converting camelCase / PascalCase words to snake_case.
///
/// The algorithm is pinned byte-for-byte in
/// `apcore-toolkit/docs/features/openapi-scanner.md` § `module_id`
/// Derivation (`normalize_module_id`):
///
/// 1. insert `_` at word boundaries: acronym-before-word
///    (`getHTTPResponse` → `getHTTP_Response`) and lower/digit-before-upper
///    (→ `get_HTTP_Response`) — the two replacements commute;
/// 2. replace every code point outside `[A-Za-z0-9_.]` with one `_`;
/// 3. ASCII-lowercase — only ASCII is left after step 2, which is why
///    lowercasing waits for it: U+212A KELVIN SIGN would otherwise
///    lowercase to ASCII `k` and survive as a letter;
/// 4. split on `.`, strip **leading** `_` from each segment, and drop
///    segments left empty — runs of `_` and trailing `_` are kept;
/// 5. rejoin with `.`.
///
/// A legal apcore module ID is returned unchanged
/// (`read_item_items__item_id__get`, FastAPI's default `operationId`
/// shape, is registrable as-is and stays so), and the function is
/// idempotent on its own output. The result can be empty, and can still be
/// malformed when a segment begins with a digit (`v1.2fa.post`). Use
/// [`legality_warning`] to check the result.
pub fn normalize_module_id(raw: &str) -> String {
    // `${1}_${2}`, not `$1_$2`: the `regex` crate reads `$1_` as a group
    // *named* `1_`, which does not exist and expands to the empty string.
    let acronyms_split = ACRONYM_BOUNDARY_RE.replace_all(raw, "${1}_${2}");
    let words_split = WORD_BOUNDARY_RE.replace_all(&acronyms_split, "${1}_${2}");
    let in_alphabet = OUTSIDE_ID_ALPHABET_RE
        .replace_all(&words_split, "_")
        .to_ascii_lowercase();
    in_alphabet
        .split('.')
        .map(|segment| segment.trim_start_matches('_'))
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<&str>>()
        .join(".")
}

/// Return the scanner's warning for the first malformed dot-separated segment
/// of `module_id`, or `None` if every segment fully matches `^[a-z][a-z0-9_]*$`.
///
/// An empty ID has one malformed segment, the empty string. The registry
/// enforces the full ID length limit and reserved namespaces.
pub fn legality_warning(module_id: &str) -> Option<String> {
    let segment = module_id
        .split('.')
        .find(|segment| !LEGAL_SEGMENT_RE.is_match(segment))?;
    Some(format!(
        "module_id '{module_id}' is not a legal apcore module ID: segment '{segment}' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
    ))
}

/// Strip one enclosing `{`…`}` pair from a path-template segment
/// (`{user_id}` → `user_id`); any other segment is returned unchanged.
fn strip_template_braces(segment: &str) -> &str {
    if segment.len() >= 2 && segment.starts_with('{') && segment.ends_with('}') {
        &segment[1..segment.len() - 1]
    } else {
        segment
    }
}

/// Derive a stable, byte-identical `module_id` for an OpenAPI operation.
///
/// See `apcore-toolkit/docs/features/openapi-scanner.md` § `module_id`
/// Derivation for the algorithm and worked examples. This function is the
/// primary subject of the cross-SDK conformance corpus — implementations
/// MUST match it byte-for-byte.
///
/// - `path`: the OpenAPI path template (e.g. `"/users/{user_id}"`).
/// - `method`: the HTTP method key as written in the document (e.g. `"get"`).
/// - `operation`: the operation object, consulted only for `operationId`.
///
/// A non-empty `operationId` is converted to snake_case
/// (`getUserById` → `get_user_by_id`) and loses any trailing `_`
/// (`getUser_` → `get_user`, as V1's sanitiser did). That strip happens here
/// only: the scanner's final normalisation keeps a trailing `_`, so a legal
/// ID a hook returns (`abc_`) is never rewritten. Otherwise the ID is built from the
/// path segments, each normalised on its own, plus the lowercased method
/// (`/user-profiles/{userId}` + `get` → `user_profiles.user_id.get`). A
/// path with no segment that survives normalisation (`/`, `/-`, `/{}`)
/// falls back to `"root.<method>"`, so the result is never empty.
///
/// The result is a legal apcore module ID unless a segment begins with a
/// digit (`/v1/2fa` → `v1.2fa.post`). This function does not warn about
/// that; [`OpenAPIScanner::scan`] does.
pub fn derive_module_id(path: &str, method: &str, operation: &Value) -> String {
    if let Some(operation_id) = operation.get("operationId").and_then(Value::as_str) {
        let normalized = normalize_module_id(operation_id);
        let candidate = normalized.trim_end_matches('_');
        if !candidate.is_empty() {
            return candidate.to_string();
        }
    }

    let mut parts: Vec<String> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| normalize_module_id(strip_template_braces(segment)))
        .filter(|part| !part.is_empty())
        .collect();
    let method = method.to_lowercase();
    if parts.is_empty() {
        return format!("root.{method}");
    }
    parts.push(method);
    parts.join(".")
}

fn collect_refs(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            if let Some(Value::String(r)) = map.get("$ref") {
                out.push(r.clone());
            }
            for value in map.values() {
                collect_refs(value, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_refs(item, out);
            }
        }
        _ => {}
    }
}

/// Warn on unresolvable internal refs and refuse external refs.
///
/// Internal refs (`#/...`) that resolve successfully are silent — this
/// only flags the failure cases enumerated in the Error Model:
/// unresolvable internal `$ref` and external `$ref` (never fetched).
fn ref_warnings(operation: &Value, spec: &Value, mode: SchemaReferenceMode) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    if let Some(request_body) = operation.get("requestBody") {
        collect_refs(request_body, &mut refs);
    }
    if let Some(responses) = operation.get("responses") {
        collect_refs(responses, &mut refs);
    }

    let mut warnings = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for r in refs {
        if !seen.insert(r.clone()) {
            continue;
        }
        if mode == SchemaReferenceMode::Effective {
            if !r.starts_with('#') {
                warnings.push(format!(
                    "external $ref not fetched: {}",
                    display_effective_reference(&r)
                ));
            } else if !matches!(
                resolve_local_pointer(&r, spec),
                Ok(value) if value.is_object() || value.is_boolean()
            ) {
                warnings.push(format!("unresolvable $ref: {r}"));
            }
        } else if !r.starts_with("#/") {
            warnings.push(format!("external $ref not fetched: {r}"));
        } else {
            let resolved = resolve_ref(&r, spec);
            let is_empty = resolved.as_object().is_none_or(Map::is_empty);
            if is_empty {
                warnings.push(format!("unresolvable $ref: {r}"));
            }
        }
    }
    warnings
}

fn first_line(text: Option<&str>) -> Option<String> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn has_2xx_response(operation: &Value) -> bool {
    operation
        .get("responses")
        .and_then(Value::as_object)
        .is_some_and(|responses| {
            responses.keys().any(|k| {
                k.len() == 3 && k.starts_with('2') && k.chars().skip(1).all(|c| c.is_ascii_digit())
            })
        })
}

/// Best-effort resolution of `servers[0].url`.
///
/// Absolute URLs are used verbatim. Templated URLs are substituted from
/// `servers[0].variables[*].default` when every variable has one;
/// otherwise the URL is unusable and omitted. Relative URLs require the
/// spec's *source* URL to resolve against, which `scan()` — pure and
/// I/O-free — does not have; they are omitted here (advisory only; the
/// caller supplies `base_url` to the writer regardless).
fn resolve_server_url(spec: &Value) -> Option<String> {
    let servers = spec.get("servers")?.as_array()?;
    let first = servers.first()?.as_object()?;
    let url = first.get("url")?.as_str()?;
    if url.is_empty() || !ABS_URL_RE.is_match(url) {
        return None;
    }
    let mut url = url.to_string();

    if let Some(variables) = first.get("variables").and_then(Value::as_object) {
        if !variables.is_empty() {
            let mut substitutions: HashMap<String, String> = HashMap::new();
            for (name, var) in variables {
                let default = var.as_object().and_then(|o| o.get("default"))?;
                let default_str = match default {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                substitutions.insert(name.clone(), default_str);
            }
            url = TEMPLATE_VAR_RE
                .replace_all(&url, |caps: &regex::Captures<'_>| {
                    substitutions
                        .get(&caps[1])
                        .cloned()
                        .unwrap_or_else(|| caps[0].to_string())
                })
                .to_string();
            if url.contains('{') || url.contains('}') {
                return None;
            }
        }
    }

    Some(url)
}

/// A `transform_operation` hook: `(path, method, operation) -> Option<operation>`.
/// Returning `None` skips the operation entirely.
pub type TransformOperationHook = Box<dyn Fn(&str, &str, &Value) -> Option<Value> + Send + Sync>;
/// A `derive_module_id` override hook: `(path, method, operation) -> Option<module_id>`.
/// Returning `None` falls back to the default derivation.
///
/// The hook chooses the words; the scanner owns the alphabet. Whatever it
/// returns is normalised like the default derivation
/// (`"Custom-Space.GetThing"` is emitted as `custom_space.get_thing`); an
/// ID that is already legal, trailing `_` included, is emitted unchanged.
pub type DeriveModuleIdHook = Box<dyn Fn(&str, &str, &Value) -> Option<String> + Send + Sync>;
/// A `transform_module` hook: `(module) -> Option<module>`. Returning
/// `None` drops the module from the result.
///
/// Runs before the final `module_id` normalisation, so an ID it sets is
/// normalised too.
pub type TransformModuleHook = Box<dyn Fn(ScannedModule) -> Option<ScannedModule> + Send + Sync>;

/// Options for [`OpenAPIScanner::scan`].
///
/// See `Contract: OpenAPIScanner.scan` in
/// `apcore-toolkit/docs/features/openapi-scanner.md`.
pub struct ScanOptions {
    /// Forwarded to [`filter_modules`].
    pub include: Option<String>,
    /// Forwarded to [`filter_modules`].
    pub exclude: Option<String>,
    /// When set, prepended to every derived `module_id` as
    /// `"<prefix>.<id>"`; applied before filtering and deduplication. The
    /// prefix is part of the final ID and is normalised with it
    /// (`"Pet-Store"` → `pet_store.users.get`).
    pub base_path_prefix: Option<String>,
    /// When `false`, operations with `deprecated: true` are omitted
    /// entirely rather than annotated. Defaults to `true`.
    pub include_deprecated: bool,
    /// See [`TransformOperationHook`].
    pub transform_operation: Option<TransformOperationHook>,
    /// See [`DeriveModuleIdHook`].
    pub derive_module_id: Option<DeriveModuleIdHook>,
    /// See [`TransformModuleHook`].
    pub transform_module: Option<TransformModuleHook>,
}

impl ScanOptions {
    /// `ScanOptions` with every field at its documented default
    /// (`include_deprecated: true`, everything else unset).
    pub fn new() -> Self {
        Self {
            include: None,
            exclude: None,
            base_path_prefix: None,
            include_deprecated: true,
            transform_operation: None,
            derive_module_id: None,
            transform_module: None,
        }
    }
}

// `#[derive(Default)]` would set `include_deprecated` to `false` (bool's
// zero value); the documented default is `true`, so `Default` delegates
// to the hand-written `ScanOptions::new()` instead.
impl Default for ScanOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// Turn an OpenAPI 3.0/3.1 document into a list of `ScannedModule`.
///
/// Pure and (per the `async` note on [`OpenAPIScanner::scan`]) awaits
/// nothing internally: it accepts an already-parsed document and performs
/// no I/O. Use [`crate::toolkit::openapi_scanner::load_spec`] (behind the
/// `http-proxy` feature) to fetch/parse a document first.
#[derive(Debug, Default, Clone, Copy)]
pub struct OpenAPIScanner;

impl OpenAPIScanner {
    pub fn new() -> Self {
        Self
    }

    /// The literal string `"openapi"`, matching the doc's Contract block
    /// naming across all three SDKs.
    pub fn get_source_name(&self) -> &str {
        "openapi"
    }

    /// Scan an OpenAPI document, returning one `ScannedModule` per
    /// recognised operation.
    ///
    /// `scan` is `async fn` for API-shape consistency with the ecosystem's
    /// `async fn scan` convention, even though this implementation performs
    /// no `.await`ing internally — the document is already parsed by the
    /// time it arrives. `OpenAPIScanner` is deliberately not a
    /// [`BaseScanner`](crate::toolkit::scanner::BaseScanner) impl: that trait's
    /// `scan` is fallible too, but takes a framework application, while
    /// this one takes a document plus options, and nothing dispatches over
    /// `BaseScanner` implementations polymorphically (see the module-level
    /// comment).
    ///
    /// Every emitted `module_id` has passed through the `module_id`
    /// normalisation, applied after the `derive_module_id` hook,
    /// `base_path_prefix` and the `transform_module` hook, and before
    /// filtering and deduplication. An emitted ID that is still not a legal
    /// apcore module ID (a segment beginning with a digit, or an empty ID
    /// from a hook) is emitted anyway, with a warning naming it and its
    /// offending segment; the check runs after deduplication, so it names
    /// the ID actually emitted and follows any rename warning. The
    /// consumer decides what to do with it.
    ///
    /// See `Contract: OpenAPIScanner.scan` in
    /// `apcore-toolkit/docs/features/openapi-scanner.md`.
    ///
    /// # Errors
    ///
    /// Returns [`ScannerError::InvalidSpec`] when `spec` is not OpenAPI
    /// 3.0.x/3.1.x. Returns [`ScannerError::Pattern`] when `include` or
    /// `exclude` is not a valid regex.
    pub async fn scan(
        &self,
        spec: &Value,
        options: &ScanOptions,
    ) -> Result<Vec<ScannedModule>, ScannerError> {
        Self::scan_operations(spec, options, false)
    }

    /// Scan using Path Item parameters and same-document Parameter Object references.
    ///
    /// Operation parameters replace Path Item parameters by (name, location).
    /// The resulting modules carry routing inputs and per-operation diagnostics
    /// readable with [OpenApiProxyInputs::from_module]. Proxy consumers should
    /// check the metadata after selecting modules and before forwarding requests.
    /// Transformation hooks run as in [Self::scan]; the operation hook runs
    /// before parameter resolution.
    ///
    /// The input format still supports the existing path/query parameters and
    /// flat JSON body fields. This does not add request serialization formats.
    ///
    /// # Errors
    ///
    /// Returns the same document and filter errors as [Self::scan].
    pub async fn scan_with_effective_parameters(
        &self,
        spec: &Value,
        options: &ScanOptions,
    ) -> Result<Vec<ScannedModule>, ScannerError> {
        Self::scan_operations(spec, options, true)
    }

    #[allow(clippy::too_many_lines)]
    fn scan_operations(
        spec: &Value,
        options: &ScanOptions,
        resolve_parameters: bool,
    ) -> Result<Vec<ScannedModule>, ScannerError> {
        Self::validate_spec(spec)?;

        let empty_paths = Map::new();
        let paths = spec
            .get("paths")
            .and_then(Value::as_object)
            .unwrap_or(&empty_paths);

        let openapi_version = spec
            .get("openapi")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let doc_version = spec
            .get("info")
            .and_then(|info| info.get("version"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("1.0.0")
            .to_string();
        let server_url = resolve_server_url(spec);

        let mut modules: Vec<ScannedModule> = Vec::new();

        for (path, path_item) in paths {
            let Some(path_item_obj) = path_item.as_object() else {
                continue;
            };
            for (key, raw_operation) in path_item_obj {
                let method = key.to_lowercase();
                if !RECOGNIZED_METHODS.contains(&method.as_str()) || !raw_operation.is_object() {
                    continue;
                }

                let operation: Value = match &options.transform_operation {
                    Some(hook) => match hook(path, &method, raw_operation) {
                        Some(v) => v,
                        None => continue,
                    },
                    None => raw_operation.clone(),
                };

                let deprecated = operation
                    .get("deprecated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if deprecated && !options.include_deprecated {
                    continue;
                }

                let mut module_id = match &options.derive_module_id {
                    Some(hook) => hook(path, &method, &operation)
                        .unwrap_or_else(|| derive_module_id(path, &method, &operation)),
                    None => derive_module_id(path, &method, &operation),
                };
                if let Some(prefix) = options.base_path_prefix.as_deref() {
                    if !prefix.is_empty() {
                        module_id = format!("{prefix}.{module_id}");
                    }
                }

                let schema_mode = if resolve_parameters {
                    SchemaReferenceMode::Effective
                } else {
                    SchemaReferenceMode::Legacy
                };
                let mut warnings = ref_warnings(&operation, spec, schema_mode);

                let (input_schema, proxy_inputs) = if resolve_parameters {
                    let (schema, sources) = effective_input_schema(path_item, &operation, spec);
                    (schema, Some(sources))
                } else {
                    (extract_input_schema(&operation, Some(spec)), None)
                };
                let output_schema =
                    extract_output_schema_with_mode(&operation, Some(spec), schema_mode);
                if !has_2xx_response(&operation) {
                    warnings.push("no 2xx response defined; output_schema is empty".to_string());
                }

                let mut annotations = infer_annotations_from_method(&method);
                if deprecated {
                    // `ModuleAnnotations` has no first-class `deprecated`
                    // field; the toolkit convention (matching
                    // `tui_view_model::Filter`) is
                    // `annotations.extra["deprecated"]`.
                    annotations
                        .extra
                        .insert("deprecated".to_string(), Value::Bool(true));
                }

                let description = operation
                    .get("summary")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .or_else(|| first_line(operation.get("description").and_then(Value::as_str)))
                    .unwrap_or_default();

                let mut openapi_meta = Map::new();
                if let Some(sources) = proxy_inputs {
                    openapi_meta.insert(OpenApiProxyInputs::METADATA_KEY.into(), sources);
                }
                openapi_meta.insert(
                    "spec_version".to_string(),
                    Value::String(openapi_version.clone()),
                );
                if let Some(operation_id) = operation
                    .get("operationId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    openapi_meta.insert(
                        "operation_id".to_string(),
                        Value::String(operation_id.to_string()),
                    );
                }
                if let Some(su) = &server_url {
                    openapi_meta.insert("server_url".to_string(), Value::String(su.clone()));
                }
                if let Some(summary) = operation
                    .get("summary")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    openapi_meta.insert("summary".to_string(), Value::String(summary.to_string()));
                }

                let mut metadata: HashMap<String, Value> = HashMap::new();
                metadata.insert(
                    "http_method".to_string(),
                    Value::String(method.to_uppercase()),
                );
                metadata.insert("url_path".to_string(), Value::String(path.clone()));
                metadata.insert("openapi".to_string(), Value::Object(openapi_meta));

                let tags: Vec<String> = operation
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();

                let mut module = ScannedModule::new(
                    module_id,
                    description,
                    input_schema,
                    output_schema,
                    tags,
                    format!("{} {}", method.to_uppercase(), path),
                );
                module.version = doc_version.clone();
                module.annotations = Some(annotations);
                module.documentation = operation
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                module.metadata = metadata;
                module.warnings = warnings;

                let mut module = match &options.transform_module {
                    Some(hook) => match hook(module) {
                        Some(m) => m,
                        None => continue,
                    },
                    None => module,
                };

                // After the last hook, so the alphabet holds for a prefix or
                // a hook's choice too, and before filtering and
                // deduplication, so both see the ID that is emitted.
                module.module_id = normalize_module_id(&module.module_id);

                modules.push(module);
            }
        }

        let filtered = filter_modules(
            &modules,
            options.include.as_deref(),
            options.exclude.as_deref(),
        )?;
        let mut deduplicated = deduplicate_ids(filtered);
        // Checked last, so the warning names the ID actually emitted —
        // `3ds_2`, not `3ds`, for a renamed duplicate.
        for module in &mut deduplicated {
            if let Some(warning) = legality_warning(&module.module_id) {
                module.warnings.push(warning);
            }
        }
        Ok(deduplicated)
    }

    fn validate_spec(spec: &Value) -> Result<(), ScannerError> {
        let openapi_version = spec
            .as_object()
            .and_then(|o| o.get("openapi"))
            .and_then(Value::as_str);
        match openapi_version {
            Some(v) if v.starts_with("3.0") || v.starts_with("3.1") => Ok(()),
            _ => Err(ScannerError::InvalidSpec(format!(
                "OpenAPIScanner.scan: unsupported spec — expected OpenAPI 3.0.x or 3.1.x, got 'openapi': {openapi_version:?} (swagger 2.0 is not supported in V1)"
            ))),
        }
    }
}

/// Options for [`load_spec_with_options`].
///
/// `load_spec` (the zero-config entry point matching the doc's minimal
/// Rust example, `load_spec(url).await?`) uses
/// `LoadSpecOptions::default()`.
#[cfg(feature = "http-proxy")]
pub struct LoadSpecOptions {
    /// Extra request headers (ignored for local files).
    pub headers: Option<HashMap<String, String>>,
    /// Invoked once per fetch, for specs behind authentication (ignored
    /// for local files).
    pub auth_header_factory: Option<Box<dyn Fn() -> HashMap<String, String> + Send + Sync>>,
    /// Request timeout in seconds (ignored for local files).
    pub timeout_secs: f64,
}

#[cfg(feature = "http-proxy")]
impl Default for LoadSpecOptions {
    fn default() -> Self {
        Self {
            headers: None,
            auth_header_factory: None,
            timeout_secs: 30.0,
        }
    }
}

/// Errors returned by [`load_spec`] / [`load_spec_with_options`].
///
/// The doc's Contract lists three distinct bare error types per language
/// (`io::Error` / `reqwest::Error` / `serde_json::Error` for Rust); Rust
/// requires a single return type, so — matching the
/// `HTTPProxyRegistryWriterError` / `ScannerError` convention already used
/// elsewhere in this crate — they are wrapped in one `thiserror` enum
/// instead. A malformed **YAML** document (not mentioned in the doc, which
/// only anticipates JSON) gets its own variant rather than being forced
/// into `Json`.
#[cfg(feature = "http-proxy")]
#[derive(Debug, thiserror::Error)]
pub enum LoadSpecError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("malformed YAML spec at '{path}': {error}")]
    Yaml {
        path: String,
        error: serde_yaml_ng::Error,
    },
}

/// Load and parse an OpenAPI document from a local path or `http(s)://`
/// URL, using the default [`LoadSpecOptions`] (no extra headers, no auth,
/// a 30-second timeout).
///
/// Convenience helper, explicitly outside the conformance corpus (I/O
/// behaviour is deliberately not byte-specified). The URL/path is taken
/// verbatim — no candidate paths are probed. See `Contract: load_spec` in
/// `apcore-toolkit/docs/features/openapi-scanner.md`.
///
/// Security: `source` is trusted input. Callers taking a URL from an
/// untrusted source are responsible for their own allowlisting (SSRF).
///
/// For headers, an `auth_header_factory`, or a non-default timeout, use
/// [`load_spec_with_options`] — Rust has no default-parameter-value
/// syntax, so the richer contract (`headers`, `auth_header_factory`,
/// `timeout`) is exposed as a second entry point rather than forcing every
/// caller to spell out three rarely-needed arguments.
#[cfg(feature = "http-proxy")]
pub async fn load_spec(source: &str) -> Result<Value, LoadSpecError> {
    load_spec_with_options(source, &LoadSpecOptions::default()).await
}

/// Full-contract variant of [`load_spec`] taking [`LoadSpecOptions`]
/// (`headers`, `auth_header_factory`, `timeout_secs`).
#[cfg(feature = "http-proxy")]
pub async fn load_spec_with_options(
    source: &str,
    options: &LoadSpecOptions,
) -> Result<Value, LoadSpecError> {
    if source.starts_with("http://") || source.starts_with("https://") {
        let mut request_headers = options.headers.clone().unwrap_or_default();
        if let Some(factory) = &options.auth_header_factory {
            request_headers.extend(factory());
        }
        let timeout = std::time::Duration::from_secs_f64(options.timeout_secs.max(0.0));
        let client = reqwest::Client::builder().timeout(timeout).build()?;
        let mut request = client.get(source);
        for (name, value) in &request_headers {
            request = request.header(name, value);
        }
        let response = request.send().await?.error_for_status()?;
        let text = response.text().await?;
        parse_document(&text, source)
    } else {
        // Reads the file synchronously with `std::fs`. This crate does
        // not otherwise depend on `tokio`, so avoiding `tokio::fs` here
        // keeps `load_spec` from pulling in a new runtime dependency just
        // for a convenience wrapper that is explicitly outside the
        // conformance corpus.
        let text = std::fs::read_to_string(source)?;
        parse_document(&text, source)
    }
}

#[cfg(feature = "http-proxy")]
fn parse_document(text: &str, source: &str) -> Result<Value, LoadSpecError> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        Ok(serde_json::from_str(text)?)
    } else {
        serde_yaml_ng::from_str::<Value>(text).map_err(|error| LoadSpecError::Yaml {
            path: source.to_string(),
            error,
        })
    }
}

#[cfg(test)]
mod tests;
