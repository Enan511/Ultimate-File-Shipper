use std::ops::RangeInclusive;

/// RFC 9110 / RFC 7233 byte ranges. Invalid or unknown units are ignored;
/// syntactically valid but entirely unsatisfiable ranges produce 416.
#[derive(Debug, PartialEq, Eq)]
pub enum RangeResult {
    Ignore,
    Unsatisfiable,
    Ranges(Vec<RangeInclusive<u64>>),
}

pub fn parse_range(value: &str, length: u64) -> RangeResult {
    let Some((unit, value)) = value.split_once('=') else {
        return RangeResult::Ignore;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return RangeResult::Ignore;
    }
    let parts: Vec<_> = value.split(',').collect();
    // Bound amplification and coalesce overlapping ranges.
    if parts.is_empty() || parts.len() > 16 {
        return RangeResult::Ignore;
    }
    let mut ranges = Vec::new();
    for part in parts {
        let Some((start, end)) = part.trim().split_once('-') else {
            return RangeResult::Ignore;
        };
        if start.is_empty() {
            let Ok(suffix) = end.parse::<u64>() else {
                return RangeResult::Ignore;
            };
            if suffix > 0 && length > 0 {
                ranges.push(length.saturating_sub(suffix)..=length - 1);
            }
        } else {
            let Ok(start) = start.parse::<u64>() else {
                return RangeResult::Ignore;
            };
            let end = if end.is_empty() {
                length.saturating_sub(1)
            } else {
                let Ok(end) = end.parse::<u64>() else {
                    return RangeResult::Ignore;
                };
                if end < start {
                    return RangeResult::Ignore;
                }
                end.min(length.saturating_sub(1))
            };
            if length > 0 && start < length {
                ranges.push(start..=end);
            }
        }
    }
    if ranges.is_empty() {
        return RangeResult::Unsatisfiable;
    }
    ranges.sort_unstable_by_key(|r| *r.start());
    let mut merged: Vec<RangeInclusive<u64>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut() {
            if *range.start() <= last.end().saturating_add(1) {
                *last = *last.start()..=(*last.end()).max(*range.end());
                continue;
            }
        }
        merged.push(range);
    }
    RangeResult::Ranges(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_open_suffix_and_overlap() {
        assert_eq!(
            parse_range("bytes=0-9", 100),
            RangeResult::Ranges(std::iter::once(0..=9).collect())
        );
        assert_eq!(
            parse_range("bytes=90-", 100),
            RangeResult::Ranges(std::iter::once(90..=99).collect())
        );
        assert_eq!(
            parse_range("bytes=-10", 100),
            RangeResult::Ranges(std::iter::once(90..=99).collect())
        );
        assert_eq!(
            parse_range("bytes=-200", 100),
            RangeResult::Ranges(std::iter::once(0..=99).collect())
        );
        assert_eq!(
            parse_range("bytes=0-5,3-9,50-60,300-400", 100),
            RangeResult::Ranges(vec![0..=9, 50..=60])
        );
    }
    #[test]
    fn malformed_empty_overflow_and_unsatisfiable() {
        for value in [
            "bytes=9-2",
            "bytes=a-b",
            "bytes=",
            "items=0-9",
            "bytes=18446744073709551616-",
        ] {
            assert_eq!(parse_range(value, 100), RangeResult::Ignore, "{value}");
        }
        for value in ["bytes=100-", "bytes=-0"] {
            assert_eq!(parse_range(value, 100), RangeResult::Unsatisfiable);
        }
        assert_eq!(parse_range("bytes=0-", 0), RangeResult::Unsatisfiable);
        assert_eq!(
            parse_range("bytes=0-18446744073709551615", 100),
            RangeResult::Ranges(std::iter::once(0..=99).collect())
        );
    }
}
