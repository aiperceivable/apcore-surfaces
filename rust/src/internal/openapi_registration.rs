//! Common validation and registration for the OpenAPI adapters.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use apcore::Registry;

use crate::toolkit::{ScannedModule, WriteResult};

pub(crate) fn is_legal_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub(crate) fn project_legacy_module_id(module_id: &str) -> Option<String> {
    let candidate = module_id.to_ascii_lowercase().replace('-', "_");
    if candidate.is_empty() {
        return None;
    }
    if candidate.split('.').all(is_legal_segment) {
        Some(candidate)
    } else {
        None
    }
}

pub(crate) fn illegal_segment(module_id: &str) -> Option<&str> {
    module_id.split('.').find(|s| !is_legal_segment(s))
}

pub(crate) fn normalize(path: &Path) -> String {
    let mut out: Vec<std::ffi::OsString> = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str().to_os_string()),
        }
    }
    let mut buf = PathBuf::new();
    for part in out {
        buf.push(part);
    }
    buf.to_string_lossy().into_owned()
}

pub(crate) fn document_server_url(document: &Value) -> Option<String> {
    document
        .get("servers")?
        .as_array()?
        .first()?
        .get("url")?
        .as_str()
        .filter(|u| is_http_url(u))
        .map(String::from)
}

pub(crate) fn is_http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

pub(crate) fn missing_mixed_source_prefix(has_other_backend: bool, prefix: Option<&str>) -> bool {
    has_other_backend && prefix.is_none_or(str::is_empty)
}

pub(crate) fn registry_collisions<'a>(
    modules: &'a [ScannedModule],
    registry: &Registry,
) -> Vec<&'a str> {
    let existing: HashSet<_> = registry
        .list(None, None, Some(&["public", "hidden"]))
        .into_iter()
        .collect();
    let mut collisions: Vec<_> = modules
        .iter()
        .map(|module| module.module_id.as_str())
        .filter(|id| existing.contains(*id))
        .collect();
    collisions.sort_unstable();
    collisions.dedup();
    collisions
}

pub(crate) fn registration_failures(
    modules: &[ScannedModule],
    results: &[WriteResult],
    registry: &Registry,
) -> Vec<String> {
    let results: HashMap<_, _> = results
        .iter()
        .map(|result| (result.module_id.as_str(), result))
        .collect();
    let mut failures = Vec::new();
    for module in modules {
        let id = &module.module_id;
        let result = results.get(id.as_str());
        if result.is_some_and(|result| result.verified)
            && registry.get(id).is_ok_and(|module| module.is_some())
        {
            continue;
        }
        let detail = result
            .and_then(|result| result.verification_error.as_deref())
            .unwrap_or("module not registered");
        failures.push(format!("{id}: {detail}"));
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_incomplete_write_reports_every_failure_in_module_order() {
        let modules = ["demo.missing", "demo.unregistered", "demo.failed"].map(|id| {
            ScannedModule::new(
                id.to_string(),
                "OpenAPI operation".to_string(),
                json!({"type": "object"}),
                json!({"type": "object"}),
                Vec::new(),
                String::new(),
            )
        });
        let results = [
            WriteResult::failed("demo.failed".into(), None, "rejected".into()),
            WriteResult::new("demo.unregistered".into()),
        ];

        assert_eq!(
            registration_failures(&modules, &results, &Registry::new()),
            [
                "demo.missing: module not registered",
                "demo.unregistered: module not registered",
                "demo.failed: rejected",
            ]
        );
    }
}
