//! Run folders and the UTC timestamps that name them.

use std::path::{Path, PathBuf};

/// `YYYYMMDD-HHMMSS` in UTC, for folder names.
pub fn timestamp(now: std::time::SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc(now);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
pub fn iso8601(now: std::time::SystemTime) -> String {
    let (y, mo, d, h, mi, s) = utc(now);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// UTC calendar fields: year, month, day, hour, minute, second.
fn utc(now: std::time::SystemTime) -> (i64, i64, i64, u64, u64, u64) {
    let secs = now
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// Create a fresh, absolute run folder under `out`.
pub fn create_run_dir(out: &Path, now: std::time::SystemTime) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(out)?;
    // Not canonicalize(): on Windows that gives `\\?\C:\...` paths, which
    // many tools and terminals cannot open.
    let out = std::path::absolute(out)?;
    let stamp = timestamp(now);
    for n in 1.. {
        let dir = if n == 1 {
            out.join(&stamp)
        } else {
            out.join(format!("{stamp}-{n}"))
        };
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_utc_and_sortable() {
        let at = |secs| std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        assert_eq!(timestamp(at(0)), "19700101-000000");
        assert_eq!(timestamp(at(951_782_400)), "20000229-000000");
        assert_eq!(timestamp(at(1_797_340_335)), "20261215-131215");
        assert_eq!(iso8601(at(1_797_340_335)), "2026-12-15T13:12:15Z");
    }

    #[test]
    fn run_dirs_never_collide() {
        let out = std::env::temp_dir().join(format!("testarena-runs-{}", std::process::id()));
        let now = std::time::SystemTime::now();
        let a = create_run_dir(&out, now).unwrap();
        let b = create_run_dir(&out, now).unwrap();
        assert_ne!(a, b);
        assert!(a.is_absolute() && a.is_dir() && b.is_dir());
        assert!(b.to_string_lossy().ends_with("-2"));
        std::fs::remove_dir_all(&out).unwrap();
    }
}
