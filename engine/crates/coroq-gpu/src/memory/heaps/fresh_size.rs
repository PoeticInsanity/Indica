// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const DEFAULT: u64 = 16 << 20;

pub(super) fn bytes(card: bool, requested: Option<&str>) -> u64 {
    if card && requested.is_some_and(|v| v.trim() == "4") { 4 << 20 } else { DEFAULT }
}

pub(super) const SMALL: u64 = 512 << 10;

pub(super) fn small(requested: Option<&str>) -> u64 {
    match requested.map(str::trim) {
        Some("256") => 256 << 10,
        Some("1024") => 1 << 20,
        _ => SMALL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_heap_holds_eight_pieces_unless_asked() {
        for value in [None, Some("512"), Some("0"), Some("invalid")] {
            assert_eq!(small(value), 512 << 10);
        }
        assert_eq!(small(Some(" 256 ")), 256 << 10);
        assert_eq!(small(Some("1024")), 1 << 20);
    }

    #[test]
    fn defaults_and_invalid_requests_preserve_existing_heap_size() {
        for value in [None, Some("16"), Some("0"), Some("-1"), Some("8192"), Some("invalid")] {
            assert_eq!(bytes(true, value), DEFAULT);
            assert_eq!(bytes(false, value), DEFAULT);
        }
    }

    #[test]
    fn four_mib_applies_only_to_device_copies() {
        assert_eq!(bytes(true, Some(" 4 ")), 4 << 20);
        assert_eq!(bytes(false, Some("4")), DEFAULT);
        assert_eq!(bytes(true, Some("4")) % (64 << 10), 0);
        assert!(bytes(true, Some("4")) >= 1 << 20);
    }
}
