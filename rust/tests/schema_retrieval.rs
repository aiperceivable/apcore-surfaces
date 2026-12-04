use std::collections::HashMap;

use serde_json::json;

use crate::cli::cli::validate_against_schema;
use crate::mcp::server::types::{CallToolResult, TextContent};

#[test]
fn test_combined_schema_retrieval_policies() {
    let external = tempfile::Builder::new().suffix(".json").tempfile().unwrap();
    std::fs::write(external.path(), r#"{"type":"integer","minimum":2}"#).unwrap();
    let reference = reqwest::Url::from_file_path(external.path()).unwrap();
    let schema = json!({
        "type": "object",
        "properties": { "count": { "$ref": reference.as_str() } },
        "required": ["count"],
    });

    let valid = HashMap::from([("count".into(), json!(2))]);
    assert_eq!(validate_against_schema(&valid, &schema), Ok(()));
    let invalid = HashMap::from([("count".into(), json!(1))]);
    assert!(validate_against_schema(&invalid, &schema).is_err());

    let output = CallToolResult::new(vec![TextContent::new(r#"{"count":2}"#)], false)
        .with_structured_content(Some(&schema));
    assert!(output.is_error);
    assert!(output.structured_content.is_none());
}
