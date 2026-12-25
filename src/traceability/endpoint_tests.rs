//! Per-endpoint tests on linked records and the evaluation date (FR-105).
//!
//! A required relation's `to_require` and a flow step's `require` hold a list
//! of these tests. Each reads one top-level frontmatter field of one endpoint;
//! the endpoint counts only when it passes every test. The field and the
//! values come from the manifest (FR-105-CON-1).

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::fold_selector_value;

const SECONDS_PER_DAY: i64 = 86_400;

/// A UTC calendar day: the date `in_effect` tests compare validity intervals
/// with (FR-105). Held as days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EvaluationDate(i64);

/// A string that is not a calendar date `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("'{text}' is not a calendar date YYYY-MM-DD")]
pub struct DateError {
    text: String,
}

impl EvaluationDate {
    /// The current UTC day, or `None` on a target with no clock
    /// (`wasm32-unknown-unknown`), where reading one would panic.
    #[must_use]
    #[implements("FR-105-AC-6")]
    pub fn today_utc() -> Option<Self> {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            None
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            let now = std::time::SystemTime::now();
            let seconds = match now.duration_since(std::time::UNIX_EPOCH) {
                Ok(since) => i64::try_from(since.as_secs()).ok()?,
                Err(before) => -i64::try_from(before.duration().as_secs()).ok()?,
            };
            Some(Self(seconds.div_euclid(SECONDS_PER_DAY)))
        }
    }

    /// The day `year-month-day`, or `None` when no such day exists.
    #[must_use]
    pub fn from_ymd(year: i64, month: u32, day: u32) -> Option<Self> {
        (1..=12).contains(&month).then_some(())?;
        (1..=days_in_month(year, month))
            .contains(&day)
            .then_some(())?;
        Some(Self(days_from_civil(year, month, day)))
    }

    /// The following day.
    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// 00:00:00 UTC of this day.
    fn midnight(self) -> Instant {
        Instant {
            seconds: self.0 * SECONDS_PER_DAY,
            nanos: 0,
        }
    }
}

impl FromStr for EvaluationDate {
    type Err = DateError;

    fn from_str(text: &str) -> Result<Self, DateError> {
        parse_date(text).ok_or_else(|| DateError {
            text: text.to_string(),
        })
    }
}

impl fmt::Display for EvaluationDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = civil_from_days(self.0);
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

/// A point in time, UTC, ordered by seconds then nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Instant {
    seconds: i64,
    nanos: u32,
}

impl Instant {
    /// This time `seconds` later, or `None` when that is out of range.
    pub(crate) fn later_by(self, seconds: u64) -> Option<Self> {
        Some(Self {
            seconds: self.seconds.checked_add(i64::try_from(seconds).ok()?)?,
            nanos: self.nanos,
        })
    }
}

/// The RFC 3339 UTC form, with a fraction only when there is one.
impl fmt::Display for Instant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let day = EvaluationDate(self.seconds.div_euclid(SECONDS_PER_DAY));
        let second = self.seconds.rem_euclid(SECONDS_PER_DAY);
        write!(
            f,
            "{day}T{:02}:{:02}:{:02}",
            second / 3600,
            second / 60 % 60,
            second % 60
        )?;
        if self.nanos != 0 {
            write!(f, ".{:09}", self.nanos)?;
        }
        f.write_str("Z")
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = i64::from((month + 9) % 12);
    let day_of_year = (153 * month_index + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// `count` ASCII digits at the start of `text`, as a number.
fn digits(text: &[u8], count: usize) -> Option<u32> {
    let slice = text.get(..count)?;
    slice.iter().try_fold(0u32, |acc, byte| {
        byte.is_ascii_digit()
            .then(|| acc * 10 + u32::from(byte - b'0'))
    })
}

fn parse_date(text: &str) -> Option<EvaluationDate> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year = digits(bytes, 4)?;
    let month = digits(bytes.get(5..)?, 2)?;
    let day = digits(bytes.get(8..)?, 2)?;
    EvaluationDate::from_ymd(i64::from(year), month, day)
}

/// A calendar date (00:00:00 UTC of that day) or an RFC 3339 date-time with
/// `Z` or a numeric offset.
pub(crate) fn parse_instant(text: &str) -> Option<Instant> {
    let date = parse_date(text.get(..10)?)?;
    let rest = text.as_bytes().get(10..)?;
    if rest.is_empty() {
        return Some(date.midnight());
    }
    if !matches!(rest[0], b'T' | b't') || rest.len() < 9 || rest[3] != b':' || rest[6] != b':' {
        return None;
    }
    let hour = digits(&rest[1..], 2)?;
    let minute = digits(&rest[4..], 2)?;
    let second = digits(&rest[7..], 2)?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut tail = &rest[9..];
    let mut nanos = 0u32;
    if let Some(fraction) = tail.strip_prefix(b".") {
        let count = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&count) {
            return None;
        }
        let value = digits(fraction, count)?;
        nanos = value * 10u32.pow(9 - u32::try_from(count).ok()?);
        tail = &fraction[count..];
    }
    let offset = match tail {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] => {
            let hours = digits(&[*h1, *h2], 2)?;
            let minutes = digits(&[*m1, *m2], 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let magnitude = i64::from(hours * 3600 + minutes * 60);
            if *sign == b'+' {
                magnitude
            } else {
                -magnitude
            }
        }
        _ => return None,
    };
    let local = i64::from(hour * 3600 + minute * 60 + second);
    Some(Instant {
        seconds: date.midnight().seconds + local - offset,
        nanos,
    })
}

/// What an endpoint test asks of its field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointCheck {
    /// The field holds none of these values, compared after trim and ASCII
    /// case folding. An absent field passes.
    NoneOf(Vec<String>),
    /// The field states no interval, or one covering the whole evaluation
    /// date.
    InEffect,
}

/// One validated endpoint test (FR-105). Fields are private, so every value
/// passed [`EndpointTest::parse_list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointTest {
    field: String,
    check: EndpointCheck,
    /// `NoneOf` values in comparison form, folded once at parse time.
    folded: BTreeSet<String>,
}

/// Why a test excluded an endpoint (FR-105).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exclusion {
    /// The field holds a `none_of` value, as authored.
    Holds(String),
    /// The field states a value the test cannot read.
    Unreadable(String),
    /// The interval starts after the evaluation date begins; `start` as authored.
    NotYetValid(String),
    /// The interval ends before the evaluation date is over; `end` as authored.
    Expired(String),
    /// No evaluation date is available to compare the interval with.
    NoEvaluationDate,
}

impl fmt::Display for Exclusion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Holds(value) => write!(f, "holds '{value}'"),
            Self::Unreadable(why) => write!(f, "unreadable: {why}"),
            Self::NotYetValid(start) => write!(f, "not yet valid: starts {start}"),
            Self::Expired(end) => write!(f, "expired: ended {end}"),
            Self::NoEvaluationDate => f.write_str("no evaluation date"),
        }
    }
}

impl EndpointTest {
    /// Top-level frontmatter key the test reads.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// What the test asks of the field.
    #[must_use]
    pub fn check(&self) -> &EndpointCheck {
        &self.check
    }

    /// Parse a non-empty list of tests. The error says why, without naming
    /// the declaration that holds it.
    #[implements("FR-105-AC-8")]
    pub(crate) fn parse_list(raw: &Value) -> Result<Vec<Self>, String> {
        let items = match raw {
            Value::Array(items) if !items.is_empty() => items,
            Value::Array(_) => return Err("it is empty".into()),
            _ => return Err("it must be a list of tests".into()),
        };
        items.iter().map(Self::parse_one).collect()
    }

    fn parse_one(raw: &Value) -> Result<Self, String> {
        let map = raw
            .as_object()
            .ok_or("each test must be a mapping of `field` and `none_of` or `in_effect`")?;
        if let Some(key) = map
            .keys()
            .find(|k| !matches!(k.as_str(), "field" | "none_of" | "in_effect"))
        {
            return Err(format!("unknown key '{key}'"));
        }
        let field = match map.get("field") {
            Some(Value::String(field)) if !field.trim().is_empty() => field.clone(),
            Some(_) => return Err("`field` must be a non-blank string".into()),
            None => return Err("`field` is missing".into()),
        };
        match (map.get("none_of"), map.get("in_effect")) {
            (Some(values), None) => {
                let items = match values {
                    Value::Array(items) if !items.is_empty() => items,
                    Value::Array(_) => return Err("`none_of` is empty".into()),
                    _ => return Err("`none_of` must be a list".into()),
                };
                let mut folded = BTreeSet::new();
                let mut kept = Vec::with_capacity(items.len());
                for item in items {
                    let Some(text) = item.as_str().filter(|t| !t.trim().is_empty()) else {
                        return Err("`none_of` entries must be non-blank strings".into());
                    };
                    if !folded.insert(fold_selector_value(text)) {
                        return Err(format!(
                            "`none_of` entry '{text}' duplicates another after trimming and ASCII \
                             case folding"
                        ));
                    }
                    kept.push(text.to_string());
                }
                Ok(Self {
                    field,
                    check: EndpointCheck::NoneOf(kept),
                    folded,
                })
            }
            (None, Some(Value::Bool(true))) => Ok(Self {
                field,
                check: EndpointCheck::InEffect,
                folded: BTreeSet::new(),
            }),
            (None, Some(_)) => Err("`in_effect` must be true".into()),
            _ => Err("exactly one of `none_of` and `in_effect` is required".into()),
        }
    }

    /// Why this test excludes the endpoint with `frontmatter` on `on`, or
    /// `None` when the endpoint passes.
    #[implements("FR-105-AC-1", "FR-105-AC-2", "FR-105-AC-3", "FR-105-AC-4")]
    pub(crate) fn exclusion(
        &self,
        frontmatter: Option<&Map<String, Value>>,
        on: Option<EvaluationDate>,
    ) -> Option<Exclusion> {
        let value = frontmatter.and_then(|fm| fm.get(&self.field))?;
        match &self.check {
            EndpointCheck::NoneOf(_) => self.none_of_exclusion(value),
            EndpointCheck::InEffect => interval_exclusion(value, on),
        }
    }

    fn none_of_exclusion(&self, value: &Value) -> Option<Exclusion> {
        let unreadable = || {
            Some(Exclusion::Unreadable(format!(
                "{value} is not a value to compare"
            )))
        };
        let held = |text: &str| {
            self.folded
                .contains(&fold_selector_value(text))
                .then(|| Exclusion::Holds(text.to_string()))
        };
        match value {
            Value::String(text) if !text.trim().is_empty() => held(text),
            Value::Array(items) if !items.is_empty() => {
                let mut texts = Vec::with_capacity(items.len());
                for item in items {
                    match item.as_str() {
                        Some(text) if !text.trim().is_empty() => texts.push(text),
                        _ => return unreadable(),
                    }
                }
                texts.into_iter().find_map(held)
            }
            _ => unreadable(),
        }
    }
}

/// Why an interval value excludes its endpoint on `on`, or `None` when it
/// covers the whole day.
fn interval_exclusion(value: &Value, on: Option<EvaluationDate>) -> Option<Exclusion> {
    let unreadable = |why: &str| Some(Exclusion::Unreadable(why.to_string()));
    let Value::Object(map) = value else {
        return unreadable("the interval is not a mapping of `start` and `end`");
    };
    if let Some(key) = map.keys().find(|k| !matches!(k.as_str(), "start" | "end")) {
        return Some(Exclusion::Unreadable(format!(
            "the interval has an unknown key '{key}'"
        )));
    }
    let bound = |key: &str| -> Result<Option<(&str, Instant)>, Exclusion> {
        match map.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => match parse_instant(text) {
                Some(instant) => Ok(Some((text.as_str(), instant))),
                None => Err(Exclusion::Unreadable(format!(
                    "`{key}` '{text}' is not a date or a date-time with an offset"
                ))),
            },
            Some(other) => Err(Exclusion::Unreadable(format!(
                "`{key}` {other} is not a date or a date-time with an offset"
            ))),
        }
    };
    let (start, end) = match (bound("start"), bound("end")) {
        (Err(why), _) | (_, Err(why)) => return Some(why),
        (Ok(start), Ok(end)) => (start, end),
    };
    let Some((start_text, start)) = start else {
        return unreadable("the interval states no `start`");
    };
    if let Some((_, end)) = end {
        if end <= start {
            return unreadable("the interval ends at or before it starts");
        }
    }
    let Some(on) = on else {
        return Some(Exclusion::NoEvaluationDate);
    };
    if start > on.midnight() {
        return Some(Exclusion::NotYetValid(start_text.to_string()));
    }
    match end {
        Some((end_text, end)) if end < on.next().midnight() => {
            Some(Exclusion::Expired(end_text.to_string()))
        }
        _ => None,
    }
}

/// The first test of `tests` that excludes the endpoint, with its reason.
pub(crate) fn first_exclusion<'t>(
    tests: &'t [EndpointTest],
    frontmatter: Option<&Map<String, Value>>,
    on: Option<EvaluationDate>,
) -> Option<(&'t EndpointTest, Exclusion)> {
    tests
        .iter()
        .find_map(|test| test.exclusion(frontmatter, on).map(|why| (test, why)))
}

impl Serialize for EndpointTest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;

        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("field", &self.field)?;
        match &self.check {
            EndpointCheck::NoneOf(values) => map.serialize_entry("none_of", values)?,
            EndpointCheck::InEffect => map.serialize_entry("in_effect", &true)?,
        }
        map.end()
    }
}

/// Deserialize a flow step's `require` list (FR-105).
pub(super) fn deserialize_require<'de, D>(d: D) -> Result<Vec<EndpointTest>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Value::deserialize(d)?;
    EndpointTest::parse_list(&raw)
        .map_err(|why| serde::de::Error::custom(format!("invalid `require`: {why}")))
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::json;

    use super::{EndpointTest, EvaluationDate, Exclusion};

    fn day(text: &str) -> EvaluationDate {
        text.parse().expect("date")
    }

    fn in_effect(interval: serde_json::Value, on: &str) -> Option<Exclusion> {
        let test =
            &EndpointTest::parse_list(&json!([{"field": "v", "in_effect": true}])).unwrap()[0];
        let fm = json!({ "v": interval });
        test.exclusion(fm.as_object(), Some(day(on)))
    }

    #[test]
    #[trace("FR-105-AC-6")]
    fn dates_round_trip_and_impossible_dates_are_refused() {
        for text in [
            "1970-01-01",
            "2000-02-29",
            "2026-12-24",
            "1969-12-31",
            "2400-12-31",
        ] {
            assert_eq!(day(text).to_string(), text);
        }
        assert_eq!(day("2026-12-24").next(), day("2026-12-25"));
        assert_eq!(day("2026-12-31").next(), day("2027-01-01"));
        for bad in [
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-1-01",
            "",
            "2026-12-24Z",
        ] {
            assert!(bad.parse::<EvaluationDate>().is_err(), "{bad}");
        }
        let today = EvaluationDate::today_utc().expect("this host has a clock");
        assert!(today > day("2026-01-01"));
    }

    #[test]
    #[trace("FR-105-AC-3")]
    fn an_interval_counts_only_when_it_covers_the_whole_evaluation_day() {
        let on = "2026-12-24";
        assert_eq!(in_effect(json!({"start": "2026-12-24"}), on), None);
        assert_eq!(
            in_effect(json!({"start": "2026-01-01", "end": "2026-12-25"}), on),
            None
        );
        assert_eq!(
            in_effect(json!({"start": "2026-01-01", "end": "2026-12-24"}), on),
            Some(Exclusion::Expired("2026-12-24".into()))
        );
        assert_eq!(
            in_effect(json!({"start": "2026-12-25"}), on),
            Some(Exclusion::NotYetValid("2026-12-25".into()))
        );
        assert_eq!(
            in_effect(json!({"start": "2026-12-24T09:00:00Z"}), on),
            Some(Exclusion::NotYetValid("2026-12-24T09:00:00Z".into()))
        );
        // 2026-12-24T01:00:00+02:00 is 2026-12-23T23:00:00Z: in effect all day.
        assert_eq!(
            in_effect(json!({"start": "2026-12-24T01:00:00+02:00"}), on),
            None
        );
        // 2026-12-24T23:30:00-01:00 is 2026-12-25T00:30:00Z: covers the day.
        assert_eq!(
            in_effect(
                json!({"start": "2026-01-01T00:00:00.5Z", "end": "2026-12-24T23:30:00-01:00"}),
                on
            ),
            None
        );
        let test =
            &EndpointTest::parse_list(&json!([{"field": "v", "in_effect": true}])).unwrap()[0];
        assert_eq!(test.exclusion(json!({}).as_object(), None), None);
        assert_eq!(
            test.exclusion(json!({"v": {"start": "2026-01-01"}}).as_object(), None),
            Some(Exclusion::NoEvaluationDate)
        );
    }

    #[test]
    #[trace("FR-105-AC-4")]
    fn a_malformed_interval_is_unreadable_and_never_counts() {
        let cases = [
            json!("2026-01-01"),
            json!({}),
            json!({"end": "2027-01-01"}),
            json!({"start": "2026-01-01", "end": null}),
            json!({"start": "2026-01-01", "until": "2027-01-01"}),
            json!({"start": "2026-02-30"}),
            json!({"start": "2026-01-01T00:00:00"}),
            json!({"start": " "}),
            json!({"start": 20_260_101}),
            json!({"start": "2026-06-01", "end": "2026-01-01"}),
            json!({"start": "2026-06-01", "end": "2026-06-01"}),
        ];
        for case in cases {
            let got = in_effect(case.clone(), "2026-12-24");
            assert!(
                matches!(got, Some(Exclusion::Unreadable(_))),
                "{case}: {got:?}"
            );
        }
    }

    #[test]
    #[trace("FR-105-AC-8")]
    fn a_malformed_test_list_is_refused() {
        for raw in [
            json!(null),
            json!([]),
            json!({"field": "status", "none_of": ["rejected"]}),
            json!(["status"]),
            json!([{"field": "status"}]),
            json!([{"field": " ", "in_effect": true}]),
            json!([{"none_of": ["x"]}]),
            json!([{"field": "s", "none_of": []}]),
            json!([{"field": "s", "none_of": ["x", " X "]}]),
            json!([{"field": "s", "none_of": [""]}]),
            json!([{"field": "s", "none_of": "x"}]),
            json!([{"field": "s", "in_effect": false}]),
            json!([{"field": "s", "none_of": ["x"], "in_effect": true}]),
            json!([{"field": "s", "in_effect": true, "when": 1}]),
        ] {
            assert!(EndpointTest::parse_list(&raw).is_err(), "{raw}");
        }
    }
}
