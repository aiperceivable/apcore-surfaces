use super::*;
use serde_json::json;

// ---- Task 1: converter-types tests --------------------------------------

#[test]
fn test_converter_error_display_adapter() {
    let adapter_err = AdapterError::SchemaConversion("bad schema".into());
    let err = ConverterError::Adapter(adapter_err);
    assert_eq!(
        err.to_string(),
        "adapter error: schema conversion failed: bad schema"
    );
}

#[test]
fn test_converter_error_display_strict() {
    let err = ConverterError::StrictMode("cannot make nullable".into());
    assert_eq!(
        err.to_string(),
        "strict mode conversion failed: cannot make nullable"
    );
}

#[test]
fn test_converter_error_from_adapter() {
    let adapter_err = AdapterError::SchemaConversion("test".into());
    let err: ConverterError = adapter_err.into();
    assert!(matches!(err, ConverterError::Adapter(_)));
}

#[test]
fn test_openai_converter_new() {
    let _converter = OpenAIConverter::new();
    // Constructs without panic
}

#[test]
fn test_openai_converter_default() {
    let _converter = OpenAIConverter::default();
    // Default impl works without panic
}

// ---- apply_strict_mode end-to-end test ----

#[test]
fn test_apply_strict_mode_full_pipeline() {
    let schema = json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Search query",
                "x-llm-description": "The search term to look for"
            },
            "limit": {
                "type": "integer",
                "default": 10,
                "x-validation": "positive"
            },
            "config": {
                "type": "object",
                "properties": {
                    "verbose": {
                        "type": "boolean",
                        "default": false
                    }
                }
            }
        },
        "required": ["query"]
    });

    let result = OpenAIConverter::apply_strict_mode(&schema);

    // 1. x-llm-description promoted to description
    assert_eq!(
        result["properties"]["query"]["description"],
        "The search term to look for"
    );

    // 2. x-* and default stripped
    assert!(result["properties"]["query"]
        .get("x-llm-description")
        .is_none());
    assert!(result["properties"]["limit"].get("default").is_none());
    assert!(result["properties"]["limit"].get("x-validation").is_none());
    assert!(result["properties"]["config"]["properties"]["verbose"]
        .get("default")
        .is_none());

    // 3. additionalProperties: false on root object
    assert_eq!(result["additionalProperties"], false);
    // Note: config is optional so its type becomes ["object", "null"],
    // which means the strict recursion won't apply additionalProperties to it.
    // This matches the Python behavior.

    // 4. All properties required (sorted)
    assert_eq!(result["required"], json!(["config", "limit", "query"]));

    // 5. Optional properties nullable
    // query was already required -> NOT nullable
    assert_eq!(result["properties"]["query"]["type"], "string");
    // limit was optional -> nullable
    assert_eq!(
        result["properties"]["limit"]["type"],
        json!(["integer", "null"])
    );
    // config was optional -> nullable (type becomes array)
    assert_eq!(
        result["properties"]["config"]["type"],
        json!(["object", "null"])
    );
}

/// End-to-end through strict conversion: a property carrying ONLY
/// `x-llm-description` keeps that text as `description`.
#[test]
fn test_strict_mode_keeps_llm_only_description() {
    let schema = json!({
        "type": "object",
        "properties": {
            "q": {"type": "string", "x-llm-description": "the search term"}
        }
    });
    let result = OpenAIConverter::apply_strict_mode(&schema);
    assert_eq!(
        result["properties"]["q"]["description"], "the search term",
        "got: {result}"
    );
    assert!(result["properties"]["q"].get("x-llm-description").is_none());
}

// ---- Task 3: convert-descriptor tests -----------------------------------

#[test]
fn test_convert_descriptor_basic() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {
            "type": "object",
            "properties": {
                "query": {"type": "string"}
            }
        }
    });
    let result = converter
        .convert_descriptor("image.resize", &descriptor, "Resize an image", false, false)
        .unwrap();
    assert_eq!(result["type"], "function");
    assert_eq!(result["function"]["name"], "image-resize");
    assert_eq!(result["function"]["description"], "Resize an image");
    assert_eq!(result["function"]["parameters"]["type"], "object");
    assert!(result["function"].get("strict").is_none());
}

#[test]
fn test_convert_descriptor_name_normalized() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({"input_schema": {}});
    let result = converter
        .convert_descriptor("image.resize", &descriptor, "desc", false, false)
        .unwrap();
    assert_eq!(result["function"]["name"], "image-resize");
}

#[test]
fn test_convert_descriptor_schema_converted() {
    let converter = OpenAIConverter::new();
    // Empty schema should become {type: "object", properties: {}}
    let descriptor = json!({"input_schema": {}});
    let result = converter
        .convert_descriptor("ping", &descriptor, "Ping", false, false)
        .unwrap();
    assert_eq!(
        result["function"]["parameters"],
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn test_convert_descriptor_with_annotations() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {},
        "annotations": {
            "destructive": true
        }
    });
    let result = converter
        .convert_descriptor("tool.delete", &descriptor, "Delete something", true, false)
        .unwrap();
    let desc = result["function"]["description"].as_str().unwrap();
    assert!(desc.starts_with("Delete something"));
    assert!(desc.contains("WARNING"));
    assert!(desc.contains("DESTRUCTIVE"));
}

#[test]
fn test_convert_descriptor_without_annotations() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {},
        "annotations": {
            "destructive": true
        }
    });
    let result = converter
        .convert_descriptor("tool.delete", &descriptor, "Delete something", false, false)
        .unwrap();
    assert_eq!(result["function"]["description"], "Delete something");
}

#[test]
fn test_convert_descriptor_with_strict() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {
            "type": "object",
            "properties": {
                "name": {"type": "string"}
            }
        }
    });
    let result = converter
        .convert_descriptor("ping", &descriptor, "Ping", false, true)
        .unwrap();
    assert_eq!(result["function"]["strict"], true);
    // Strict mode should add additionalProperties: false
    assert_eq!(
        result["function"]["parameters"]["additionalProperties"],
        false
    );
}

#[test]
fn test_convert_descriptor_without_strict() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({"input_schema": {}});
    let result = converter
        .convert_descriptor("ping", &descriptor, "Ping", false, false)
        .unwrap();
    assert!(result["function"].get("strict").is_none());
}

#[test]
fn test_convert_descriptor_strict_transforms_schema() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "limit": {"type": "integer", "default": 10}
            },
            "required": ["query"]
        }
    });
    let result = converter
        .convert_descriptor("search", &descriptor, "Search", false, true)
        .unwrap();
    let params = &result["function"]["parameters"];
    assert_eq!(params["additionalProperties"], false);
    // All properties required (sorted)
    assert_eq!(params["required"], json!(["limit", "query"]));
    // limit was optional -> nullable
    assert_eq!(
        params["properties"]["limit"]["type"],
        json!(["integer", "null"])
    );
    // default should be stripped
    assert!(params["properties"]["limit"].get("default").is_none());
    // query was required -> stays as-is
    assert_eq!(params["properties"]["query"]["type"], "string");
}

#[test]
fn test_convert_descriptor_null_annotations_with_embed() {
    let converter = OpenAIConverter::new();
    // No annotations field at all
    let descriptor = json!({"input_schema": {}});
    let result = converter
        .convert_descriptor("ping", &descriptor, "Ping", true, false)
        .unwrap();
    // Description should be unchanged (no suffix for None annotations)
    assert_eq!(result["function"]["description"], "Ping");
}

#[test]
fn test_convert_descriptor_default_annotations_with_embed() {
    let converter = OpenAIConverter::new();
    // Default annotations (all defaults) — should produce no suffix
    let descriptor = json!({
        "input_schema": {},
        "annotations": {}
    });
    let result = converter
        .convert_descriptor("ping", &descriptor, "Ping", true, false)
        .unwrap();
    assert_eq!(result["function"]["description"], "Ping");
}

#[test]
fn test_convert_descriptor_destructive_annotation_warning() {
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "input_schema": {},
        "annotations": {
            "destructive": true
        }
    });
    let result = converter
        .convert_descriptor("tool.nuke", &descriptor, "Nuke everything", true, false)
        .unwrap();
    let desc = result["function"]["description"].as_str().unwrap();
    assert!(desc.contains("WARNING"));
    assert!(desc.contains("DESTRUCTIVE"));
}

// ---- Task 4: convert-registry tests -------------------------------------

#[test]
fn test_convert_registry_empty() {
    let converter = OpenAIConverter::new();
    let registry = json!({});
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert!(result.is_empty());
}

#[test]
fn test_convert_registry_null() {
    let converter = OpenAIConverter::new();
    let registry = Value::Null;
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert!(result.is_empty());
}

#[test]
fn test_convert_registry_single_module() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize an image",
            "input_schema": {
                "type": "object",
                "properties": {
                    "width": {"type": "integer"}
                }
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["type"], "function");
    assert_eq!(result[0]["function"]["name"], "image-resize");
    assert_eq!(result[0]["function"]["description"], "Resize an image");
}

#[test]
fn test_convert_registry_multiple_modules() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize",
            "input_schema": {}
        },
        "image.crop": {
            "description": "Crop",
            "input_schema": {}
        },
        "text.summarize": {
            "description": "Summarize",
            "input_schema": {}
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 3);
}

#[test]
fn test_convert_registry_with_tags_filter() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize",
            "input_schema": {},
            "tags": ["image", "transform"]
        },
        "image.crop": {
            "description": "Crop",
            "input_schema": {},
            "tags": ["image"]
        },
        "text.summarize": {
            "description": "Summarize",
            "input_schema": {},
            "tags": ["text"]
        }
    });
    // Filter by "image" tag — should include resize and crop
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["image"]), None)
        .unwrap();
    assert_eq!(result.len(), 2);

    // Filter by both "image" and "transform" — should only include resize
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["image", "transform"]), None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["name"], "image-resize");
}

#[test]
fn test_convert_registry_with_prefix_filter() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize",
            "input_schema": {}
        },
        "image.crop": {
            "description": "Crop",
            "input_schema": {}
        },
        "text.summarize": {
            "description": "Summarize",
            "input_schema": {}
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, Some("image"))
        .unwrap();
    assert_eq!(result.len(), 2);
    // All names should start with "image-"
    for tool in &result {
        assert!(tool["function"]["name"]
            .as_str()
            .unwrap()
            .starts_with("image-"));
    }
}

#[test]
fn test_convert_registry_passes_embed_annotations() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "tool.delete": {
            "description": "Delete data",
            "input_schema": {},
            "annotations": {
                "destructive": true
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, true, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    let desc = result[0]["function"]["description"].as_str().unwrap();
    assert!(desc.contains("DESTRUCTIVE"));
}

#[test]
fn test_convert_registry_passes_strict() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "ping": {
            "description": "Ping",
            "input_schema": {
                "type": "object",
                "properties": {
                    "target": {"type": "string"}
                }
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, true, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["strict"], true);
    assert_eq!(
        result[0]["function"]["parameters"]["additionalProperties"],
        false
    );
}

#[test]
fn test_convert_registry_no_tags_excludes_when_filter_active() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "ping": {
            "description": "Ping",
            "input_schema": {}
            // No tags field
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["needed"]), None)
        .unwrap();
    assert!(result.is_empty());
}

#[test]
fn test_convert_registry_combined_tags_and_prefix() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize",
            "input_schema": {},
            "tags": ["transform"]
        },
        "image.crop": {
            "description": "Crop",
            "input_schema": {},
            "tags": ["transform"]
        },
        "text.summarize": {
            "description": "Summarize",
            "input_schema": {},
            "tags": ["transform"]
        }
    });
    // Both prefix "image" and tag "transform"
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["transform"]), Some("image"))
        .unwrap();
    assert_eq!(result.len(), 2);
}

// ---- Task 5: integration tests ------------------------------------------

#[test]
fn test_e2e_simple_module() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "math.add": {
            "description": "Add two numbers",
            "input_schema": {
                "type": "object",
                "properties": {
                    "a": {"type": "number"},
                    "b": {"type": "number"}
                },
                "required": ["a", "b"]
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);

    let tool = &result[0];
    assert_eq!(tool["type"], "function");
    assert_eq!(tool["function"]["name"], "math-add");
    assert_eq!(tool["function"]["description"], "Add two numbers");
    assert_eq!(tool["function"]["parameters"]["type"], "object");
    assert_eq!(
        tool["function"]["parameters"]["properties"]["a"],
        json!({"type": "number"})
    );
    assert_eq!(
        tool["function"]["parameters"]["properties"]["b"],
        json!({"type": "number"})
    );
    assert_eq!(
        tool["function"]["parameters"]["required"],
        json!(["a", "b"])
    );
    // No strict key when strict=false
    assert!(tool["function"].get("strict").is_none());
}

#[test]
fn test_e2e_strict_mode_full() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "search.query": {
            "description": "Run a search",
            "input_schema": {
                "type": "object",
                "properties": {
                    "q": {
                        "type": "string",
                        "description": "Original desc",
                        "x-llm-description": "The search query to execute"
                    },
                    "limit": {
                        "type": "integer",
                        "default": 10,
                        "x-custom": "validation-hint"
                    }
                },
                "required": ["q"]
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, true, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);

    let tool = &result[0];
    let func = &tool["function"];
    let params = &func["parameters"];

    // function.strict: true
    assert_eq!(func["strict"], true);

    // x-llm-description promoted to description
    assert_eq!(
        params["properties"]["q"]["description"],
        "The search query to execute"
    );
    // x-llm-description itself stripped
    assert!(params["properties"]["q"].get("x-llm-description").is_none());
    // x-custom stripped
    assert!(params["properties"]["limit"].get("x-custom").is_none());
    // default stripped
    assert!(params["properties"]["limit"].get("default").is_none());

    // additionalProperties: false
    assert_eq!(params["additionalProperties"], false);

    // All properties in required (sorted)
    assert_eq!(params["required"], json!(["limit", "q"]));

    // q was required -> NOT nullable
    assert_eq!(params["properties"]["q"]["type"], "string");
    // limit was optional -> nullable
    assert_eq!(
        params["properties"]["limit"]["type"],
        json!(["integer", "null"])
    );
}

#[test]
fn test_e2e_annotations_embedded() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "fs.delete": {
            "description": "Delete a file",
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string"}
                },
                "required": ["path"]
            },
            "annotations": {
                "destructive": true
            }
        }
    });
    let result = converter
        .convert_registry_json(&registry, true, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);

    let desc = result[0]["function"]["description"].as_str().unwrap();
    assert!(desc.starts_with("Delete a file"));
    assert!(desc.contains("WARNING"));
    assert!(desc.contains("DESTRUCTIVE"));
}

#[test]
fn test_e2e_multiple_modules_filtered() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize an image",
            "input_schema": {"type": "object", "properties": {"w": {"type": "integer"}}},
            "tags": ["image", "transform"]
        },
        "image.blur": {
            "description": "Blur an image",
            "input_schema": {"type": "object", "properties": {"r": {"type": "number"}}},
            "tags": ["image", "filter"]
        },
        "text.upper": {
            "description": "Uppercase text",
            "input_schema": {"type": "object", "properties": {"s": {"type": "string"}}},
            "tags": ["text"]
        }
    });

    // Filter by "image" tag -> 2 tools
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["image"]), None)
        .unwrap();
    assert_eq!(result.len(), 2);
    let names: Vec<&str> = result
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"image-blur"));
    assert!(names.contains(&"image-resize"));
    assert!(!names.contains(&"text-upper"));

    // Filter by "image" + "transform" -> only resize
    let result = converter
        .convert_registry_json(&registry, false, false, Some(&["image", "transform"]), None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["name"], "image-resize");
}

#[test]
fn test_e2e_prefix_filter() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "image.resize": {
            "description": "Resize",
            "input_schema": {}
        },
        "image.crop": {
            "description": "Crop",
            "input_schema": {}
        },
        "audio.play": {
            "description": "Play",
            "input_schema": {}
        }
    });

    let result = converter
        .convert_registry_json(&registry, false, false, None, Some("image"))
        .unwrap();
    assert_eq!(result.len(), 2);
    for tool in &result {
        let name = tool["function"]["name"].as_str().unwrap();
        assert!(
            name.starts_with("image-"),
            "Expected image- prefix, got {}",
            name
        );
    }

    let result = converter
        .convert_registry_json(&registry, false, false, None, Some("audio"))
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["name"], "audio-play");
}

#[test]
fn test_e2e_roundtrip_name_normalization() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "deep.nested.module.name": {
            "description": "A deeply nested module",
            "input_schema": {}
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);

    let tool_name = result[0]["function"]["name"].as_str().unwrap();
    assert_eq!(tool_name, "deep-nested-module-name");

    // Roundtrip: denormalize should recover the original dot-separated ID
    let recovered = ModuleIDNormalizer::denormalize(tool_name);
    assert_eq!(recovered, "deep.nested.module.name");
}

#[test]
fn test_e2e_empty_schema() {
    let converter = OpenAIConverter::new();
    let registry = json!({
        "ping": {
            "description": "Health check",
            "input_schema": {}
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(
        result[0]["function"]["parameters"],
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn test_e2e_no_input_schema_field() {
    // Module descriptor with no input_schema key at all
    let converter = OpenAIConverter::new();
    let registry = json!({
        "noop": {
            "description": "Does nothing"
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(
        result[0]["function"]["parameters"],
        json!({"type": "object", "properties": {}})
    );
}

#[test]
fn test_e2e_empty_description() {
    // Module with empty description string
    let converter = OpenAIConverter::new();
    let registry = json!({
        "mystery": {
            "description": "",
            "input_schema": {}
        }
    });
    let result = converter
        .convert_registry_json(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["description"], "");
}

// ---- Issue D11-024: convert_registry with live Registry ----------

#[test]
fn test_convert_registry_empty_registry() {
    // [D11-024] convert_registry must work with live apcore Registry.
    use apcore::registry::registry::Registry;
    use std::sync::Arc;

    let registry = Arc::new(Registry::default());
    let converter = OpenAIConverter::new();
    let result = converter
        .convert_registry(&registry, false, false, None, None)
        .unwrap();
    assert!(
        result.is_empty(),
        "empty registry must produce empty tools list"
    );
}

#[test]
fn test_convert_registry_with_module() {
    // [D11-024] convert_registry enumerates live Registry and produces tools.
    use apcore::context::Context;
    use apcore::errors::ModuleError;
    use apcore::module::Module;
    use apcore::registry::{registry::Registry, ModuleDescriptor};
    use std::sync::Arc;

    #[derive(Debug)]
    struct Noop;
    #[async_trait::async_trait]
    impl Module for Noop {
        fn input_schema(&self) -> serde_json::Value {
            json!({"type":"object","properties":{}})
        }
        fn output_schema(&self) -> serde_json::Value {
            json!({"type":"object"})
        }
        fn description(&self) -> &str {
            "no-op"
        }
        async fn execute(
            &self,
            _: serde_json::Value,
            _: &Context<serde_json::Value>,
        ) -> Result<serde_json::Value, ModuleError> {
            Ok(json!({}))
        }
    }

    let registry = Arc::new(Registry::default());
    let descriptor = ModuleDescriptor {
        module_id: "math.add".to_string(),
        name: None,
        description: "Add two numbers".to_string(),
        documentation: None,
        input_schema: json!({"type":"object","properties":{"a":{"type":"number"},"b":{"type":"number"}},"required":["a","b"]}),
        output_schema: json!({"type":"object"}),
        version: "1.0.0".to_string(),
        tags: vec![],
        annotations: None,
        examples: vec![],
        metadata: std::collections::HashMap::new(),
        display: None,
        sunset_date: None,
        dependencies: vec![],
        enabled: true,
    };
    registry
        .register("math.add", Box::new(Noop), descriptor)
        .unwrap();

    let converter = OpenAIConverter::new();
    let result = converter
        .convert_registry(&registry, false, false, None, None)
        .unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["function"]["name"], "math-add");
    assert_eq!(result[0]["function"]["description"], "Add two numbers");
}

// ---- Issue D11-019 partial: arguments format is JSON not debug repr -----

#[test]
fn test_approval_arguments_format_is_json() {
    // [D11-019] Confirming test: serde_json::Value::to_string produces JSON
    // format ({"key":"val"}), not Rust debug repr ({key: "val"}).
    // This test documents the correct behavior in the converter layer.
    let args = json!({"key": "val"});
    let formatted = args.to_string();
    assert!(
        formatted.contains("\"key\""),
        "arguments must be JSON-formatted: {formatted}"
    );
    assert!(
        formatted.contains("\"val\""),
        "arguments must be JSON-formatted: {formatted}"
    );
    assert!(
        !formatted.contains("key: "),
        "must NOT be Rust debug repr: {formatted}"
    );
}

// ---- rich_description (apcore-toolkit 0.6+ format_module integration) ---

#[test]
fn json_entry_to_scanned_module_copies_overlapping_fields() {
    // The JSON-entry adapter is the primitive that lets the
    // duck-typed `convert_registry` JSON path drive
    // `format_module(Markdown)`. Every field copied must round-trip.
    let entry = json!({
        "description": "Resize an image",
        "input_schema": {
            "type": "object",
            "properties": {"width": {"type": "integer"}},
            "required": ["width"]
        },
        "output_schema": {"type": "object"},
        "tags": ["image", "transform"],
        "version": "2.0.0",
        "annotations": {"idempotent": true},
        "documentation": "Long-form docs",
        "examples": [],
        "metadata": {"http_method": "POST"}
    });
    let scanned = json_entry_to_scanned_module("image.resize", &entry);
    assert_eq!(scanned.module_id, "image.resize");
    assert_eq!(scanned.description, "Resize an image");
    assert_eq!(scanned.tags, vec!["image", "transform"]);
    assert_eq!(scanned.version, "2.0.0");
    assert_eq!(scanned.documentation.as_deref(), Some("Long-form docs"));
    assert_eq!(
        scanned.metadata.get("http_method").and_then(|v| v.as_str()),
        Some("POST")
    );
}

#[test]
fn json_entry_to_scanned_module_uses_defaults_for_missing_fields() {
    // Sparse entry — toolkit's markdown render handles empty
    // sections gracefully; the adapter just needs to not blow up.
    let entry = json!({
        "description": "Minimal",
        "input_schema": {"type": "object"}
    });
    let scanned = json_entry_to_scanned_module("min.module", &entry);
    assert_eq!(scanned.version, "1.0.0");
    assert!(scanned.tags.is_empty());
    assert!(scanned.examples.is_empty());
    assert!(scanned.documentation.is_none());
}

#[test]
fn convert_descriptor_with_options_rich_description_renders_markdown() {
    // The JSON-path convert_descriptor with rich_description=true
    // must replace the supplied plain description with toolkit
    // Markdown — same byte-equivalent rendering the
    // ModuleDescriptor path produces.
    let converter = OpenAIConverter::new();
    let descriptor = json!({
        "description": "Resize an image",
        "input_schema": {
            "type": "object",
            "properties": {"width": {"type": "integer"}},
            "required": ["width"]
        },
        "tags": ["image"]
    });
    let tool = converter
        .convert_descriptor_with_options(
            "image.resize",
            &descriptor,
            "Resize an image",
            ConvertOptions::default().with_rich_description(true),
        )
        .expect("convert with rich_description");
    let desc = tool
        .get("function")
        .and_then(|f| f.get("description"))
        .and_then(|d| d.as_str())
        .unwrap_or("");
    assert!(
        desc.starts_with("# "),
        "rich description must be Markdown (start with '# '); got: {desc}"
    );
    assert!(
        desc.contains("## Parameters"),
        "Markdown must include the Parameters section; got: {desc}"
    );
    assert!(
        desc.contains("Resize an image"),
        "Markdown must embed the original description; got: {desc}"
    );
}

#[test]
fn convert_registry_json_with_options_rich_description_propagates_to_every_tool() {
    // rich_description on the JSON-path convert_registry must
    // render Markdown for every emitted tool — proving
    // json_entry_to_scanned_module sees per-entry data.
    let converter = OpenAIConverter::new();
    let registry = json!({
        "demo.one": {
            "description": "First demo",
            "input_schema": {"type": "object"},
            "tags": []
        },
        "demo.two": {
            "description": "Second demo",
            "input_schema": {"type": "object"},
            "tags": []
        }
    });
    let tools = converter
        .convert_registry_json_with_options(
            &registry,
            ConvertOptions::default().with_rich_description(true),
            None,
            None,
        )
        .expect("convert_registry with rich_description");
    assert_eq!(tools.len(), 2);
    for tool in &tools {
        let desc = tool
            .get("function")
            .and_then(|f| f.get("description"))
            .and_then(|d| d.as_str())
            .unwrap_or("");
        assert!(
            desc.starts_with("# "),
            "every tool must have Markdown description; got: {desc}"
        );
    }
}

#[test]
fn convert_registry_with_options_rich_description_uses_real_descriptor() {
    // The apcore-Registry path can lean on `markdown::render_module_markdown`
    // because it has the real `ModuleDescriptor` (incl. documentation,
    // examples, display overlay) — strictly richer than the JSON path.
    use apcore::context::Context;
    use apcore::module::{Module, ModuleAnnotations};
    use apcore::registry::registry::Registry;
    use apcore::registry::ModuleDescriptor;
    use async_trait::async_trait;
    use std::sync::Arc;

    #[derive(Debug)]
    struct DemoModule;

    #[async_trait]
    impl Module for DemoModule {
        fn input_schema(&self) -> Value {
            json!({"type": "object"})
        }
        fn output_schema(&self) -> Value {
            json!({"type": "object"})
        }
        fn description(&self) -> &str {
            "Resize an image"
        }
        async fn execute(
            &self,
            _inputs: Value,
            _ctx: &Context<Value>,
        ) -> Result<Value, apcore::errors::ModuleError> {
            Ok(json!({}))
        }
    }

    let registry = Arc::new(Registry::default());
    let descriptor = ModuleDescriptor {
        module_id: "image.resize".to_string(),
        name: None,
        description: "Resize an image".to_string(),
        documentation: Some("Long-form docs".to_string()),
        input_schema: json!({"type": "object"}),
        output_schema: json!({"type": "object"}),
        version: "1.0.0".to_string(),
        tags: vec!["image".to_string()],
        annotations: Some(ModuleAnnotations::default()),
        examples: vec![],
        metadata: HashMap::new(),
        display: None,
        sunset_date: None,
        dependencies: vec![],
        enabled: true,
    };
    registry
        .register("image.resize", Box::new(DemoModule), descriptor)
        .expect("register");

    let converter = OpenAIConverter::new();
    let tools = converter
        .convert_registry_with_options(
            &registry,
            ConvertOptions::default().with_rich_description(true),
            None,
            None,
        )
        .expect("convert");
    assert_eq!(tools.len(), 1);
    let desc = tools[0]
        .get("function")
        .and_then(|f| f.get("description"))
        .and_then(|d| d.as_str())
        .unwrap_or("");
    assert!(desc.starts_with("# "), "apcore path must render Markdown");
    assert!(desc.contains("Resize an image"));
}
