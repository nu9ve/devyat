//! What the person reads about a recording.

use devyat_session::LibrarySpace;

const LOW_SPACE: &str = "Queda poco espacio";

pub(super) fn low_space(space: &LibrarySpace) -> String {
    let minutes = space
        .estimated_minutes
        .map(|minutes| format!(" (≈ {minutes} min)"))
        .unwrap_or_default();
    format!(
        "{LOW_SPACE}: {} libres{minutes}.",
        bytes(space.available_bytes)
    )
}

pub(super) fn is_low_space(notice: &str) -> bool {
    notice.starts_with(LOW_SPACE)
}

/// As Explorer says it: units of 1024.
fn bytes(count: i64) -> String {
    const MIB: f64 = 1_048_576.0;
    let count = count as f64;
    if count >= 1_024.0 * MIB {
        format!("{:.1} GB", count / (1_024.0 * MIB))
    } else {
        format!("{:.0} MB", count / MIB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_space_says_how_much_and_how_long() {
        let mut space = LibrarySpace {
            available_bytes: 1_610_612_736,
            estimated_minutes: Some(12),
        };
        assert_eq!(
            low_space(&space),
            "Queda poco espacio: 1.5 GB libres (≈ 12 min)."
        );
        space.available_bytes = 209_715_200;
        space.estimated_minutes = None;
        assert_eq!(low_space(&space), "Queda poco espacio: 200 MB libres.");
        assert!(is_low_space(&low_space(&space)));
    }
}
