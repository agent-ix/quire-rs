//! Declared rules over names a table lists (FR-110, FR-111).
//!
//! * [`RowNames`] — a cell or a section of a document names a row of a table
//!   in the same document.
//! * [`SingleOwner`] — a value listed by the records one document links to is
//!   listed by the records of no other.
//!
//! Every archetype, section, column and verb comes from the module.

use serde::{Deserialize, Serialize};

use super::field_limits::{check_item_table, check_link};
use super::field_rules::{
    check_entry_name, check_names, check_token, deserialize_names, serialize_names,
};
use super::{check_field, check_sections, ItemTable, RecordLink, SectionNames};

/// A place in a document that names a row (FR-110).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamePlace {
    /// Heading or headings the place sits under.
    pub section: SectionNames,
    /// Column of a table under the section whose cells each hold one name;
    /// without one the text of the section is the name.
    #[serde(
        default,
        deserialize_with = "deserialize_column",
        skip_serializing_if = "Option::is_none"
    )]
    pub item_column: Option<String>,
}

/// A column that is present must be named: read as absent, `null` would make the
/// text of the section the name.
fn deserialize_column<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match Option::deserialize(d)? {
        Some(column) => Ok(Some(column)),
        None => Err(serde::de::Error::custom(
            "`item_column` must be a column name, not null",
        )),
    }
}

/// Names that must be rows of a table in the same document (FR-110).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowNames {
    /// Declaration name, reported in diagnostics.
    #[serde(default)]
    pub name: String,
    /// Archetypes whose documents are checked.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub from: Vec<String>,
    /// The table whose rows are named, and the column holding their names.
    pub rows: ItemTable,
    /// The places that name one of those rows.
    #[serde(default)]
    pub named_in: Vec<NamePlace>,
    /// The `<check>` half of the `trace:<check>` severity key.
    #[serde(default)]
    pub check: String,
}

/// A value that the linked records of one document only may list (FR-111).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SingleOwner {
    /// Declaration name, reported in diagnostics.
    #[serde(default)]
    pub name: String,
    /// Archetypes of the owners.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub from: Vec<String>,
    /// From an owner to the records that list its values.
    pub link: RecordLink,
    /// The table of a linked record that lists the values.
    pub lists: ItemTable,
    /// The `<check>` half of the `trace:<check>` severity key.
    #[serde(default)]
    pub check: String,
}

/// Shape-validate one `row_names` entry (FR-110).
pub(super) fn check_row_names(rule: &RowNames) -> Result<(), String> {
    let (section, entry) = ("row_names", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    check_item_table(section, entry, &rule.rows)?;
    if rule.named_in.is_empty() {
        return Err(format!(
            "traceability: row_names entry '{entry}' has an empty `named_in`, so it checks nothing"
        ));
    }
    for place in &rule.named_in {
        check_sections(section, entry, &place.section)?;
        if let Some(column) = &place.item_column {
            check_field(section, entry, "item_column", column)?;
        }
        check_place(entry, &rule.rows, place)?;
    }
    check_token(section, entry, &rule.check)
}

/// Refuse a place that `rows` itself is: its names could never be unknown, or
/// its text never one name.
fn check_place(entry: &str, rows: &ItemTable, place: &NamePlace) -> Result<(), String> {
    let heading = place.section.names().join("' or '");
    let Some(column) = &place.item_column else {
        let is_table = |heading| place.section.covers(heading);
        return if rows.section.matchers.iter().any(is_table) {
            Err(format!(
                "traceability: row_names entry '{entry}' has a `named_in` place '{heading}' \
                 without `item_column` whose section holds the `rows` table, so its text is \
                 never one name"
            ))
        } else {
            Ok(())
        };
    };
    let same_column = column.trim().eq_ignore_ascii_case(rows.item_column.trim());
    if same_column
        && place
            .section
            .matchers
            .iter()
            .all(|m| rows.section.covers(m))
    {
        return Err(format!(
            "traceability: row_names entry '{entry}' has a `named_in` place '{heading}' whose \
             `{column}` cells are the `rows` themselves, so every name in it is known"
        ));
    }
    Ok(())
}

/// Shape-validate one `single_owner` entry (FR-111).
pub(super) fn check_single_owner(rule: &SingleOwner) -> Result<(), String> {
    let (section, entry) = ("single_owner", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    check_link(section, entry, "link", &rule.link)?;
    check_item_table(section, entry, &rule.lists)?;
    check_token(section, entry, &rule.check)
}
