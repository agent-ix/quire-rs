//! The timestamp reader against the calendar (NFR-022).

use super::UtcTime;
use ix_trace_rs::trace;

/// Whether `text` is `YYYY-MM-DDTHH:MM:SSZ` with a day the Gregorian calendar
/// has, an hour below 24, and a minute and second below 60.
fn is_real(text: &str) -> bool {
    let bytes = text.as_bytes();
    let spelled = bytes.len() == 20
        && bytes.iter().enumerate().all(|(at, &byte)| match at {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            19 => byte == b'Z',
            _ => byte.is_ascii_digit(),
        });
    if !spelled {
        return false;
    }
    let number = |from: usize, to: usize| text[from..to].parse::<u32>().expect("digits");
    let (year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    let leap = year % 400 == 0 || (year % 4 == 0 && year % 100 != 0);
    let days = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    (1..=12).contains(&month)
        && day >= 1
        && day <= days[month as usize - 1] + u32::from(leap && month == 2)
        && number(11, 13) < 24
        && number(14, 16) < 60
        && number(17, 19) < 60
}

fn judge(text: &str) -> bool {
    let accepted = UtcTime::parse(text).is_some();
    assert_eq!(accepted, is_real(text), "{text:?}");
    accepted
}

/// Every year with the months and the days around the ends of a month; every
/// two-digit month, day, hour, minute and second; and every ASCII byte at each
/// position of a real time.
///
/// Not covered: two fields out of range at once outside the dates above, other
/// lengths and non-ASCII text.
#[trace("NFR-022-AC-1")]
#[test]
fn only_a_real_utc_time_is_read() {
    let mut accepted = 0_u32;
    for year in 0..10_000 {
        for month in 0..14 {
            for day in [0, 1, 28, 29, 30, 31, 32] {
                accepted += u32::from(judge(&format!("{year:04}-{month:02}-{day:02}T00:00:00Z")));
            }
        }
    }
    // Days 1 and 28 of 12 months, 29 and 30 of 11, 31 of 7, and 29 February in
    // the 2425 leap years of 0000 to 9999.
    assert_eq!(accepted, 10_000 * (12 + 12 + 11 + 11 + 7) + 2425);

    for year in [1900, 2000, 2023, 2024] {
        for month in 0..100 {
            for day in 0..100 {
                judge(&format!("{year:04}-{month:02}-{day:02}T00:00:00Z"));
            }
        }
    }
    for field in 0..100 {
        judge(&format!("2024-02-29T{field:02}:00:00Z"));
        judge(&format!("2024-02-29T23:{field:02}:00Z"));
        judge(&format!("2024-02-29T23:59:{field:02}Z"));
    }
    let real = *b"2024-02-29T23:59:59Z";
    for at in 0..real.len() {
        for byte in 0..128 {
            let mut bytes = real;
            bytes[at] = byte;
            judge(std::str::from_utf8(&bytes).expect("ASCII"));
        }
    }
}
