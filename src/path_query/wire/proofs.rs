//! Bounded proof of the timestamp reader (NFR-022).

use super::UtcTime;
use ix_trace_rs::trace;

const DAYS: [u16; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// For every ASCII text of 20 bytes, the length of the one accepted spelling:
/// it is read exactly when it is `YYYY-MM-DDTHH:MM:SSZ` with a day the
/// Gregorian calendar has, an hour below 24, and a minute and second below 60.
///
/// Not covered: other lengths and non-ASCII text, which the length and digit
/// checks refuse.
#[trace("NFR-022-AC-1")]
#[kani::proof]
#[kani::unwind(22)]
fn only_a_real_utc_time_is_read() {
    let bytes: [u8; 20] = kani::any();
    for byte in &bytes {
        kani::assume(byte.is_ascii());
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        unreachable!("ASCII is UTF-8");
    };

    let accepted = UtcTime::parse(text).is_some();

    let mut spelled = true;
    for (at, &byte) in bytes.iter().enumerate() {
        spelled &= match at {
            4 | 7 => byte == b'-',
            10 => byte == b'T',
            13 | 16 => byte == b':',
            19 => byte == b'Z',
            _ => byte.is_ascii_digit(),
        };
    }
    if !spelled {
        assert!(!accepted);
        return;
    }
    let two = |at: usize| u16::from(bytes[at] - b'0') * 10 + u16::from(bytes[at + 1] - b'0');
    let year = two(0) * 100 + two(2);
    let (month, day) = (two(5), two(8));
    let leap = year % 400 == 0 || (year % 4 == 0 && year % 100 != 0);
    let real_day = (1..=12).contains(&month) && {
        let extra = u16::from(leap && month == 2);
        day >= 1 && day <= DAYS[usize::from(month) - 1] + extra
    };
    assert!(accepted == (real_day && two(11) < 24 && two(14) < 60 && two(17) < 60));
    kani::cover!(accepted && month == 2 && day == 29, "a leap day");
    kani::cover!(
        !accepted && year == 1900 && month == 2 && day == 29,
        "1900 had none"
    );
    kani::cover!(!accepted && real_day, "a real day at an impossible time");
}
