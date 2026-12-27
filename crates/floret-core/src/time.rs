//! Times as Floret compares and prints them.

use jiff::{SignedDuration, Timestamp};

/// How far apart the times of two texts of a note are at the very least, so that no two of
/// them carry the same one.
const STEP: SignedDuration = SignedDuration::from_millis(1);

/// `time`, but later than `previous` in any case.
///
/// A clock may be set back and a sync tool may restore an old file time. Whoever compares
/// two times of a note must see all the same that it was edited in between.
pub(crate) fn later_than(previous: Timestamp, time: Timestamp) -> Timestamp {
    // Only units of a calendar could fail here.
    time.max(previous.saturating_add(STEP).unwrap_or(previous))
}

/// The form in which the command line tool and the MCP server print every time, and in which
/// they take it back: RFC 3339 in UTC with 0, 3, 6 or 9 digits after the second, as many as
/// this time needs.
pub fn rfc3339(time: Timestamp) -> String {
    let digits = match time.subsec_nanosecond() {
        0 => 0,
        nanos if nanos % 1_000_000 == 0 => 3,
        nanos if nanos % 1_000 == 0 => 6,
        _ => 9,
    };
    format!("{time:.digits$}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(text: &str) -> Timestamp {
        text.parse().expect("time")
    }

    #[test]
    fn times_of_edits_only_move_forward() {
        let before = time("2026-02-01T10:00:00Z");
        let after = time("2026-02-01T10:00:05Z");
        assert_eq!(later_than(before, after), after);

        let next = time("2026-02-01T10:00:00.001Z");
        assert_eq!(later_than(before, before), next, "the same time again");
        assert_eq!(later_than(before, Timestamp::MIN), next, "a clock set back");
        assert_eq!(
            later_than(Timestamp::MAX, before),
            Timestamp::MAX,
            "a damaged file must not stop Floret"
        );
    }

    #[test]
    fn printed_times_have_the_digits_they_need_and_read_back() {
        for text in [
            "2026-02-01T10:00:00Z",
            "2026-02-01T10:00:00.500Z",
            "2026-02-01T10:00:00.000120Z",
            "2026-02-01T10:00:00.123456789Z",
            "1969-12-31T23:59:59.500Z",
        ] {
            assert_eq!(rfc3339(time(text)), text);
        }
        assert_eq!(
            rfc3339(time("2026-02-01T18:00:00.5+08:00")),
            "2026-02-01T10:00:00.500Z"
        );
    }
}
