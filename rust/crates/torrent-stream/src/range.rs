//! RFC 9110 `Range` header handling for the stream server (BAB 10.2).

/// What the server should send for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeOutcome {
    /// No usable range: send the whole file with `200 OK`.
    Full,
    /// Inclusive byte range, clamped to the file: `206 Partial Content`.
    Partial { start: u64, end: u64 },
    /// `416 Range Not Satisfiable`.
    Unsatisfiable,
}

/// Parse a `Range` header value against a file of `total` bytes.
///
/// Policy for cases the RFC leaves to the server:
/// * A header whose unit is not `bytes`, or whose syntax is malformed, is ignored (`Full`).
/// * Multi-range requests are answered with the full file (`Full`), as BAB 10.2 requires.
/// * A syntactically valid range that cannot be satisfied is `Unsatisfiable`.
pub fn parse_range(header: Option<&str>, total: u64) -> RangeOutcome {
    let Some(raw) = header else {
        return RangeOutcome::Full;
    };
    let Some(spec) = strip_bytes_unit(raw.trim()) else {
        return RangeOutcome::Full;
    };
    if spec.contains(',') {
        return RangeOutcome::Full;
    }
    let spec = spec.trim();

    if let Some(suffix) = spec.strip_prefix('-') {
        let Ok(n) = suffix.trim().parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if n == 0 || total == 0 {
            return RangeOutcome::Unsatisfiable;
        }
        return RangeOutcome::Partial {
            start: total.saturating_sub(n),
            end: total - 1,
        };
    }

    let Some((first, last)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    let Ok(start) = first.trim().parse::<u64>() else {
        return RangeOutcome::Full;
    };
    let last = last.trim();
    let end = if last.is_empty() {
        None
    } else {
        match last.parse::<u64>() {
            Ok(v) => Some(v),
            Err(_) => return RangeOutcome::Full,
        }
    };
    if end.is_some_and(|e| e < start) {
        return RangeOutcome::Unsatisfiable;
    }
    if total == 0 || start >= total {
        return RangeOutcome::Unsatisfiable;
    }
    let end = end.map_or(total - 1, |e| e.min(total - 1));
    RangeOutcome::Partial { start, end }
}

fn strip_bytes_unit(raw: &str) -> Option<&str> {
    let (unit, rest) = raw.split_once('=')?;
    if unit.trim().eq_ignore_ascii_case("bytes") {
        Some(rest)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_or_foreign_unit_is_full() {
        assert_eq!(parse_range(None, 100), RangeOutcome::Full);
        assert_eq!(
            parse_range(Some("items=0-1"), 100),
            RangeOutcome::Full
        );
        assert_eq!(
            parse_range(Some("bytes=abc"), 100),
            RangeOutcome::Full
        );
    }

    #[test]
    fn closed_open_and_suffix_ranges() {
        assert_eq!(
            parse_range(Some("bytes=0-1023"), 5000),
            RangeOutcome::Partial {
                start: 0,
                end: 1023
            }
        );
        assert_eq!(
            parse_range(Some("bytes=500-"), 1000),
            RangeOutcome::Partial {
                start: 500,
                end: 999
            }
        );
        assert_eq!(
            parse_range(Some("bytes=-500"), 1000),
            RangeOutcome::Partial {
                start: 500,
                end: 999
            }
        );
        // A suffix longer than the file is the whole file.
        assert_eq!(
            parse_range(Some("bytes=-5000"), 1000),
            RangeOutcome::Partial {
                start: 0,
                end: 999
            }
        );
    }

    #[test]
    fn end_is_clamped_and_single_byte_works() {
        assert_eq!(
            parse_range(Some("bytes=0-0"), 10),
            RangeOutcome::Partial {
                start: 0,
                end: 0
            }
        );
        assert_eq!(
            parse_range(Some("bytes=5-999"), 10),
            RangeOutcome::Partial {
                start: 5,
                end: 9
            }
        );
    }

    #[test]
    fn unsatisfiable_cases_are_416() {
        assert_eq!(
            parse_range(Some("bytes=999999999-"), 100),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=500-100"), 1000),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=-0"), 1000),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=0-10"), 0),
            RangeOutcome::Unsatisfiable
        );
        assert_eq!(
            parse_range(Some("bytes=-5"), 0),
            RangeOutcome::Unsatisfiable
        );
    }

    #[test]
    fn multi_range_is_full_file() {
        assert_eq!(
            parse_range(Some("bytes=0-10, 20-30"), 100),
            RangeOutcome::Full
        );
    }

    #[test]
    fn unit_is_case_insensitive() {
        assert_eq!(
            parse_range(Some("Bytes=0-9"), 100),
            RangeOutcome::Partial {
                start: 0,
                end: 9
            }
        );
    }
}
