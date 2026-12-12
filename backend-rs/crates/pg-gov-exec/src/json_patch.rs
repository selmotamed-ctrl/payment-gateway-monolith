//! RFC 6902 JSON Patch application, exactly as the approval service does it.
//!
//! Port of `core-back/engine/governance/ApprovalService.ts:79-268` (`validateJsonPatch`,
//! `applyJsonPatch` and the pointer helpers). The merchant edit executor applies an approved patch
//! to a JSON-safe snapshot of the row, so the review and the applied change can never diverge.
//!
//! Deliberate shapes kept from the TypeScript:
//!
//! - `move` removes from `from` **before** it writes `path`, so a destination inside the source is
//!   evaluated against the already-shrunk document (RFC 6902 order would differ);
//! - every failure is `400 INVALID_JSON_PATCH`, except a failed `test`, which is
//!   `400 JSON_PATCH_TEST_FAILED`;
//! - a `test` compares the JSON text of the values, which is how `JSON.stringify` compares;
//! - replacing or removing the document root is refused.

#![forbid(unsafe_code)]

use serde_json::Value;

use crate::common::GovExecError;

/// One validated operation.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchOperation {
    pub op: String,
    pub path: String,
    pub value: Option<Value>,
    pub from: Option<String>,
}

fn invalid(message: impl Into<String>) -> GovExecError {
    GovExecError::invalid("INVALID_JSON_PATCH", message)
}

/// Decode a pointer segment (`~1` → `/`, `~0` → `~`).
#[must_use]
pub fn decode_pointer_segment(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}

/// `pointerSegments`: an empty path is the root.
fn pointer_segments(path: &str) -> Vec<String> {
    if path.is_empty() {
        return Vec::new();
    }
    let rest: String = path.chars().skip(1).collect();
    rest.split('/').map(decode_pointer_segment).collect()
}

/// `isJsonPointer`.
#[must_use]
pub fn is_json_pointer(path: &str) -> bool {
    path.is_empty() || path.starts_with('/')
}

/// `validateJsonPatch`: every operation needs a known `op`, a pointer `path`, a `from` for
/// `move`/`copy` and a `value` for `add`/`replace`/`test`.
pub fn validate_patch(patch: &Value) -> Result<Vec<PatchOperation>, GovExecError> {
    let Some(entries) = patch.as_array() else {
        return Err(invalid("Payload diff must be a JSON Patch operation array"));
    };
    let mut operations = Vec::with_capacity(entries.len());
    for entry in entries {
        let object = entry
            .as_object()
            .ok_or_else(|| invalid("Every JSON Patch operation must be an object"))?;
        let Some(op) = object.get("op").and_then(Value::as_str) else {
            return Err(invalid("Payload diff must be a JSON Patch operation array"));
        };
        if !matches!(op, "add" | "remove" | "replace" | "move" | "copy" | "test") {
            return Err(invalid(format!("Unsupported JSON Patch operation '{op}'")));
        }
        let path = object
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("Every JSON Patch operation requires a path"))?;
        if !is_json_pointer(path) {
            return Err(invalid(format!("Invalid JSON Pointer path '{path}'")));
        }
        let from = object.get("from").and_then(Value::as_str);
        if matches!(op, "move" | "copy") && !from.is_some_and(is_json_pointer) {
            return Err(invalid("JSON Patch source path is invalid"));
        }
        if matches!(op, "add" | "replace" | "test") && !object.contains_key("value") {
            return Err(invalid(format!("JSON Patch '{op}' requires a value")));
        }
        operations.push(PatchOperation {
            op: op.to_owned(),
            path: path.to_owned(),
            value: object.get("value").cloned(),
            from: from.map(str::to_owned),
        });
    }
    Ok(operations)
}

/// The parent container and the final key of a pointer.
fn parent_and_key<'a>(
    root: &'a mut Value,
    segments: &[String],
) -> Result<(&'a mut Value, String), GovExecError> {
    let mut current = root;
    for segment in &segments[..segments.len() - 1] {
        current = match current {
            Value::Array(items) => {
                let index: usize = segment
                    .parse()
                    .map_err(|_| invalid("JSON Patch array index is out of range"))?;
                items
                    .get_mut(index)
                    .ok_or_else(|| invalid("JSON Patch array index is out of range"))?
            }
            Value::Object(map) => map
                .get_mut(segment)
                .ok_or_else(|| invalid(format!("JSON Patch path '{segment}' does not exist")))?,
            _ => return Err(invalid("JSON Patch path traverses a non-object value")),
        };
    }
    let key = segments
        .last()
        .cloned()
        .ok_or_else(|| invalid("JSON Patch path is empty"))?;
    if !current.is_array() && !current.is_object() {
        return Err(invalid("JSON Patch parent is not an object"));
    }
    Ok((current, key))
}

fn array_index(key: &str, len: usize, allow_end: bool) -> Result<usize, GovExecError> {
    if key == "-" {
        return if allow_end {
            Ok(len)
        } else {
            Err(invalid("JSON Patch array index is out of range"))
        };
    }
    let index: usize = key
        .parse()
        .map_err(|_| invalid("JSON Patch array index is out of range"))?;
    if index > len || (!allow_end && index >= len) {
        return Err(invalid("JSON Patch array index is out of range"));
    }
    Ok(index)
}

/// `readPointer`: the value at `path`, or an error (`test`) / `None` (the permissive merchant
/// detail-log reader [`read_pointer_value`]).
pub fn read_pointer(root: &Value, path: &str) -> Result<Value, GovExecError> {
    let segments = pointer_segments(path);
    if segments.is_empty() {
        return Ok(root.clone());
    }
    let mut current = root;
    for segment in &segments {
        current = match current {
            Value::Array(items) => {
                let index = array_index(segment, items.len(), false)?;
                items
                    .get(index)
                    .ok_or_else(|| invalid("JSON Patch array index is out of range"))?
            }
            Value::Object(map) => map
                .get(segment)
                .ok_or_else(|| invalid(format!("JSON Patch path '{path}' does not exist")))?,
            _ => return Err(invalid("JSON Patch path traverses a non-object value")),
        };
    }
    Ok(current.clone())
}

/// The permissive pointer read of the merchant detail log (`readPointerValue`), `None` when the
/// path does not resolve.
#[must_use]
pub fn read_pointer_value(root: &Value, path: &str) -> Option<Value> {
    let segments = pointer_segments(path);
    let mut current = root;
    for segment in &segments {
        current = match current {
            Value::Array(items) => {
                let index: usize = segment.parse().ok()?;
                items.get(index)?
            }
            Value::Object(map) => map.get(segment)?,
            _ => return None,
        };
    }
    Some(current.clone())
}

/// `topLevelFieldOfPointer`: the first segment of a pointer, `""` for a non-pointer.
#[must_use]
pub fn top_level_field(path: &str) -> String {
    if !path.starts_with('/') {
        return String::new();
    }
    let rest: String = path.chars().skip(1).collect();
    let segment = rest.split('/').next().unwrap_or_default();
    decode_pointer_segment(segment)
}

fn write_pointer(
    root: &mut Value,
    path: &str,
    value: Value,
    replace: bool,
) -> Result<(), GovExecError> {
    let segments = pointer_segments(path);
    if segments.is_empty() {
        return Err(invalid("Replacing the document root is not supported"));
    }
    let (parent, key) = parent_and_key(root, &segments)?;
    match parent {
        Value::Array(items) => {
            let index = array_index(&key, items.len(), !replace)?;
            if replace {
                if let Some(slot) = items.get_mut(index) {
                    *slot = value;
                    Ok(())
                } else {
                    Err(invalid("JSON Patch array index is out of range"))
                }
            } else if index == items.len() {
                items.push(value);
                Ok(())
            } else {
                items.insert(index, value);
                Ok(())
            }
        }
        Value::Object(map) => {
            if replace && !map.contains_key(&key) {
                return Err(invalid(format!("JSON Patch path '{path}' does not exist")));
            }
            map.insert(key, value);
            Ok(())
        }
        _ => Err(invalid("JSON Patch parent is not an object")),
    }
}

fn remove_pointer(root: &mut Value, path: &str) -> Result<Value, GovExecError> {
    let segments = pointer_segments(path);
    if segments.is_empty() {
        return Err(invalid("Removing the document root is not supported"));
    }
    let (parent, key) = parent_and_key(root, &segments)?;
    match parent {
        Value::Array(items) => {
            let index = array_index(&key, items.len(), false)?;
            Ok(items.remove(index))
        }
        Value::Object(map) => map
            .remove(&key)
            .ok_or_else(|| invalid(format!("JSON Patch path '{path}' does not exist"))),
        _ => Err(invalid("JSON Patch parent is not an object")),
    }
}

/// `applyJsonPatch` on a deep clone of `document`.
pub fn apply_patch(document: &Value, patch: &[PatchOperation]) -> Result<Value, GovExecError> {
    let mut result = document.clone();
    for operation in patch {
        match operation.op.as_str() {
            "test" => {
                let actual = read_pointer(&result, &operation.path)?;
                let expected = operation.value.clone().unwrap_or(Value::Null);
                let actual_text = actual.to_string();
                let expected_text = expected.to_string();
                if actual_text != expected_text {
                    return Err(GovExecError::invalid(
                        "JSON_PATCH_TEST_FAILED",
                        format!("JSON Patch test failed at '{}'", operation.path),
                    ));
                }
            }
            "add" => write_pointer(
                &mut result,
                &operation.path,
                operation.value.clone().unwrap_or(Value::Null),
                false,
            )?,
            "replace" => write_pointer(
                &mut result,
                &operation.path,
                operation.value.clone().unwrap_or(Value::Null),
                true,
            )?,
            "remove" => {
                remove_pointer(&mut result, &operation.path)?;
            }
            "copy" => {
                let from = operation
                    .from
                    .as_deref()
                    .ok_or_else(|| invalid("JSON Patch copy requires a source path"))?;
                let value = read_pointer(&result, from)?;
                write_pointer(&mut result, &operation.path, value, false)?;
            }
            _ => {
                // `move`: remove first, then add at the destination (TypeScript order).
                let from = operation
                    .from
                    .as_deref()
                    .ok_or_else(|| invalid("JSON Patch move requires a source path"))?;
                let value = remove_pointer(&mut result, from)?;
                write_pointer(&mut result, &operation.path, value, false)?;
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn patch(value: Value) -> Vec<PatchOperation> {
        validate_patch(&value).expect("valid patch")
    }

    #[test]
    fn replaces_and_adds_scalars() {
        let document = json!({ "riskTier": "LOW", "contactEmail": "a@b.c" });
        let applied = apply_patch(
            &document,
            &patch(json!([
                { "op": "replace", "path": "/riskTier", "value": "HIGH" },
                { "op": "add", "path": "/displayName", "value": "Shop" }
            ])),
        )
        .expect("applied");
        assert_eq!(applied["riskTier"], "HIGH");
        assert_eq!(applied["displayName"], "Shop");
        assert_eq!(document["riskTier"], "LOW", "the input is not mutated");
    }

    #[test]
    fn inserts_into_and_removes_from_an_array() {
        let document = json!({ "tags": ["a", "c"] });
        let applied = apply_patch(
            &document,
            &patch(json!([
                { "op": "add", "path": "/tags/1", "value": "b" },
                { "op": "add", "path": "/tags/-", "value": "d" },
                { "op": "remove", "path": "/tags/0" }
            ])),
        )
        .expect("applied");
        assert_eq!(applied["tags"], json!(["b", "c", "d"]));
    }

    #[test]
    fn moves_remove_before_the_destination_is_written() {
        let document = json!({ "a": { "b": 1 }, "c": 2 });
        let applied = apply_patch(
            &document,
            &patch(json!([{ "op": "move", "from": "/a/b", "path": "/c" }])),
        )
        .expect("applied");
        assert_eq!(applied, json!({ "a": {}, "c": 1 }));
    }

    #[test]
    fn a_failed_test_uses_its_own_code() {
        let document = json!({ "status": "ACTIVE" });
        let error = apply_patch(
            &document,
            &patch(json!([{ "op": "test", "path": "/status", "value": "SUSPENDED" }])),
        )
        .expect_err("test fails");
        assert_eq!(error.code, "JSON_PATCH_TEST_FAILED");
        assert_eq!(error.status, 400);
    }

    #[test]
    fn an_unknown_operation_or_a_missing_value_is_invalid() {
        for invalid_patch in [
            json!([{ "op": "merge", "path": "/a", "value": 1 }]),
            json!([{ "op": "add", "path": "/a" }]),
            json!([{ "op": "move", "path": "/a" }]),
            json!([{ "op": "replace", "path": "a", "value": 1 }]),
            json!("not-a-patch"),
        ] {
            let error = validate_patch(&invalid_patch).expect_err("invalid");
            assert_eq!(error.code, "INVALID_JSON_PATCH", "{invalid_patch}");
        }
    }

    #[test]
    fn a_replace_of_a_missing_key_and_the_root_are_refused() {
        let document = json!({ "a": 1 });
        let error = apply_patch(
            &document,
            &patch(json!([{ "op": "replace", "path": "/b", "value": 2 }])),
        )
        .expect_err("missing key");
        assert_eq!(error.code, "INVALID_JSON_PATCH");
        let error = apply_patch(&document, &patch(json!([{ "op": "remove", "path": "" }])))
            .expect_err("root");
        assert_eq!(error.code, "INVALID_JSON_PATCH");
    }

    #[test]
    fn pointer_helpers_match_the_typescript() {
        assert_eq!(
            top_level_field("/payoutBankDetailsJson/iban"),
            "payoutBankDetailsJson"
        );
        assert_eq!(top_level_field("payoutBankDetailsJson"), "");
        assert_eq!(decode_pointer_segment("a~1b~0c"), "a/b~c");
        let document = json!({ "a": { "b": [10, 20] } });
        assert_eq!(read_pointer_value(&document, "/a/b/1"), Some(json!(20)));
        assert_eq!(read_pointer_value(&document, "/a/c"), None);
        assert_eq!(read_pointer_value(&document, "a"), None);
    }
}
