//! The bundle index the semantic mapping tests extract under: the objects,
//! enumeration and import the config-version fixtures name.

use serde_json::{json, Value};

pub fn config_bundle() -> Value {
    json!({
        "package": "agent-ix/config-service",
        "objects": [
            { "id": "FR-006", "names": ["ConfigVersion"] },
            { "id": "FR-005", "names": ["ConfigOverlay"] }
        ],
        "enumerations": [{ "id": "Status", "names": ["Status Values"] }],
        "imports": { "agent-ix/spec-artifacts-iso": ["Requirement"] }
    })
}
