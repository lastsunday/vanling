//! Case-insensitive matching shared by the wait, run and tail stops.

/// Lowercase ASCII bytes so several needles can be matched against one folded line.
pub fn fold(text: &[u8]) -> Vec<u8> {
    text.to_ascii_lowercase()
}

/// Substring test against an already folded haystack; an empty needle matches.
pub fn has(folded: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || folded.windows(needle.len()).any(|window| window == needle)
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    has(&fold(haystack), needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_folds_both_sides_and_accepts_an_empty_needle() {
        assert!(contains(b"READY", b"ready"));
        assert!(!contains(b"boot", b"panic"));
        assert!(contains(b"boot", b""));
        assert!(has(b"ready", b""));
    }
}
