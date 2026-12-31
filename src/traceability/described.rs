//! Declared agreement of a field with the record that describes it (FR-112).

use serde::{Deserialize, Serialize};

use super::field_limits::{check_link, deserialize_steps, serialize_steps};
use super::field_rules::{
    check_entry_name, check_names, check_token, deserialize_names, serialize_names,
};
use super::{check_field, RecordLink};

/// A record that describes one field of another record links to what that field
/// links to (FR-112).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribedField {
    /// Declaration name, reported in diagnostics.
    #[serde(default)]
    pub name: String,
    /// Archetypes of the describing records.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub from: Vec<String>,
    /// Frontmatter key whose value names the described field.
    #[serde(default)]
    pub field: String,
    /// From a describing record to the record that holds the field, in one step
    /// or two.
    #[serde(
        deserialize_with = "deserialize_steps",
        serialize_with = "serialize_steps"
    )]
    pub link: Vec<RecordLink>,
    /// The verbs whose targets are compared.
    #[serde(default)]
    pub edges: Vec<String>,
    /// Archetypes of the compared targets. A target of another one is left out.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub to: Vec<String>,
    /// The `<check>` half of the `trace:<check>` severity key.
    #[serde(default)]
    pub check: String,
}

/// Shape-validate one `described_fields` entry (FR-112).
pub(super) fn check_described_field(rule: &DescribedField) -> Result<(), String> {
    let (section, entry) = ("described_fields", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    check_field(section, entry, "field", &rule.field)?;
    if !(1..=2).contains(&rule.link.len()) {
        return Err(format!(
            "traceability: described_fields entry '{entry}' has a `link` of {} steps; it must have \
             one or two",
            rule.link.len()
        ));
    }
    for step in &rule.link {
        check_link(section, entry, "link", step)?;
    }
    check_names(section, entry, "edges", &rule.edges)?;
    check_names(section, entry, "to", &rule.to)?;
    check_token(section, entry, &rule.check)
}
