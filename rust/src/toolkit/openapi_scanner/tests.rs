use super::*;
use serde_json::json;

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    futures::executor::block_on(fut)
}

// ---- derive_module_id ----

#[test]
fn test_derive_get_users() {
    assert_eq!(derive_module_id("/users", "get", &json!({})), "users.get");
}

#[test]
fn test_derive_post_users() {
    assert_eq!(derive_module_id("/users", "post", &json!({})), "users.post");
}

#[test]
fn test_derive_get_users_id() {
    assert_eq!(
        derive_module_id("/users/{user_id}", "get", &json!({})),
        "users.user_id.get"
    );
}

#[test]
fn test_derive_delete_nested_params() {
    assert_eq!(
        derive_module_id("/users/{user_id}/orders/{order_id}", "delete", &json!({})),
        "users.user_id.orders.order_id.delete"
    );
}

#[test]
fn test_derive_root() {
    assert_eq!(derive_module_id("/", "get", &json!({})), "root.get");
}

#[test]
fn test_derive_v1_pets() {
    assert_eq!(
        derive_module_id("/v1/pets", "get", &json!({})),
        "v1.pets.get"
    );
}

#[test]
fn test_derive_operation_id_snake_case() {
    assert_eq!(
        derive_module_id("/users/{id}", "get", &json!({"operationId": "getUserById"})),
        "get_user_by_id"
    );
}

#[test]
fn test_derive_illegal_chars_become_underscores() {
    assert_eq!(derive_module_id("/a b/c", "post", &json!({})), "a_b.c.post");
}

#[test]
fn test_derive_path_branch_normalised() {
    assert_eq!(
        derive_module_id("/user-profiles/{userId}", "get", &json!({})),
        "user_profiles.user_id.get"
    );
    assert_eq!(
        derive_module_id("/v1/_debug/", "get", &json!({})),
        "v1.debug.get"
    );
    // Was `userprofiles.get` / `pets.petid.get`: 0.12.0 lowercased the
    // path before any word boundary could be seen.
    assert_eq!(
        derive_module_id("/userProfiles", "get", &json!({})),
        "user_profiles.get"
    );
    assert_eq!(
        derive_module_id("/pets/{petId}", "get", &json!({})),
        "pets.pet_id.get"
    );
    // Each segment is normalised on its own; interior and trailing `_`
    // runs are kept, as they are in an `operationId`.
    assert_eq!(
        derive_module_id("/items__/{item_id}", "get", &json!({})),
        "items__.item_id.get"
    );
}

#[test]
fn test_derive_path_with_no_surviving_segment_is_root() {
    for (path, method, want) in [
        ("/", "get", "root.get"),
        ("/-", "get", "root.get"),
        ("/{}", "post", "root.post"),
        ("/\u{1F600}", "get", "root.get"),
        ("/_/-/{}", "delete", "root.delete"),
    ] {
        assert_eq!(
            derive_module_id(path, method, &json!({})),
            want,
            "{method} {path:?}"
        );
    }
}

#[test]
fn test_derive_uppercase_method_lowercased_in_both_branches() {
    assert_eq!(derive_module_id("/users", "GET", &json!({})), "users.get");
    assert_eq!(derive_module_id("/", "GET", &json!({})), "root.get");
}

#[test]
fn test_derive_digit_leading_segment_not_repaired() {
    // Repairing it would invent a name; the scanner warns instead.
    assert_eq!(
        derive_module_id("/v1/2fa", "post", &json!({})),
        "v1.2fa.post"
    );
    assert_eq!(
        derive_module_id("/verify", "get", &json!({"operationId": "3ds"})),
        "3ds"
    );
}

#[test]
fn test_derive_operation_id_normalising_to_empty_falls_back_to_path() {
    for operation_id in ["", "---", "__", "\u{212A}", "\u{1F600}"] {
        assert_eq!(
            derive_module_id("/users", "get", &json!({"operationId": operation_id})),
            "users.get",
            "operationId {operation_id:?}"
        );
    }
}

#[test]
fn test_derive_operation_id_trailing_underscore_stripped() {
    for (operation_id, want) in [
        ("getUser_", "get_user"),
        ("list-", "list"),
        ("get_user__", "get_user"),
        // The strip applies to the end of the ID, not to every segment.
        ("Users_.Get_", "users_.get"),
    ] {
        assert_eq!(
            derive_module_id("/x", "get", &json!({"operationId": operation_id})),
            want,
            "operationId {operation_id:?}"
        );
    }
}

#[test]
fn test_derive_path_branch_keeps_trailing_underscore() {
    assert_eq!(derive_module_id("/users_", "get", &json!({})), "users_.get");
}

#[test]
fn test_derive_non_string_operation_id_ignored() {
    assert_eq!(
        derive_module_id("/users", "get", &json!({"operationId": 42})),
        "users.get"
    );
}

// ---- normalize_module_id ----

#[test]
fn test_normalize_module_id_spec_worked_examples() {
    for (raw, want) in [
        ("getUserById", "get_user_by_id"),
        ("listPets", "list_pets"),
        ("createPets", "create_pets"),
        ("showPetById", "show_pet_by_id"),
        ("getHTTPResponse", "get_http_response"),
        ("OAuth2Token", "o_auth2_token"),
        ("list-pets", "list_pets"),
    ] {
        assert_eq!(normalize_module_id(raw), want, "input {raw:?}");
    }
}

#[test]
fn test_normalize_module_id_legal_id_unchanged() {
    // FastAPI's default operationIds are legal and registrable as-is;
    // normalisation must not rename them.
    for id in [
        "get_product_product__product_id__get",
        "read_item_items__item_id__get",
        "users.get",
        "a_",
        "a__b.c_",
        "v1.pets.get",
        "x9_.y",
    ] {
        assert_eq!(legality_warning(id), None, "fixture id {id:?} not legal");
        assert_eq!(normalize_module_id(id), id, "legal id {id:?} changed");
    }
}

#[test]
fn test_normalize_module_id_long_capital_run() {
    // The spec pins `([A-Z])([A-Z][a-z])` because the `([A-Z]+)` form is
    // quadratic in backtracking engines; the `regex` crate is linear for
    // both, so this checks only that the `_` lands where the spec says.
    let crafted = format!("{}b", "A".repeat(200_000));
    let expected = format!("{}_ab", "a".repeat(199_999));
    assert_eq!(normalize_module_id(&crafted), expected);
}

#[test]
fn test_normalize_module_id_acronym_boundaries() {
    for (raw, want) in [
        ("getUserID", "get_user_id"),
        // A known ugly output, pinned rather than special-cased.
        ("getIDs", "get_i_ds"),
        ("ABCDef", "abc_def"),
        ("HTTPSProxyURLParser", "https_proxy_url_parser"),
        ("XMLHttpRequest", "xml_http_request"),
        ("ID", "id"),
        ("Users.GetUser", "users.get_user"),
    ] {
        assert_eq!(normalize_module_id(raw), want, "input {raw:?}");
    }
}

#[test]
fn test_normalize_module_id_digits() {
    for (raw, want) in [
        ("v2Items", "v2_items"),
        ("item2", "item2"),
        ("get2FA", "get2_fa"),
        ("2fa", "2fa"),
        ("v1.2fa.post", "v1.2fa.post"),
    ] {
        assert_eq!(normalize_module_id(raw), want, "input {raw:?}");
    }
}

#[test]
fn test_normalize_module_id_underscores_and_dots() {
    for (raw, want) in [
        // Only leading `_` is stripped; runs and trailing `_` stay.
        ("__private__", "private__"),
        ("a__b", "a__b"),
        ("a  b", "a__b"),
        ("getUser_", "get_user_"),
        ("get_User", "get_user"),
        ("_a_b__.c_", "a_b__.c_"),
        // Empty segments are dropped.
        ("x..y", "x.y"),
        ("._a_._", "a_"),
        ("..", ""),
        ("", ""),
        ("---", ""),
    ] {
        assert_eq!(normalize_module_id(raw), want, "input {raw:?}");
    }
}

#[test]
fn test_normalize_module_id_non_ascii_never_survives() {
    for (raw, want) in [
        // U+212A KELVIN SIGN lowercases to ASCII `k` under Unicode rules;
        // lowercasing only after the alphabet step keeps it out.
        ("get\u{212A}elvin", "get_elvin"),
        ("\u{212A}", ""),
        // U+017F LATIN SMALL LETTER LONG S: a case-insensitive `[a-z]`
        // would accept it.
        ("\u{17F}ort", "ort"),
        // U+0130 LATIN CAPITAL LETTER I WITH DOT ABOVE.
        ("\u{130}stanbul", "stanbul"),
        // U+0663 ARABIC-INDIC DIGIT THREE: `\d` would accept it.
        ("v\u{663}", "v_"),
        ("caf\u{E9}", "caf_"),
        // Astral: one code point, so exactly one `_` (two UTF-16 code
        // units, which a non-Unicode JavaScript regex would turn into
        // `__`).
        ("\u{1F600}emoji", "emoji"),
        ("a\u{1F600}b", "a_b"),
    ] {
        assert_eq!(normalize_module_id(raw), want, "input {raw:?}");
    }
}

#[test]
fn test_normalize_module_id_output_alphabet_and_idempotence() {
    let inputs = [
        "getUserById",
        "getHTTPResponse",
        "OAuth2Token",
        "getIDs",
        "list-pets",
        "Custom-Space.GetThing",
        "Pet-Store.users.get",
        "__private__",
        "x..y",
        "a b/c{d}",
        "get\u{212A}elvin",
        "\u{1F600}emoji",
        "v1.2fa.post",
        "already_snake.case",
        "getUser_",
        "__a__.__b__",
        "caf\u{E9}",
        "",
    ];
    for raw in inputs {
        let once = normalize_module_id(raw);
        assert_eq!(normalize_module_id(&once), once, "not idempotent: {raw:?}");
        assert!(
            once.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.'),
            "{raw:?} -> {once:?} left the alphabet"
        );
        if !once.is_empty() {
            assert!(
                once.split('.')
                    .all(|segment| !segment.is_empty() && !segment.starts_with('_')),
                "{raw:?} -> {once:?} has an empty or `_`-leading segment"
            );
        }
    }
}

// ---- legality_warning ----

#[test]
fn test_legality_warning_none_for_legal_ids() {
    for id in [
        "users.get",
        "get_user_by_id",
        "v1.pets.get",
        "a",
        "a1_b2.c3",
    ] {
        assert_eq!(legality_warning(id), None, "id {id:?}");
    }
}

#[test]
fn test_legality_warning_names_first_illegal_segment() {
    assert_eq!(
            legality_warning("v1.2fa.post").as_deref(),
            Some(
                "module_id 'v1.2fa.post' is not a legal apcore module ID: segment '2fa' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            )
        );
    assert_eq!(
            legality_warning("3ds.4ds").as_deref(),
            Some(
                "module_id '3ds.4ds' is not a legal apcore module ID: segment '3ds' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            )
        );
}

#[test]
fn test_legality_warning_empty_id_names_empty_segment() {
    assert_eq!(
            legality_warning("").as_deref(),
            Some(
                "module_id '' is not a legal apcore module ID: segment '' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            )
        );
}

// ---- OpenAPIScanner::scan ----

#[test]
fn test_scan_rejects_swagger_2() {
    let spec = json!({"swagger": "2.0", "info": {"title": "t", "version": "1.0.0"}, "paths": {}});
    let scanner = OpenAPIScanner::new();
    let result = block_on(scanner.scan(&spec, &ScanOptions::new()));
    assert!(matches!(result, Err(ScannerError::InvalidSpec(_))));
}

#[test]
fn test_scan_empty_paths() {
    let spec = json!({"openapi": "3.0.3", "info": {"title": "t", "version": "1.0.0"}, "paths": {}});
    let scanner = OpenAPIScanner::new();
    let result = block_on(scanner.scan(&spec, &ScanOptions::new())).unwrap();
    assert!(result.is_empty());
}

#[test]
fn test_scan_single_get() {
    let spec = json!({
        "openapi": "3.0.3",
        "info": {"title": "t", "version": "1.0.0"},
        "paths": {
            "/users": {"get": {"responses": {"200": {"description": "ok"}}}}
        }
    });
    let scanner = OpenAPIScanner::new();
    let modules = block_on(scanner.scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0].module_id, "users.get");
    assert_eq!(
        modules[0]
            .metadata
            .get("http_method")
            .and_then(Value::as_str),
        Some("GET")
    );
}

#[test]
fn test_scan_effective_parameters_merges_refs_and_keeps_legacy_scan_unchanged() {
    let spec = json!({
        "openapi": "3.1.0",
        "components": {
            "parameters": {
                "Item/ID": {"name": "id", "in": "path", "required": true,
                    "schema": {"type": "string"}},
                "Link": {"$ref": "#/components/parameters/Item~1ID"},
                "Query Filter": {"name": "id", "in": "query", "schema": {"type": "integer"}},
                "Trace": {"name": "trace", "in": "query", "schema": {"type": "boolean"}}
            },
            "schemas": {"Payload": {"type": "object", "properties": {
                "label": {"type": "string"}
            }, "required": ["label"]}}
        },
        "paths": {"/items/{id}": {
            "parameters": [
                {"$ref": "#/components/parameters/Link"},
                {"$ref": "#/components/parameters/Query%20Filter"},
                {"name": "limit", "in": "query", "required": true, "schema": {"type": "integer"}}
            ],
            "post": {
                "parameters": [
                    {"name": "limit", "in": "query", "schema": {"type": "number"}},
                    {"$ref": "#/components/parameters/Trace"}
                ],
                "requestBody": {"content": {"application/json": {"schema":
                    {"$ref": "#/components/schemas/Payload"}
                }}}
            }
        }}
    });
    let scanner = OpenAPIScanner::new();
    let legacy = block_on(scanner.scan(&spec, &ScanOptions::new())).unwrap();
    let modules =
        block_on(scanner.scan_with_effective_parameters(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules[0].module_id, legacy[0].module_id);
    assert!(legacy[0].input_schema["properties"]["id"].is_null());
    assert!(legacy[0].input_schema["properties"]["trace"].is_null());
    assert!(OpenApiProxyInputs::from_module(&legacy[0])
        .unwrap()
        .is_none());
    let module = &modules[0];
    assert_eq!(module.input_schema["properties"]["limit"]["type"], "number");
    assert_eq!(
        module.input_schema["properties"]["trace"]["type"],
        "boolean"
    );
    assert_eq!(module.input_schema["required"], json!(["id", "label"]));
    let inputs = OpenApiProxyInputs::from_module(module).unwrap().unwrap();
    assert_eq!(inputs.path, ["id"]);
    assert_eq!(inputs.query, ["id", "limit", "trace"]);
    assert_eq!(inputs.body, ["label"]);
    assert!(inputs.problems.is_empty());
}

#[test]
fn test_scan_effective_parameters_preserves_openapi_boolean_schemas() {
    use crate::toolkit::openapi_parameters::{OpenApiParameterProblem, OpenApiParameterScope};

    let spec = json!({
        "openapi": "3.1.0",
        "paths": {"/items": {
            "parameters": [
                {"$ref": "#/components/parameters/Allowed"},
                {"$ref": "#/components/parameters/Forbidden"}
            ],
            "get": {"parameters": [
                {"name": "from_schema_ref", "in": "query",
                    "schema": {"$ref": "#/components/schemas/RejectAll"}},
                {"name": "nested", "in": "query", "schema": {"allOf": [
                    true, {"type": "object", "properties": {
                        "direct": false,
                        "from_ref": {"$ref": "#/components/schemas/AcceptAll"},
                        "accept_with_siblings": {
                            "$ref": "#/components/schemas/AcceptAll", "type": "integer"
                        },
                        "reject_with_siblings": {
                            "$ref": "#/components/schemas/RejectAll",
                            "allOf": [{"type": "integer"}], "x-sensitive": true
                        }
                    }}
                ]}}
            ]}
        }},
        "components": {
            "parameters": {
                "Allowed": {"name": "allowed", "in": "query", "schema": true},
                "Forbidden": {"name": "forbidden", "in": "query", "schema": false}
            },
            "schemas": {"AcceptAll": true, "RejectAll": false}
        }
    });
    let scanner = OpenAPIScanner::new();
    let modules =
        block_on(scanner.scan_with_effective_parameters(&spec, &ScanOptions::new())).unwrap();
    let module = &modules[0];
    assert_eq!(
        module.input_schema["properties"],
        json!({"allowed": true, "forbidden": false, "from_schema_ref": false,
        "nested": {"allOf": [true, {"type": "object",
            "properties": {
                "direct": false,
                "from_ref": true,
                "accept_with_siblings": {"type": "integer"},
                "reject_with_siblings": {
                    "allOf": [false, {"type": "integer"}], "x-sensitive": true
                }
            }}]}})
    );
    let inputs = OpenApiProxyInputs::from_module(module).unwrap().unwrap();
    assert_eq!(
        inputs.query,
        ["allowed", "forbidden", "from_schema_ref", "nested"]
    );
    assert_eq!(
        inputs.problems,
        [OpenApiParameterProblem::UnsupportedInput {
            scope: OpenApiParameterScope::Operation,
            location: "query".into(),
            name: "nested".into(),
            reason: "query_serialization".into(),
        }]
    );

    let legacy = block_on(scanner.scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(
        legacy[0].input_schema["properties"]["from_schema_ref"],
        json!({})
    );
    assert_eq!(
        legacy[0].input_schema["properties"]["nested"]["allOf"][1]["properties"]["from_ref"],
        json!({})
    );
}

#[test]
fn test_scan_effective_parameter_problems_are_local_to_selected_operations() {
    let spec = json!({
        "openapi": "3.1.0",
        "paths": {
            "/ok": {"get": {}},
            "/broken": {"get": {"parameters": [
                {"$ref": "#/components/parameters/Cycle"},
                {"$ref": "#/components/parameters/Missing"},
                {"$ref": "other.json#/components/parameters/Outside"},
                {"name": "repeated", "in": "query"},
                {"name": "repeated", "in": "query"}
            ]}}
        },
        "components": {"parameters": {
            "Cycle": {"$ref": "#/components/parameters/Cycle"}
        }}
    });
    let scanner = OpenAPIScanner::new();
    let options = ScanOptions {
        include: Some("^ok\\.get$".into()),
        ..ScanOptions::new()
    };
    let filtered = block_on(scanner.scan_with_effective_parameters(&spec, &options)).unwrap();
    assert_eq!(filtered.len(), 1);
    assert!(OpenApiProxyInputs::from_module(&filtered[0])
        .unwrap()
        .unwrap()
        .problems
        .is_empty());
    let modules =
        block_on(scanner.scan_with_effective_parameters(&spec, &ScanOptions::new())).unwrap();
    let broken = modules
        .iter()
        .find(|module| module.module_id == "broken.get")
        .unwrap();
    let problems = OpenApiProxyInputs::from_module(broken)
        .unwrap()
        .unwrap()
        .problems;
    assert_eq!(problems.len(), 4);
    let messages: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert!(messages[0].contains("cyclic"));
    assert!(messages[1].contains("Missing"));
    assert!(messages[2].contains("same-document"));
    assert!(messages[3].contains("repeated"));
}

#[test]
fn test_scan_effective_parameters_runs_after_transform_operation() {
    let spec = json!({
        "openapi": "3.0.3",
        "paths": {"/items": {
            "parameters": [{"name": "limit", "in": "query",
                "required": true, "schema": {"type": "integer"}}],
            "get": {"parameters": [{"name": "old", "in": "query"}]}
        }}
    });
    let options = ScanOptions {
        transform_operation: Some(Box::new(|_, _, operation| {
            let mut transformed = operation.clone();
            transformed["parameters"] = json!([
                {"name": "limit", "in": "query", "schema": {"type": "number"}},
                {"name": "new", "in": "query", "schema": {"type": "boolean"}}
            ]);
            Some(transformed)
        })),
        ..ScanOptions::new()
    };
    let scanner = OpenAPIScanner::new();
    let modules = block_on(scanner.scan_with_effective_parameters(&spec, &options)).unwrap();
    let module = &modules[0];
    let inputs = OpenApiProxyInputs::from_module(module).unwrap().unwrap();
    assert_eq!(inputs.query, ["limit", "new"]);
    assert!(module.input_schema["properties"]["old"].is_null());
    assert_eq!(module.input_schema["properties"]["limit"]["type"], "number");
    assert_eq!(module.input_schema["required"], json!([]));
}

#[test]
fn test_scan_invalid_include_regex_is_pattern_error() {
    let spec = json!({
        "openapi": "3.0.3",
        "info": {"title": "t", "version": "1.0.0"},
        "paths": {"/users": {"get": {"responses": {"200": {"description": "ok"}}}}}
    });
    let scanner = OpenAPIScanner::new();
    let options = ScanOptions {
        include: Some("[invalid".to_string()),
        ..ScanOptions::new()
    };
    let result = block_on(scanner.scan(&spec, &options));
    assert!(matches!(result, Err(ScannerError::Pattern(_))));
}

#[test]
fn test_get_source_name() {
    assert_eq!(OpenAPIScanner::new().get_source_name(), "openapi");
}

fn spec_with_paths(paths: Value) -> Value {
    json!({
        "openapi": "3.0.3",
        "info": {"title": "t", "version": "1.0.0"},
        "paths": paths
    })
}

fn ok_response() -> Value {
    json!({"200": {"description": "ok"}})
}

fn scan_ids(spec: &Value, options: &ScanOptions) -> Vec<String> {
    block_on(OpenAPIScanner::new().scan(spec, options))
        .unwrap()
        .into_iter()
        .map(|m| m.module_id)
        .collect()
}

#[test]
fn test_scan_operation_id_normalised_raw_value_kept_in_metadata() {
    let spec = spec_with_paths(json!({
        "/pets": {"get": {"operationId": "listPets", "responses": ok_response()}}
    }));
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules[0].module_id, "list_pets");
    assert!(modules[0].warnings.is_empty());
    assert_eq!(
        modules[0].metadata["openapi"]["operation_id"],
        json!("listPets")
    );
}

#[test]
fn test_scan_prefix_normalised_with_id() {
    let spec = spec_with_paths(json!({"/users": {"get": {"responses": ok_response()}}}));
    let options = ScanOptions {
        base_path_prefix: Some("Pet-Store".to_string()),
        ..ScanOptions::new()
    };
    assert_eq!(scan_ids(&spec, &options), vec!["pet_store.users.get"]);
}

#[test]
fn test_scan_derive_hook_output_normalised() {
    let spec = spec_with_paths(json!({"/widgets": {"get": {"responses": ok_response()}}}));
    let options = ScanOptions {
        derive_module_id: Some(Box::new(|_, _, _| {
            Some("Custom-Space.GetThing".to_string())
        })),
        ..ScanOptions::new()
    };
    assert_eq!(scan_ids(&spec, &options), vec!["custom_space.get_thing"]);
}

#[test]
fn test_scan_legal_hook_id_never_rewritten() {
    // A trailing `_` is stripped only from an `operationId`; the final
    // normalisation leaves a legal ID a hook chose exactly as it is.
    let spec = spec_with_paths(json!({"/widgets": {"get": {"responses": ok_response()}}}));
    let options = ScanOptions {
        derive_module_id: Some(Box::new(|_, _, _| Some("abc_.x__y_".to_string()))),
        ..ScanOptions::new()
    };
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &options)).unwrap();
    assert_eq!(modules[0].module_id, "abc_.x__y_");
    assert!(modules[0].warnings.is_empty());
}

#[test]
fn test_scan_transform_module_output_normalised() {
    let spec = spec_with_paths(json!({"/widgets": {"get": {"responses": ok_response()}}}));
    let options = ScanOptions {
        transform_module: Some(Box::new(|mut module| {
            module.module_id = format!("Renamed-By.{}", module.module_id);
            Some(module)
        })),
        ..ScanOptions::new()
    };
    assert_eq!(scan_ids(&spec, &options), vec!["renamed_by.widgets.get"]);
}

#[test]
fn test_scan_include_matches_normalised_id() {
    let spec = spec_with_paths(json!({
        "/users/{id}": {"get": {"operationId": "getUserById", "responses": ok_response()}},
        "/pets": {"get": {"operationId": "listPets", "responses": ok_response()}}
    }));
    let options = ScanOptions {
        include: Some("^get_user_by_id$".to_string()),
        ..ScanOptions::new()
    };
    assert_eq!(scan_ids(&spec, &options), vec!["get_user_by_id"]);
}

#[test]
fn test_scan_collision_created_by_normalisation_resolved_by_dedup() {
    let spec = spec_with_paths(json!({
        "/a": {"get": {"operationId": "listPets", "responses": ok_response()}},
        "/b": {"get": {"operationId": "list-pets", "responses": ok_response()}}
    }));
    assert_eq!(
        scan_ids(&spec, &ScanOptions::new()),
        vec!["list_pets", "list_pets_2"]
    );
}

#[test]
fn test_scan_illegal_id_emitted_with_legality_warning() {
    let spec = spec_with_paths(json!({"/v1/2fa": {"post": {"responses": ok_response()}}}));
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules.len(), 1, "an illegal ID is still emitted");
    assert_eq!(modules[0].module_id, "v1.2fa.post");
    assert_eq!(
            modules[0].warnings,
            vec![
                "module_id 'v1.2fa.post' is not a legal apcore module ID: segment '2fa' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            ]
        );
}

#[test]
fn test_scan_hook_empty_id_emitted_with_legality_warning() {
    let spec = spec_with_paths(json!({"/widgets": {"get": {"responses": ok_response()}}}));
    let options = ScanOptions {
        derive_module_id: Some(Box::new(|_, _, _| Some("--".to_string()))),
        ..ScanOptions::new()
    };
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &options)).unwrap();
    assert_eq!(modules[0].module_id, "");
    assert_eq!(
            modules[0].warnings,
            vec![
                "module_id '' is not a legal apcore module ID: segment '' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            ]
        );
}

#[test]
fn test_scan_legality_warning_names_deduplicated_id_after_rename_warning() {
    let spec = spec_with_paths(json!({
        "/a": {"get": {"operationId": "3ds", "responses": ok_response()}},
        "/b": {"get": {"operationId": "3ds", "responses": ok_response()}}
    }));
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules[0].module_id, "3ds");
    assert_eq!(
            modules[0].warnings,
            vec![
                "module_id '3ds' is not a legal apcore module ID: segment '3ds' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook"
            ]
        );
    assert_eq!(modules[1].module_id, "3ds_2");
    assert_eq!(
            modules[1].warnings,
            vec![
                "Module ID renamed from '3ds' to '3ds_2' to avoid collision",
                "module_id '3ds_2' is not a legal apcore module ID: segment '3ds_2' must match ^[a-z][a-z0-9_]*$; name this operation with a derive_module_id or transform_module hook",
            ]
        );
}

#[test]
fn test_scan_legality_not_checked_on_filtered_out_modules() {
    let spec = spec_with_paths(json!({
        "/v1/2fa": {"post": {"responses": ok_response()}},
        "/users": {"get": {"responses": ok_response()}}
    }));
    let options = ScanOptions {
        exclude: Some("2fa".to_string()),
        ..ScanOptions::new()
    };
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &options)).unwrap();
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0].module_id, "users.get");
    assert!(modules[0].warnings.is_empty());
}

#[test]
fn test_scan_fastapi_operation_id_passes_through_unchanged() {
    let spec = spec_with_paths(json!({
        "/items/{item_id}": {"get": {
            "operationId": "read_item_items__item_id__get",
            "responses": ok_response()
        }}
    }));
    let modules = block_on(OpenAPIScanner::new().scan(&spec, &ScanOptions::new())).unwrap();
    assert_eq!(modules[0].module_id, "read_item_items__item_id__get");
    assert!(modules[0].warnings.is_empty());
}

// ---- load_spec ----

#[cfg(feature = "http-proxy")]
#[test]
fn test_load_spec_local_json_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spec.json");
    std::fs::write(&path, r#"{"openapi": "3.0.3", "paths": {}}"#).unwrap();
    let doc = block_on(load_spec(path.to_str().unwrap())).unwrap();
    assert_eq!(doc["openapi"], "3.0.3");
}

#[cfg(feature = "http-proxy")]
#[test]
fn test_load_spec_local_yaml_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spec.yaml");
    std::fs::write(&path, "openapi: 3.0.3\npaths: {}\n").unwrap();
    let doc = block_on(load_spec(path.to_str().unwrap())).unwrap();
    assert_eq!(doc["openapi"], "3.0.3");
}

#[cfg(feature = "http-proxy")]
#[test]
fn test_load_spec_missing_file_is_io_error() {
    let result = block_on(load_spec("/nonexistent/path/spec.json"));
    assert!(matches!(result, Err(LoadSpecError::Io(_))));
}

#[cfg(feature = "http-proxy")]
#[test]
fn test_load_spec_malformed_json_is_json_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.json");
    std::fs::write(&path, "{not valid json").unwrap();
    let result = block_on(load_spec(path.to_str().unwrap()));
    assert!(matches!(result, Err(LoadSpecError::Json(_))));
}

// The four tests above only ever exercise the local-file branch of
// `load_spec_with_options`; none of them ever build a `reqwest::Client`
// or open a socket. This drives the `http://` branch (source lines
// ~613-626) against a real loopback HTTP server, following the same
// hand-rolled-responder pattern used for the W2 regression tests in
// `src/output/http_proxy_writer.rs`. `futures::executor::block_on` (this
// module's `block_on` helper) has no I/O reactor, so this needs a real
// `tokio` runtime -- hence `#[tokio::test]` rather than the shared
// helper.
#[cfg(feature = "http-proxy")]
#[tokio::test]
async fn test_load_spec_with_options_http_branch_fetches_from_loopback_server() {
    use std::io::{Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock listener");
    let addr = listener.local_addr().expect("local_addr");
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = r#"{"openapi":"3.0.3","paths":{}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });

    let url = format!("http://{addr}/spec.json");
    let doc = load_spec_with_options(&url, &LoadSpecOptions::default())
        .await
        .expect("load_spec_with_options over http");
    assert_eq!(doc["openapi"], "3.0.3");

    handle.join().expect("mock server thread panicked");
}
