// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::ID3D12Device;

pub(super) const SWITCH: &str = "COROQ_UPLOAD_HEAPS_STOCK";
pub(super) const UPLOADS: usize = 4;
const UPLOADS_ON_CARD: usize = 7;

pub(super) fn uploads(device: &ID3D12Device) -> usize {
    of(std::env::var(SWITCH).ok().as_deref(), crate::host::gpu_upload::on_roomy_card(device))
}

fn of(asked: Option<&str>, on_roomy_card: bool) -> usize {
    let own = if on_roomy_card { UPLOADS_ON_CARD } else { UPLOADS };
    asked.and_then(|v| v.trim().parse().ok()).unwrap_or(own)
}

#[cfg(test)]
mod tests {
    use super::super::HEAP;
    use super::super::ahead::UPLOAD_BOUND;
    use super::*;

    #[test]
    fn only_a_roomy_card_that_holds_the_upload_heaps_starts_with_more() {
        assert_eq!([of(None, false), of(None, true)], [UPLOADS, UPLOADS_ON_CARD]);
        for on_roomy_card in [false, true] {
            assert_eq!(of(Some(" 4 "), on_roomy_card), 4);
            assert_eq!(of(Some("0"), on_roomy_card), 0);
            assert_eq!(of(Some("more"), on_roomy_card), of(None, on_roomy_card));
        }
    }

    #[test]
    fn the_heaps_of_the_start_are_all_kept() {
        assert!(UPLOADS_ON_CARD as u64 * HEAP <= UPLOAD_BOUND);
    }
}
