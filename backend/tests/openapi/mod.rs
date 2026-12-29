//! Checks answers against openapi.yaml.

use serde_json::{Value, json};
use std::sync::LazyLock;

static SPEC: LazyLock<Value> = LazyLock::new(|| {
    let mut spec: Value = serde_saphyr::from_str(include_str!("../../../openapi.yaml")).unwrap();
    for schema in spec["components"]["schemas"].as_object_mut().unwrap().values_mut() {
        // The specification stays open for additions, but here a field that it
        // does not mention means that somebody forgot to add it.
        if schema["type"] == "object" {
            schema["additionalProperties"] = false.into();
        }
    }
    spec
});

/// Every method and path in the specification.
pub fn operations() -> impl Iterator<Item = (&'static str, &'static str)> {
    let paths = SPEC["paths"].as_object().unwrap();
    paths
        .iter()
        .flat_map(|(path, item)| item.as_object().unwrap().keys().map(|method| (method.as_str(), path.as_str())))
}

fn resolve(value: &'static Value) -> &'static Value {
    match value["$ref"].as_str() {
        Some(target) => SPEC.pointer(target.trim_start_matches('#')).unwrap(),
        None => value,
    }
}

pub fn check(method: &str, uri: &str, status: u16, content_type: Option<&str>, body: &Value) {
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let path = path.strip_prefix("/api").unwrap();
    let Some(operation) = SPEC["paths"].get(path).and_then(|item| item.get(method)) else {
        assert_eq!(status, 404, "{method} {path} is not in the specification");
        return;
    };

    let parameters: Vec<_> = operation["parameters"].as_array().into_iter().flatten().map(resolve).collect();
    let sent: Vec<_> =
        query.split('&').filter_map(|pair| pair.split('=').next()).filter(|name| !name.is_empty()).collect();
    for name in &sent {
        assert!(parameters.iter().any(|p| p["name"] == *name), "{uri}: parameter {name} is not in the specification");
    }
    let missing = parameters.iter().any(|p| p["required"] == true && !sent.iter().any(|name| p["name"] == *name));
    assert!(!missing || status == 400, "{uri}: works without a required parameter");

    let response = operation["responses"].get(status.to_string());
    let response = resolve(response.unwrap_or_else(|| panic!("{uri}: status {status} is not in the specification")));
    let Some(content) = response.get("content") else {
        assert_eq!(content_type, None, "{uri}: the specification has no content");
        return;
    };
    let media = content_type.and_then(|t| content.get(t));
    let media = media.unwrap_or_else(|| panic!("{uri}: type {content_type:?} is not in the specification"));
    if let Some(schema) = media.get("schema") {
        let schema = json!({ "allOf": [schema], "components": SPEC["components"] });
        let errors: Vec<_> = jsonschema::validator_for(&schema)
            .unwrap()
            .iter_errors(body)
            .map(|e| format!("{} at {}", e, e.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{uri}: {errors:#?}\n{body:#}");
    }
}
