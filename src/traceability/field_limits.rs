//! Declared field limits, row orders and link agreements (FR-107, FR-108, FR-109).
//!
//! * [`FieldLimit`] — an amount or a time a record states is held to a limit
//!   on the same record or on one it links to.
//! * [`RowOrder`] — the order a table states is held to the links between the
//!   records it lists.
//! * [`LinkAgreement`] — the records a record links to concern the record it
//!   concerns itself.
//!
//! Every archetype, field, section, column and verb comes from the module.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::field_rules::{
    check_entry_name, check_names, check_token, deserialize_names, serialize_names, HopDirection,
};
use super::{check_field, check_sections, SectionNames, WhereSelector};

/// One hop from a record to the records it links to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordLink {
    /// Accepted edge verbs.
    #[serde(default)]
    pub edges: Vec<String>,
    /// Which way the hop is read from the starting record.
    pub direction: HopDirection,
    /// Archetypes of the records reached.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub to: Vec<String>,
}

/// A frontmatter field: a top-level key, or one member of a mapping written
/// `key.member`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FieldPath {
    key: String,
    member: Option<String>,
}

impl FieldPath {
    /// The top-level frontmatter key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The member of the mapping under [`Self::key`], when one is named.
    #[must_use]
    pub fn member(&self) -> Option<&str> {
        self.member.as_deref()
    }
}

impl TryFrom<String> for FieldPath {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let parts: Vec<&str> = text.split('.').collect();
        match parts.as_slice() {
            _ if parts.iter().any(|part| part.trim().is_empty()) => Err(format!(
                "field '{text}' has a blank part; it must be `key` or `key.member`"
            )),
            [key] => Ok(Self {
                key: (*key).to_string(),
                member: None,
            }),
            [key, member] => Ok(Self {
                key: (*key).to_string(),
                member: Some((*member).to_string()),
            }),
            _ => Err(format!(
                "field '{text}' has more than two parts; it must be `key` or `key.member`"
            )),
        }
    }
}

impl From<FieldPath> for String {
    fn from(path: FieldPath) -> Self {
        path.to_string()
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.member {
            Some(member) => write!(f, "{}.{member}", self.key),
            None => f.write_str(&self.key),
        }
    }
}

/// What an amount added to a time counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DurationUnit {
    /// 60 seconds.
    Minutes,
    /// 3,600 seconds.
    Hours,
    /// 86,400 seconds.
    Days,
}

impl DurationUnit {
    /// The unit's length in seconds.
    pub(crate) fn seconds(self) -> u64 {
        match self {
            Self::Minutes => 60,
            Self::Hours => 3_600,
            Self::Days => 86_400,
        }
    }
}

impl fmt::Display for DurationUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Minutes => "minutes",
            Self::Hours => "hours",
            Self::Days => "days",
        })
    }
}

/// An amount added to a [`Limit::Time`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedAmount {
    /// The field of the limiting record holding the amount.
    pub field: FieldPath,
    /// What the amount counts.
    pub unit: DurationUnit,
}

/// What a [`FieldLimit`] holds its field to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawLimit", into = "RawLimit")]
pub enum Limit {
    /// An amount on the limiting record.
    Amount(FieldPath),
    /// A time on the checked record, plus an amount on the limiting record.
    Time {
        /// The field of the checked record holding the time.
        base: FieldPath,
        /// The amount added to it.
        plus: Option<AddedAmount>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    amount: Option<FieldPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time: Option<FieldPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plus: Option<FieldPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unit: Option<DurationUnit>,
}

impl TryFrom<RawLimit> for Limit {
    type Error = String;

    fn try_from(raw: RawLimit) -> Result<Self, String> {
        match raw {
            RawLimit {
                amount: Some(field),
                time: None,
                plus: None,
                unit: None,
            } => Ok(Self::Amount(field)),
            RawLimit {
                amount: None,
                time: Some(base),
                plus: None,
                unit: None,
            } => Ok(Self::Time { base, plus: None }),
            RawLimit {
                amount: None,
                time: Some(base),
                plus: Some(field),
                unit: Some(unit),
            } => Ok(Self::Time {
                base,
                plus: Some(AddedAmount { field, unit }),
            }),
            _ => Err(
                "`at_most` must be `amount`, or `time`, or `time` with `plus` and `unit`"
                    .to_string(),
            ),
        }
    }
}

impl From<Limit> for RawLimit {
    fn from(limit: Limit) -> Self {
        let (amount, time, plus) = match limit {
            Limit::Amount(field) => (Some(field), None, None),
            Limit::Time { base, plus } => (None, Some(base), plus),
        };
        let (plus, unit) = plus.map_or((None, None), |added| (Some(added.field), Some(added.unit)));
        Self {
            amount,
            time,
            plus,
            unit,
        }
    }
}

/// A stated amount or time held to a limit (FR-107).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldLimit {
    /// Declaration name, reported in diagnostics.
    pub name: String,
    /// Archetypes whose documents are checked.
    pub from: Vec<String>,
    /// Optional FR-058 `where` selector narrowing the checked documents.
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub selector: Option<WhereSelector>,
    /// The field held to the limit.
    pub field: FieldPath,
    /// The hop to the limiting record; without one it is the checked record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<RecordLink>,
    /// The limit, inclusive.
    pub at_most: Limit,
    /// The `<check>` half of the `trace:<check>` severity key.
    pub check: String,
}

/// The authored shape: `where` stays raw so its rejection names the entry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFieldLimit {
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "deserialize_names")]
    from: Vec<String>,
    /// `where: null` stays `Some(Null)` so it is rejected, not read as absent.
    #[serde(
        default,
        rename = "where",
        deserialize_with = "super::deserialize_present"
    )]
    selector: Option<serde_json::Value>,
    field: FieldPath,
    /// `link: null` is rejected: read as absent it would move the limit onto
    /// the checked record.
    #[serde(default, deserialize_with = "deserialize_stated")]
    link: Option<RecordLink>,
    at_most: Limit,
    #[serde(default)]
    check: String,
}

/// A key that is present must hold a value: `null` is not absence.
fn deserialize_stated<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

impl<'de> Deserialize<'de> for FieldLimit {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = RawFieldLimit::deserialize(d)?;
        let selector = raw
            .selector
            .as_ref()
            .map(|value| WhereSelector::parse("field_limits", &raw.name, value))
            .transpose()
            .map_err(serde::de::Error::custom)?;
        Ok(Self {
            name: raw.name,
            from: raw.from,
            selector,
            field: raw.field,
            link: raw.link,
            at_most: raw.at_most,
            check: raw.check,
        })
    }
}

/// A table's stated order held to the links between the records it lists
/// (FR-108).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowOrder {
    /// Declaration name, reported in diagnostics.
    #[serde(default)]
    pub name: String,
    /// Archetypes whose documents hold the table.
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    pub from: Vec<String>,
    /// Heading or headings the table sits under.
    pub section: SectionNames,
    /// Column holding the order number.
    #[serde(default)]
    pub order_column: String,
    /// Column naming the listed record.
    #[serde(default)]
    pub item_column: String,
    /// From a listed record to each record that must come before it.
    pub after: RecordLink,
    /// The `<check>` half of the `trace:<check>` severity key.
    #[serde(default)]
    pub check: String,
}

/// A table whose rows name records (FR-109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemTable {
    /// Heading or headings the table sits under.
    pub section: SectionNames,
    /// Column naming the listed record.
    #[serde(default)]
    pub item_column: String,
}

/// How a linked record states what it concerns (FR-109).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Concerns {
    /// Through its own links.
    Reaches(RecordLink),
    /// As the rows of a table.
    Lists(ItemTable),
}

/// Linked records that must concern the record's own subject (FR-109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawLinkAgreement", into = "RawLinkAgreement")]
pub struct LinkAgreement {
    /// Declaration name, reported in diagnostics.
    pub name: String,
    /// Archetypes whose documents are checked.
    pub from: Vec<String>,
    /// Optional FR-058 `where` selector narrowing the checked documents.
    pub selector: Option<WhereSelector>,
    /// From the checked record to the one record it concerns.
    pub subject: RecordLink,
    /// From the checked record to the records that must concern it too.
    pub link: RecordLink,
    /// What each linked record concerns.
    pub concerns: Concerns,
    /// The `<check>` half of the `trace:<check>` severity key.
    pub check: String,
}

/// The authored shape: `where` stays raw so its rejection names the entry.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLinkAgreement {
    #[serde(default)]
    name: String,
    #[serde(
        default,
        deserialize_with = "deserialize_names",
        serialize_with = "serialize_names"
    )]
    from: Vec<String>,
    /// `where: null` stays `Some(Null)` so it is rejected, not read as absent.
    #[serde(
        default,
        rename = "where",
        deserialize_with = "super::deserialize_present",
        skip_serializing_if = "Option::is_none"
    )]
    selector: Option<serde_json::Value>,
    subject: RecordLink,
    link: RecordLink,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reaches: Option<RecordLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lists: Option<ItemTable>,
    #[serde(default)]
    check: String,
}

impl TryFrom<RawLinkAgreement> for LinkAgreement {
    type Error = String;

    fn try_from(raw: RawLinkAgreement) -> Result<Self, String> {
        let selector = raw
            .selector
            .as_ref()
            .map(|value| WhereSelector::parse("link_agreement", &raw.name, value))
            .transpose()?;
        let concerns = match (raw.reaches, raw.lists) {
            (Some(link), None) => Concerns::Reaches(link),
            (None, Some(table)) => Concerns::Lists(table),
            _ => {
                return Err(format!(
                    "traceability: link_agreement entry '{}' must have exactly one of `reaches` \
                     and `lists`",
                    raw.name
                ))
            }
        };
        Ok(Self {
            name: raw.name,
            from: raw.from,
            selector,
            subject: raw.subject,
            link: raw.link,
            concerns,
            check: raw.check,
        })
    }
}

impl From<LinkAgreement> for RawLinkAgreement {
    fn from(rule: LinkAgreement) -> Self {
        let (reaches, lists) = match rule.concerns {
            Concerns::Reaches(link) => (Some(link), None),
            Concerns::Lists(table) => (None, Some(table)),
        };
        Self {
            name: rule.name,
            from: rule.from,
            selector: rule.selector.map(|selector| {
                serde_json::json!({"field": selector.field(), "values": selector.values()})
            }),
            subject: rule.subject,
            link: rule.link,
            reaches,
            lists,
            check: rule.check,
        }
    }
}

fn check_link(section: &str, entry: &str, key: &str, link: &RecordLink) -> Result<(), String> {
    check_names(section, entry, &format!("{key}` `edges"), &link.edges)?;
    check_names(section, entry, &format!("{key}` `to"), &link.to)
}

/// Shape-validate one `field_limits` entry (FR-107).
pub(super) fn check_field_limit(rule: &FieldLimit) -> Result<(), String> {
    let (section, entry) = ("field_limits", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    if let Some(link) = &rule.link {
        check_link(section, entry, "link", link)?;
        if matches!(rule.at_most, Limit::Time { plus: None, .. }) {
            return Err(format!(
                "traceability: field_limits entry '{entry}' has a `link` that its `at_most` reads \
                 nothing from; `time` alone is read from the checked record"
            ));
        }
    }
    check_token(section, entry, &rule.check)
}

/// Shape-validate one `row_order` entry (FR-108).
pub(super) fn check_row_order(rule: &RowOrder) -> Result<(), String> {
    let (section, entry) = ("row_order", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    check_sections(section, entry, &rule.section)?;
    check_field(section, entry, "order_column", &rule.order_column)?;
    check_field(section, entry, "item_column", &rule.item_column)?;
    if rule
        .order_column
        .trim()
        .eq_ignore_ascii_case(rule.item_column.trim())
    {
        return Err(format!(
            "traceability: row_order entry '{entry}' names one column as both `order_column` and \
             `item_column`"
        ));
    }
    check_link(section, entry, "after", &rule.after)?;
    check_token(section, entry, &rule.check)
}

/// Shape-validate one `link_agreement` entry (FR-109).
pub(super) fn check_link_agreement(rule: &LinkAgreement) -> Result<(), String> {
    let (section, entry) = ("link_agreement", rule.name.as_str());
    check_entry_name(section, entry)?;
    check_names(section, entry, "from", &rule.from)?;
    check_link(section, entry, "subject", &rule.subject)?;
    check_link(section, entry, "link", &rule.link)?;
    match &rule.concerns {
        Concerns::Reaches(link) => {
            check_link(section, entry, "reaches", link)?;
            if !link.to.iter().any(|kind| rule.subject.to.contains(kind)) {
                return Err(format!(
                    "traceability: link_agreement entry '{entry}' has a `reaches` that shares no \
                     `to` archetype with `subject`, so no linked record could agree"
                ));
            }
        }
        Concerns::Lists(table) => {
            check_sections(section, entry, &table.section)?;
            check_field(section, entry, "item_column", &table.item_column)?;
        }
    }
    check_token(section, entry, &rule.check)
}
