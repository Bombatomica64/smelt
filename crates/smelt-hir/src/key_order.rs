//! The order JavaScript lists the keys of an object in.

/// The array index a source key spells in its canonical form, which JavaScript's
/// own-key order moves ahead of every other key.
#[must_use]
pub fn array_index_key(key: &str) -> Option<u32> {
    let canonical =
        key == "0" || (!key.starts_with('0') && key.bytes().all(|byte| byte.is_ascii_digit()));
    key.parse()
        .ok()
        .filter(|index| canonical && *index != u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::array_index_key;

    /// Keys JavaScript orders first are exactly the canonical array indices.
    #[test]
    fn array_index_keys_are_the_canonical_ones() {
        for key in ["0", "1", "42", "4294967294"] {
            assert!(array_index_key(key).is_some(), "{key}");
        }
        for key in ["", "01", "-1", "1.0", "4294967295", "id", "1a"] {
            assert!(array_index_key(key).is_none(), "{key}");
        }
    }
}
