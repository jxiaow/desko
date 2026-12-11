use std::fs::Metadata;
use std::ops::Range;

use sha2::{Digest, Sha256};

pub fn etag(metadata: &Metadata) -> String {
    let mut hash = Sha256::new();
    hash.update(metadata.len().to_le_bytes());
    for time in [metadata.modified(), metadata.created()]
        .into_iter()
        .flatten()
    {
        hash.update(format!("{time:?}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        hash.update(metadata.dev().to_le_bytes());
        hash.update(metadata.ino().to_le_bytes());
        hash.update(metadata.ctime().to_le_bytes());
        hash.update(metadata.ctime_nsec().to_le_bytes());
    }
    format!("\"{:x}\"", hash.finalize())
}

pub enum RequestedRange {
    Full,
    Partial(Range<u64>),
    Unsatisfiable,
}

pub fn requested_range(header: &str, length: u64) -> RequestedRange {
    use RequestedRange::*;

    let Some((unit, values)) = header.split_once('=') else {
        return Full;
    };
    if !unit.eq_ignore_ascii_case("bytes") {
        return Full;
    }
    let Some((start, end)) = values.split_once('-') else {
        return Full;
    };

    // Ignore malformed and multi-range requests. Saturate very large positions for clamping.
    fn number(value: &str) -> Option<u64> {
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        Some(value.parse().unwrap_or(u64::MAX))
    }

    let range = if start.is_empty() {
        let Some(suffix) = number(end) else {
            return Full;
        };
        length.saturating_sub(suffix)..length
    } else {
        let Some(start) = number(start) else {
            return Full;
        };
        let end = if end.is_empty() {
            length
        } else {
            let Some(end) = number(end) else { return Full };
            if end < start {
                return Full;
            }
            end.saturating_add(1).min(length)
        };
        start..end
    };

    if range.is_empty() {
        Unsatisfiable
    } else {
        Partial(range)
    }
}
