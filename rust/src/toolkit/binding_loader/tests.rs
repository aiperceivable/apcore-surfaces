use super::*;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn minimal_entry() -> Value {
    json!({"module_id": "x.y", "target": "pkg:func"})
}

fn full_entry() -> Value {
    json!({
        "module_id": "users.get_user",
        "target": "myapp.views:get_user",
        "description": "Get a user",
        "documentation": "Returns a user by ID.",
        "tags": ["users", "get"],
        "version": "2.0.0",
        "annotations": {"readonly": true, "cacheable": true, "cache_ttl": 60},
        "examples": [
            {"title": "happy", "inputs": {"id": 1}, "output": {"name": "alice"}}
        ],
        "metadata": {"http_method": "GET"},
        "input_schema": {"type": "object"},
        "output_schema": {"type": "object"},
        "display": {"mcp": {"alias": "users_get"}, "alias": "users.get"},
        "suggested_alias": "users.get.alt",
        "warnings": ["stale"]
    })
}

#[test]
fn test_loose_minimum_entry() {
    let loader = BindingLoader::new();
    let modules = loader
        .load_data(&json!({"bindings": [minimal_entry()]}), false)
        .unwrap();
    assert_eq!(modules.len(), 1);
    let m = &modules[0];
    assert_eq!(m.module_id, "x.y");
    assert_eq!(m.target, "pkg:func");
    assert_eq!(m.description, "");
    assert_eq!(m.version, "1.0.0");
    assert!(m.annotations.is_none());
    assert!(m.display.is_none());
    assert!(m.tags.is_empty());
    assert_eq!(m.input_schema, json!({}));
    assert_eq!(m.output_schema, json!({}));
}

// D11-5b regression: `__proto__` / `constructor` / `prototype` keys in
// binding-YAML metadata must be dropped at parse time so they cannot
// propagate to JS-side consumers (cross-language prototype-pollution
// guard). Mirrors the TypeScript loader's `PROTO_DENY` and the Python
// loader's `_FORBIDDEN_METADATA_KEYS`.
#[test]
fn test_metadata_filters_proto_pollution_keys() {
    let loader = BindingLoader::new();
    let entry = json!({
        "module_id": "x.y",
        "target": "pkg:func",
        "metadata": {
            "__proto__": {"polluted": true},
            "constructor": "evil",
            "prototype": ["bad"],
            "safe_key": "kept",
        }
    });
    let modules = loader
        .load_data(&json!({"bindings": [entry]}), false)
        .unwrap();
    assert_eq!(modules.len(), 1);
    let metadata = &modules[0].metadata;
    assert!(!metadata.contains_key("__proto__"));
    assert!(!metadata.contains_key("constructor"));
    assert!(!metadata.contains_key("prototype"));
    assert_eq!(metadata.get("safe_key"), Some(&json!("kept")));
}

#[test]
fn test_strict_requires_input_schema() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"bindings": [minimal_entry()]}), true)
        .unwrap_err();
    match err {
        BindingLoadError::MissingFields {
            missing_fields,
            module_id,
            ..
        } => {
            assert!(missing_fields.contains(&"input_schema".to_string()));
            assert!(missing_fields.contains(&"output_schema".to_string()));
            assert_eq!(module_id.as_deref(), Some("x.y"));
        }
        _ => panic!("expected MissingFields, got {err:?}"),
    }
}

#[test]
fn test_strict_accepts_when_schemas_present() {
    let loader = BindingLoader::new();
    let entry = json!({
        "module_id": "x.y",
        "target": "pkg:func",
        "input_schema": {"type": "object"},
        "output_schema": {"type": "object"}
    });
    let modules = loader
        .load_data(&json!({"bindings": [entry]}), true)
        .unwrap();
    assert_eq!(modules.len(), 1);
}

#[test]
fn test_missing_module_id_always_fails() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"bindings": [{"target": "p:f"}]}), false)
        .unwrap_err();
    assert!(matches!(
        err,
        BindingLoadError::MissingFields { ref missing_fields, .. }
            if missing_fields.contains(&"module_id".to_string())
    ));
}

#[test]
fn test_missing_target_always_fails() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"bindings": [{"module_id": "x"}]}), false)
        .unwrap_err();
    assert!(matches!(
        err,
        BindingLoadError::MissingFields { ref missing_fields, .. }
            if missing_fields.contains(&"target".to_string())
    ));
}

#[test]
fn test_missing_bindings_key() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"spec_version": "1.0"}), false)
        .unwrap_err();
    assert!(matches!(
        err,
        BindingLoadError::InvalidStructure { ref reason, .. } if reason.contains("bindings")
    ));
}

#[test]
fn test_top_level_not_mapping() {
    let loader = BindingLoader::new();
    let err = loader.load_data(&json!(["a", "b"]), false).unwrap_err();
    assert!(matches!(
        err,
        BindingLoadError::InvalidStructure { ref reason, .. } if reason.contains("mapping")
    ));
}

#[test]
fn test_unknown_top_level_key_is_rejected() {
    let loader = BindingLoader::new();
    for strict in [false, true] {
        let err = loader
            .load_data(
                &json!({"bindings": [minimal_entry()], "bindingz": []}),
                strict,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            BindingLoadError::InvalidStructure { ref reason, .. }
                if reason.contains("unknown top-level") && reason.contains("bindingz")
        ));
    }
}

#[test]
fn test_unknown_binding_entry_key_is_rejected() {
    let loader = BindingLoader::new();
    for strict in [false, true] {
        let err = loader
            .load_data(
                &json!({"bindings": [{"module_id": "x", "target": "p:f", "targte": "typo"}]}),
                strict,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            BindingLoadError::InvalidStructure { ref reason, .. }
                if reason.contains("unknown binding entry") && reason.contains("targte")
        ));
    }
}

#[test]
fn test_one_sided_schema_pair_is_rejected_in_loose_and_strict_modes() {
    let loader = BindingLoader::new();
    for entry in [
        json!({
            "module_id": "x",
            "target": "p:f",
            "input_schema": {"type": "object"}
        }),
        json!({
            "module_id": "x",
            "target": "p:f",
            "output_schema": {"type": "object"}
        }),
    ] {
        for strict in [false, true] {
            let err = loader
                .load_data(&json!({"bindings": [entry]}), strict)
                .unwrap_err();
            assert!(matches!(
                err,
                BindingLoadError::InvalidStructure { ref reason, .. }
                    if reason.contains("input_schema and output_schema")
            ));
        }
    }
}

#[test]
fn test_entry_not_a_mapping() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"bindings": ["scalar"]}), false)
        .unwrap_err();
    assert!(matches!(
        err,
        BindingLoadError::InvalidStructure { ref reason, .. } if reason.contains("mapping")
    ));
}

#[test]
fn test_annotations_parsed() {
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(&json!({"bindings": [full_entry()]}), false)
        .unwrap()[0];
    let ann = m.annotations.as_ref().expect("annotations should parse");
    assert!(ann.readonly);
    assert!(ann.cacheable);
    assert_eq!(ann.cache_ttl, 60);
}

#[test]
fn test_annotations_wrong_type_treated_as_none() {
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(
            &json!({"bindings": [{"module_id": "x", "target": "p:f", "annotations": "readonly"}]}),
            false,
        )
        .unwrap()[0];
    assert!(m.annotations.is_none());
}

#[test]
fn test_missing_fields_error_message_is_readable() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(&json!({"bindings": [{"module_id": "x"}]}), false)
        .unwrap_err();
    let msg = err.to_string();
    // No raw debug-format wrappers leak into the user-facing message.
    assert!(!msg.contains("Some("), "got: {msg}");
    assert!(!msg.contains("None"), "got: {msg}");
    assert!(msg.contains("x"), "module_id missing from message: {msg}");
    assert!(msg.contains("target"), "missing field not listed: {msg}");
}

#[test]
fn test_display_wrong_type_dropped() {
    // Malformed display (non-object) is dropped. We can't easily capture
    // tracing warnings without a subscriber, but we assert the drop occurs.
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(
            &json!({"bindings": [{"module_id": "x", "target": "p:f", "display": "not-a-dict"}]}),
            false,
        )
        .unwrap()[0];
    assert!(m.display.is_none());
}

#[test]
fn test_display_null_dropped() {
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(
            &json!({"bindings": [{"module_id": "x", "target": "p:f", "display": null}]}),
            false,
        )
        .unwrap()[0];
    assert!(m.display.is_none());
}

#[test]
fn test_display_preserved() {
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(&json!({"bindings": [full_entry()]}), false)
        .unwrap()[0];
    assert_eq!(
        m.display.as_ref().unwrap(),
        &json!({"mcp": {"alias": "users_get"}, "alias": "users.get"})
    );
}

#[test]
fn test_examples_parsed() {
    let loader = BindingLoader::new();
    let m = &loader
        .load_data(&json!({"bindings": [full_entry()]}), false)
        .unwrap()[0];
    assert_eq!(m.examples.len(), 1);
    assert_eq!(m.examples[0].title, "happy");
}

#[test]
fn test_file_too_large_error_variant() {
    // Verify the FileTooLarge variant can be constructed and displays correctly.
    // The actual 16 MiB threshold is impractical to trigger in a unit test
    // (we'd need to write a 16 MiB file), but this test confirms the error
    // type is wired up and the display message is sensible.
    let err = BindingLoadError::FileTooLarge {
        path: "/bindings/huge.binding.yaml".to_string(),
        size: MAX_BINDING_FILE_SIZE + 1,
        max: MAX_BINDING_FILE_SIZE,
    };
    let msg = err.to_string();
    assert!(
        msg.contains("too large"),
        "message should mention size: {msg}"
    );
    assert!(
        msg.contains("huge.binding.yaml"),
        "message should mention path: {msg}"
    );
}

#[test]
fn test_load_single_file() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("one.binding.yaml");
    let doc = json!({"spec_version": "1.0", "bindings": [full_entry()]});
    fs::write(&file, serde_yaml_ng::to_string(&doc).unwrap()).unwrap();
    let modules = BindingLoader::new().load(&file, false, false).unwrap();
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0].module_id, "users.get_user");
}

#[test]
fn test_load_directory_sorted() {
    let dir = TempDir::new().unwrap();
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        let f = dir.path().join(format!("{name}.binding.yaml"));
        let doc = json!({
            "spec_version": "1.0",
            "bindings": [{"module_id": name, "target": format!("pkg:f{i}")}]
        });
        fs::write(&f, serde_yaml_ng::to_string(&doc).unwrap()).unwrap();
    }
    fs::write(dir.path().join("unrelated.yaml"), "irrelevant: true").unwrap();

    let modules = BindingLoader::new().load(dir.path(), false, false).unwrap();
    let ids: Vec<&str> = modules.iter().map(|m| m.module_id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b", "c"]);
}

#[test]
fn test_nonexistent_path() {
    let dir = TempDir::new().unwrap();
    let err = BindingLoader::new()
        .load(&dir.path().join("nope"), false, false)
        .unwrap_err();
    assert!(matches!(err, BindingLoadError::PathNotFound { .. }));
}

#[test]
fn test_malformed_yaml() {
    let dir = TempDir::new().unwrap();
    let f = dir.path().join("bad.binding.yaml");
    fs::write(&f, "::: not yaml :::\n  - [").unwrap();
    let err = BindingLoader::new().load(&f, false, false).unwrap_err();
    assert!(matches!(err, BindingLoadError::YamlParse { .. }));
}

#[test]
fn test_empty_file_skipped() {
    let dir = TempDir::new().unwrap();
    let f = dir.path().join("empty.binding.yaml");
    fs::write(&f, "").unwrap();
    let modules = BindingLoader::new().load(&f, false, false).unwrap();
    assert!(modules.is_empty());
}

#[test]
fn test_round_trip_with_yaml_writer() {
    use crate::toolkit::output::yaml_writer::YAMLWriter;

    let mut original = ScannedModule::new(
        "round.trip".into(),
        "Round-trip test".into(),
        json!({"type": "object", "properties": {"q": {"type": "string"}}}),
        json!({"type": "object"}),
        vec!["demo".into()],
        "demo.app:handler".into(),
    );
    original.version = "1.2.3".into();
    original.annotations = Some(ModuleAnnotations {
        readonly: true,
        streaming: true,
        cache_ttl: 30,
        ..Default::default()
    });
    original.documentation = Some("Docs here".into());
    original.metadata.insert("http_method".into(), json!("GET"));
    original.display = Some(json!({"mcp": {"alias": "rt"}, "alias": "round-trip"}));

    let dir = TempDir::new().unwrap();
    YAMLWriter
        .write(
            &[original.clone()],
            dir.path().to_str().unwrap(),
            false,
            false,
            None,
        )
        .unwrap();

    let loaded = BindingLoader::new().load(dir.path(), false, false).unwrap();
    assert_eq!(loaded.len(), 1);
    let m = &loaded[0];
    assert_eq!(m.module_id, original.module_id);
    assert_eq!(m.target, original.target);
    assert_eq!(m.description, original.description);
    assert_eq!(m.documentation, original.documentation);
    assert_eq!(m.tags, original.tags);
    assert_eq!(m.version, original.version);
    assert_eq!(m.input_schema, original.input_schema);
    assert_eq!(m.output_schema, original.output_schema);
    assert_eq!(m.metadata, original.metadata);
    assert_eq!(m.display, original.display);
    let ann = m.annotations.as_ref().unwrap();
    assert!(ann.readonly);
    assert!(ann.streaming);
    assert_eq!(ann.cache_ttl, 30);
}

// ---- Wrong-type scalar rejection (D1-1 regression guard) ----

#[test]
fn test_wrong_type_module_id_integer_rejected() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(
            &json!({"bindings": [{"module_id": 42, "target": "p:f"}]}),
            false,
        )
        .unwrap_err();
    assert!(
        matches!(
            &err,
            BindingLoadError::MissingFields { missing_fields, .. }
                if missing_fields.iter().any(|f| f == "module_id")
        ),
        "got: {err:?}"
    );
}

#[test]
fn test_wrong_type_target_bool_rejected() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(
            &json!({"bindings": [{"module_id": "x", "target": true}]}),
            false,
        )
        .unwrap_err();
    assert!(
        matches!(
            &err,
            BindingLoadError::MissingFields { missing_fields, .. }
                if missing_fields.iter().any(|f| f == "target")
        ),
        "got: {err:?}"
    );
}

#[test]
fn test_empty_string_module_id_rejected() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(
            &json!({"bindings": [{"module_id": "", "target": "p:f"}]}),
            false,
        )
        .unwrap_err();
    assert!(
        matches!(
            &err,
            BindingLoadError::MissingFields { missing_fields, .. }
                if missing_fields.iter().any(|f| f == "module_id")
        ),
        "got: {err:?}"
    );
}

#[test]
fn test_strict_wrong_type_input_schema_rejected() {
    let loader = BindingLoader::new();
    let err = loader
        .load_data(
            &json!({"bindings": [{
                "module_id": "x",
                "target": "p:f",
                "input_schema": 42,
                "output_schema": {"type": "object"}
            }]}),
            true,
        )
        .unwrap_err();
    assert!(
        matches!(
            &err,
            BindingLoadError::MissingFields { missing_fields, .. }
                if missing_fields.iter().any(|f| f == "input_schema")
        ),
        "got: {err:?}"
    );
}

// ---- Recursive WalkDir error propagation (D1-2 regression guard) ----

#[test]
#[cfg(unix)]
fn test_recursive_load_surfaces_walkdir_errors() {
    use std::os::unix::fs::PermissionsExt;

    // Running as root bypasses UNIX permissions and makes this test
    // a no-op. Skip in that case rather than produce a misleading pass.
    let is_root = libc_geteuid() == 0;
    if is_root {
        return;
    }

    let dir = TempDir::new().unwrap();
    let unreadable = dir.path().join("unreadable");
    fs::create_dir(&unreadable).unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

    let result = BindingLoader::new().load(dir.path(), false, true);

    // Restore permissions so TempDir::drop can clean up.
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o755)).ok();

    assert!(
        matches!(result, Err(BindingLoadError::FileRead { .. })),
        "recursive load should propagate per-entry I/O errors, got: {result:?}",
    );
}

#[cfg(unix)]
fn libc_geteuid() -> u32 {
    // Avoid a libc dev-dep solely for this test — inline the syscall.
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` is a stateless C function that takes no args
    // and returns the effective UID.
    unsafe { geteuid() }
}

#[test]
fn test_load_recursive_finds_nested_files() {
    let dir = TempDir::new().unwrap();
    let subdir = dir.path().join("sub");
    fs::create_dir(&subdir).unwrap();

    // File in root dir
    let doc_root =
        json!({"spec_version": "1.0", "bindings": [{"module_id": "root.mod", "target": "pkg:f0"}]});
    fs::write(
        dir.path().join("root.binding.yaml"),
        serde_yaml_ng::to_string(&doc_root).unwrap(),
    )
    .unwrap();

    // File in subdir
    let doc_sub =
        json!({"spec_version": "1.0", "bindings": [{"module_id": "sub.mod", "target": "pkg:f1"}]});
    fs::write(
        subdir.join("sub.binding.yaml"),
        serde_yaml_ng::to_string(&doc_sub).unwrap(),
    )
    .unwrap();

    // Non-recursive: only root
    let flat = BindingLoader::new().load(dir.path(), false, false).unwrap();
    let flat_ids: Vec<&str> = flat.iter().map(|m| m.module_id.as_str()).collect();
    assert_eq!(flat_ids, vec!["root.mod"]);

    // Recursive: both
    let recursive = BindingLoader::new().load(dir.path(), false, true).unwrap();
    let mut rec_ids: Vec<&str> = recursive.iter().map(|m| m.module_id.as_str()).collect();
    rec_ids.sort();
    assert_eq!(rec_ids, vec!["root.mod", "sub.mod"]);
}

// ---- Pattern matching (docs/features/binding-loader.md#pattern-matching) ----

#[test]
fn test_match_binding_pattern_star_semantics() {
    // `*` crosses `.`, matches zero characters, and does not exclude
    // leading-dot names.
    assert!(match_binding_pattern(
        "*.binding.yaml",
        "users.binding.yaml"
    ));
    assert!(match_binding_pattern(
        "*.binding.yaml",
        "a.b.c.binding.yaml"
    ));
    assert!(match_binding_pattern("*.binding.yaml", ".binding.yaml"));
    assert!(match_binding_pattern(
        "*.binding.yaml",
        ".hidden.binding.yaml"
    ));
    assert!(match_binding_pattern("*", "anything.at.all"));
    assert!(!match_binding_pattern(
        "*.binding.yaml",
        "users.binding.yml"
    ));
}

#[test]
fn test_match_binding_pattern_multiple_stars_backtrack() {
    assert!(match_binding_pattern(
        "*-*.binding.yaml",
        "api-v1.binding.yaml"
    ));
    assert!(!match_binding_pattern(
        "*-*.binding.yaml",
        "apiv1.binding.yaml"
    ));
    // `**` without a separator is just `*`; it is not globstar.
    assert!(match_binding_pattern(
        "**.binding.yaml",
        "users.binding.yaml"
    ));
}

#[test]
fn test_match_binding_pattern_question_is_exactly_one_char() {
    assert!(match_binding_pattern("v?.binding.yaml", "v1.binding.yaml"));
    assert!(!match_binding_pattern("v?.binding.yaml", "v.binding.yaml"));
    assert!(!match_binding_pattern(
        "v?.binding.yaml",
        "v10.binding.yaml"
    ));
    // `?` matches a literal dot like any other character.
    assert!(match_binding_pattern(
        "a?b.binding.yaml",
        "a.b.binding.yaml"
    ));
}

#[test]
fn test_match_binding_pattern_metachars_are_literal() {
    // Character classes and brace expansion are NOT supported.
    assert!(!match_binding_pattern(
        "[ab].binding.yaml",
        "a.binding.yaml"
    ));
    assert!(match_binding_pattern(
        "[ab].binding.yaml",
        "[ab].binding.yaml"
    ));
    assert!(!match_binding_pattern(
        "{a,b}.binding.yaml",
        "a.binding.yaml"
    ));
}

#[test]
fn test_match_binding_pattern_is_case_sensitive_and_anchored() {
    assert!(!match_binding_pattern(
        "*.binding.yaml",
        "users.BINDING.yaml"
    ));
    assert!(!match_binding_pattern(
        "API-*.binding.yaml",
        "api-v1.binding.yaml"
    ));
    // A literal pattern is anchored at both ends, not a substring search.
    assert!(match_binding_pattern(
        "users.binding.yaml",
        "users.binding.yaml"
    ));
    assert!(!match_binding_pattern(
        "users.binding.yaml",
        "old-users.binding.yaml"
    ));
    // No leading star means anchored at the start.
    assert!(!match_binding_pattern(
        ".binding.yaml",
        "users.binding.yaml"
    ));
}

#[test]
fn test_match_binding_pattern_iterates_unicode_code_points() {
    // One `?` consumes one character, not one UTF-8 byte...
    assert!(match_binding_pattern("?.binding.yaml", "é.binding.yaml"));
    assert!(!match_binding_pattern("??", "é"));
    // ...and not one UTF-16 code unit either: an astral character is a
    // single `char`, so exactly one `?` consumes it.
    assert!(match_binding_pattern(
        "?.binding.yaml",
        "\u{1F600}.binding.yaml"
    ));
    assert!(!match_binding_pattern(
        "??.binding.yaml",
        "\u{1F600}.binding.yaml"
    ));
}

#[test]
fn test_match_binding_pattern_is_not_exponential() {
    // The naive recursive matcher would not return here.
    let name = "a".repeat(64);
    assert!(!match_binding_pattern("*a*a*a*a*b", &name));
}

// ---- A pattern is never rejected (A25 requirement 2) ----

#[test]
fn test_odd_patterns_yield_an_empty_selection_not_an_error() {
    // Every string is a valid pattern; the loader never errors on one for
    // a syntactic reason. These asserted the inverse in a pre-release draft of 0.12.0.
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("a.binding.yaml"),
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": "x", "target": "pkg:f"}]}),
        )
        .unwrap(),
    )
    .unwrap();

    for odd in [
        "",
        "sub/*.binding.yaml",
        "**/*.binding.yaml",
        "*.binding.yaml/",
        "/",
        "a[b",
        "{x,y}",
    ] {
        let got = BindingLoader::new()
            .load_with_pattern(dir.path(), false, false, Some(odd))
            .unwrap_or_else(|e| panic!("pattern {odd:?} must not error, got {e:?}"));
        assert!(got.is_empty(), "pattern {odd:?} should select nothing");
    }
}

#[test]
fn test_backslash_is_a_literal_not_a_path_separator() {
    // A25 requirement 4 names `\` a literal, so a pattern carrying one names
    // no directory: a real `sub/` directory is not traversed and nothing is
    // selected. This half is portable.
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    fs::write(
        dir.path().join("sub").join("x.binding.yaml"),
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": "x", "target": "pkg:f"}]}),
        )
        .unwrap(),
    )
    .unwrap();

    let got = BindingLoader::new()
        .load_with_pattern(dir.path(), false, false, Some("sub\\*.binding.yaml"))
        .unwrap();
    assert!(
        got.is_empty(),
        "`\\` must not be treated as a path separator"
    );
}

// Follows from the same requirement: because `\` is a literal, a file name
// carrying one is matchable rather than the pattern being refused. Only Unix
// file systems can represent such a name — Windows rejects `\` in a file name.
#[cfg(not(windows))]
#[test]
fn test_backslash_in_a_file_name_is_matchable() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("sub\\x.binding.yaml"),
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": "x", "target": "pkg:f"}]}),
        )
        .unwrap(),
    )
    .unwrap();

    let got = BindingLoader::new()
        .load_with_pattern(dir.path(), false, false, Some("sub\\*.binding.yaml"))
        .unwrap();
    let ids: Vec<&str> = got.iter().map(|m| m.module_id.as_str()).collect();
    assert_eq!(ids, vec!["x"]);
}

#[test]
fn test_missing_path_is_reported_as_such_not_as_a_pattern_error() {
    // An odd pattern used to pre-empt the real fault; there is no pattern
    // error any more, so `PathNotFound` is what surfaces.
    let missing = Path::new("/definitely/does/not/exist/anywhere");
    let err = BindingLoader::new()
        .load_with_pattern(missing, false, false, Some("**/*.binding.yaml"))
        .unwrap_err();
    assert!(
        matches!(err, BindingLoadError::PathNotFound { .. }),
        "expected PathNotFound, got {err:?}"
    );
}

#[test]
fn test_load_with_pattern_selects_custom_pattern() {
    let dir = TempDir::new().unwrap();
    let doc = |id: &str| {
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": id, "target": "pkg:f"}]}),
        )
        .unwrap()
    };
    fs::write(dir.path().join("api-v1.cli.yaml"), doc("api.v1")).unwrap();
    fs::write(dir.path().join("web-v1.cli.yaml"), doc("web.v1")).unwrap();
    fs::write(dir.path().join("api-v1.binding.yaml"), doc("api.binding")).unwrap();

    let loader = BindingLoader::new();
    let matched = loader
        .load_with_pattern(dir.path(), false, false, Some("api-*.cli.yaml"))
        .unwrap();
    let ids: Vec<&str> = matched.iter().map(|m| m.module_id.as_str()).collect();
    assert_eq!(ids, vec!["api.v1"]);

    // `None` means the default pattern, and `load` delegates with `None`.
    let default_ids: Vec<String> = loader
        .load_with_pattern(dir.path(), false, false, None)
        .unwrap()
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    assert_eq!(default_ids, vec!["api.binding".to_string()]);
    let via_load: Vec<String> = loader
        .load(dir.path(), false, false)
        .unwrap()
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    assert_eq!(via_load, default_ids);
}

#[cfg(unix)]
#[test]
fn test_load_unreadable_real_file_still_fails_fast() {
    // The fail-soft carve-out is the file-type probe alone: a dangling
    // symlink is "not a file", not an error. A genuine read error on a
    // real, matching file keeps the existing fail-fast policy — this
    // pins that the softening did not widen.
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let unreadable = dir.path().join("locked.binding.yaml");
    fs::write(
            &unreadable,
            serde_yaml_ng::to_string(
                &json!({"spec_version": "1.0", "bindings": [{"module_id": "locked.mod", "target": "pkg:f"}]}),
            )
            .unwrap(),
        )
        .unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

    // Mode 0o000 does not stop root, and some CI images run as root.
    // Probe directly rather than guessing, so this never fails spuriously.
    let permissions_are_enforced = fs::read_to_string(&unreadable).is_err();
    let result = BindingLoader::new().load(dir.path(), false, false);

    // Restore before asserting so the TempDir can always clean up.
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o644)).unwrap();

    if !permissions_are_enforced {
        eprintln!("SKIP: file permissions are not enforced for this user");
        return;
    }
    assert!(
        matches!(result, Err(BindingLoadError::FileRead { .. })),
        "expected FileRead on an unreadable real file, got {result:?}"
    );
}

#[cfg(unix)]
#[test]
fn test_load_with_pattern_skips_dangling_symlink_in_both_branches() {
    // A dangling symlink whose NAME matches is skipped, not read. The
    // following stat that makes a symlinked file selectable returns false
    // here instead of erroring, and that failure must be swallowed as
    // "not a file" rather than escaping as `FileRead` and aborting the
    // whole load. The recursive branch is the one that bites: with
    // `follow_links(false)` walkdir yields the dangling link as an entry,
    // and a guard phrased as "not a directory" would let it through.
    let dir = TempDir::new().unwrap();
    let doc = |id: &str| {
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": id, "target": "pkg:f"}]}),
        )
        .unwrap()
    };

    fs::write(dir.path().join("a.binding.yaml"), doc("a.mod")).unwrap();
    let nested = dir.path().join("nested");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("b.binding.yaml"), doc("b.mod")).unwrap();

    // Targets intentionally never created — at the root and nested.
    std::os::unix::fs::symlink(
        dir.path().join("does-not-exist.binding.yaml"),
        dir.path().join("dangling.binding.yaml"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        nested.join("does-not-exist.binding.yaml"),
        nested.join("dangling.binding.yaml"),
    )
    .unwrap();

    let loader = BindingLoader::new();

    let flat: Vec<String> = loader
        .load(dir.path(), false, false)
        .expect("a dangling symlink must be skipped, not read")
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    assert_eq!(flat, vec!["a.mod".to_string()]);

    let recursive: Vec<String> = loader
        .load(dir.path(), false, true)
        .expect("a dangling symlink must be skipped, not read")
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    assert_eq!(
        recursive,
        vec!["a.mod".to_string(), "b.mod".to_string()],
        "sorted by path: a.binding.yaml before nested/b.binding.yaml"
    );
}

#[cfg(unix)]
#[test]
fn test_load_with_pattern_follows_file_symlinks_but_not_directory_symlinks() {
    // Test the target, not the link: a symlink to a regular file IS
    // selected, while a symlink to a directory is neither selected nor
    // descended into, and a broken symlink is skipped like any non-file.
    let dir = TempDir::new().unwrap();
    let doc = |id: &str| {
        serde_yaml_ng::to_string(
            &json!({"spec_version": "1.0", "bindings": [{"module_id": id, "target": "pkg:f"}]}),
        )
        .unwrap()
    };

    let real = dir.path().join("real.binding.yaml");
    fs::write(&real, doc("real.mod")).unwrap();
    std::os::unix::fs::symlink(&real, dir.path().join("alias.binding.yaml")).unwrap();

    let target_dir = dir.path().join("target");
    fs::create_dir(&target_dir).unwrap();
    fs::write(target_dir.join("inner.binding.yaml"), doc("inner.mod")).unwrap();
    std::os::unix::fs::symlink(&target_dir, dir.path().join("link.binding.yaml")).unwrap();

    std::os::unix::fs::symlink(
        dir.path().join("nowhere"),
        dir.path().join("broken.binding.yaml"),
    )
    .unwrap();

    let loader = BindingLoader::new();

    // Flat: the file symlink is followed; the directory symlink and the
    // broken symlink are not candidates.
    let mut flat: Vec<String> = loader
        .load(dir.path(), false, false)
        .expect("symlinks must not error")
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    flat.sort();
    assert_eq!(flat, vec!["real.mod".to_string(), "real.mod".to_string()]);

    // Recursive: the real directory is traversed normally, so the inner
    // file appears exactly once — the symlinked directory is not walked.
    let mut rec: Vec<String> = loader
        .load(dir.path(), false, true)
        .expect("symlinks must not error")
        .iter()
        .map(|m| m.module_id.clone())
        .collect();
    rec.sort();
    assert_eq!(
        rec,
        vec![
            "inner.mod".to_string(),
            "real.mod".to_string(),
            "real.mod".to_string(),
        ]
    );
}

#[test]
fn test_load_with_pattern_validates_even_when_path_is_a_file() {
    // "Ignored for single files" governs MATCHING only, never validation:
    // pattern validation is a pure precondition on the argument and runs
    // before the file/directory probe.
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("one.binding.yaml");
    fs::write(
            &file,
            serde_yaml_ng::to_string(
                &json!({"spec_version": "1.0", "bindings": [{"module_id": "one.mod", "target": "pkg:f"}]}),
            )
            .unwrap(),
        )
        .unwrap();
    assert!(file.is_file());

    // A pre-release draft of 0.12.0 validated the pattern even here, so these
    // raised. 0.12.0 as released has no validation, so "ignored for a single file" now means
    // ignored outright: the named file loads whatever the pattern says.
    for odd in ["", "**/*.yaml"] {
        let got = BindingLoader::new()
            .load_with_pattern(&file, false, false, Some(odd))
            .unwrap_or_else(|e| panic!("pattern {odd:?} must not error on a file, got {e:?}"));
        let ids: Vec<&str> = got.iter().map(|m| m.module_id.as_str()).collect();
        assert_eq!(ids, vec!["one.mod"], "pattern {odd:?} must be ignored");
    }
}

#[test]
fn test_load_with_pattern_skips_directory_named_like_a_match() {
    // A directory whose name matches the pattern is not a candidate at any
    // depth: no module, and no read-time error.
    let dir = TempDir::new().unwrap();
    let decoy = dir.path().join("decoy.binding.yaml");
    fs::create_dir(&decoy).unwrap();
    fs::write(decoy.join("inner.binding.yaml"), "not: [valid").unwrap();
    fs::write(
            dir.path().join("real.binding.yaml"),
            serde_yaml_ng::to_string(
                &json!({"spec_version": "1.0", "bindings": [{"module_id": "real.mod", "target": "pkg:f"}]}),
            )
            .unwrap(),
        )
        .unwrap();

    let flat = BindingLoader::new()
        .load_with_pattern(dir.path(), false, false, Some("*.binding.yaml"))
        .expect("a directory named like a match must be skipped, not read");
    let ids: Vec<&str> = flat.iter().map(|m| m.module_id.as_str()).collect();
    assert_eq!(ids, vec!["real.mod"]);
}

#[test]
fn test_load_with_pattern_ignored_for_single_file() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("odd-name.yaml");
    fs::write(
            &file,
            serde_yaml_ng::to_string(
                &json!({"spec_version": "1.0", "bindings": [{"module_id": "odd.one", "target": "pkg:f"}]}),
            )
            .unwrap(),
        )
        .unwrap();

    let modules = BindingLoader::new()
        .load_with_pattern(&file, false, false, Some("*.binding.yaml"))
        .unwrap();
    assert_eq!(modules.len(), 1);
    assert_eq!(modules[0].module_id, "odd.one");
}
