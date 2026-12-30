// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::{HEAP, Kind, MOST};
use crate::memory::commit::Instead;
use crate::memory::streamed::card_pieces::chunk_size;

const TILE_CHUNKS: u64 = 4;
const TILE_SPARES: usize = 4;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_PC_DEMAND_HEAPS_SMALL").ok().as_deref());
        tracing::info!(
            on,
            tile_heap_mb = tiles_for(on, chunk_size(), 0)[0] >> 20,
            copy_heap_mb = copies_for(on, true, true, HEAP) >> 20,
            "PC heaps: one made while the game waits for it is {} (COROQ_PC_DEMAND_HEAPS_SMALL=0: 128 MB)",
            if on {
                "small, four chunks for the geometry's tiles that find no room on the card, a quarter of the usual size \
                 for the copies while the PC's memory is too short to make heaps ahead"
            } else {
                "as large as one made ahead"
            }
        );
        on
    })
}

pub(super) fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn tiles_for(on: bool, chunk: u64, len: u64) -> [u64; 2] {
    if on { [(chunk * TILE_CHUNKS).max(len); 2] } else { [HEAP, MOST] }
}

pub(super) fn tiles(len: u64) -> [u64; 2] {
    tiles_for(on(), chunk_size(), len)
}

fn short_margin() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_PC_TILES_SHORT_MARGIN").ok().as_deref());
        tracing::info!(
            on,
            "PC heaps: on a PC short of memory, geometry's tiles refused by the card's growth gate go {} \
             (COROQ_PC_TILES_SHORT_MARGIN=0: on the card, past its target)",
            if on {
                "to the PC's memory all the same: a heap of the card takes as much of Windows' commit margin, and past \
                 the card's ceiling only the last of the RAM is kept"
            } else {
                "on the card, past its target"
            }
        );
        on
    })
}

fn instead_for(on: bool, room_on_card: impl FnOnce() -> bool) -> Instead {
    if !on {
        Instead::Nothing
    } else if room_on_card() {
        Instead::CardWithRoom
    } else {
        Instead::FullCard
    }
}

pub(super) fn instead(len: u64) -> Instead {
    instead_for(short_margin(), || crate::memory::card_budget::ceiling_room(len))
}

fn copies_for(on: bool, in_pc: bool, pressed: bool, size: u64) -> u64 {
    if on && in_pc && pressed { size.min(MOST) } else { size }
}

pub(super) fn copies(kind: Kind, size: u64) -> u64 {
    if uploads_small(kind) {
        return size.min(MOST);
    }
    let in_pc = kind.mapped() && !kind.in_card_upload();
    copies_for(in_pc && on(), in_pc, in_pc && crate::memory::commit::room().pressed(), size)
}

fn small_uploads() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_UPLOAD_HEAPS_SMALL").ok().as_deref());
        tracing::info!(
            on,
            heap_mb = MOST >> 20,
            bound_mb = super::ahead::UPLOAD_BOUND >> 20,
            "upload heaps in the PC's memory: one made while the game waits for it is {} (COROQ_UPLOAD_HEAPS_SMALL=0: \
             128 MB, and none made ahead past the bound)",
            if on {
                "small, and past the bound small ones are still made ahead"
            } else {
                "as large as one made ahead, and past the bound the game waits for each"
            }
        );
        on
    })
}

pub(super) const IN_PLAY_SWITCH: &str = "COROQ_UPLOAD_HEAPS_SMALL_IN_PLAY";

pub(super) fn small_in_play() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var(IN_PLAY_SWITCH).ok().as_deref());
        tracing::info!(
            on,
            heap_mb = MOST >> 20,
            "upload heaps: one made ahead once the world is drawn is {} \
             ({IN_PLAY_SWITCH}: small unless 0, then as large as one made while it loads)",
            if on { "small" } else { "large" }
        );
        on
    })
}

pub(super) fn uploads_small(kind: Kind) -> bool {
    kind == Kind::Upload
        && if kind.in_card_upload() {
            super::idle_uploads::on() && small_in_play() && crate::diag::capture::world_drawn_for().is_some()
        } else {
            small_uploads()
        }
}

fn spares_for(on: bool, tiles: bool) -> usize {
    if on && tiles { TILE_SPARES } else { 1 }
}

pub(super) fn spares(kind: usize) -> usize {
    let tiles = kind == Kind::PcTiles as usize;
    spares_for(tiles && on(), tiles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::commit::{Room, margin_threshold_mb};
    use crate::memory::heaps::STEP;
    use crate::memory::heaps::pool::Pool;
    use crate::memory::streamed::card_pieces::{CHUNK_NORMAL, CHUNK_TIGHT};

    const MB: u64 = 1 << 20;

    #[test]
    fn a_tile_heap_of_the_pc_holds_four_chunks() {
        assert_eq!(tiles_for(true, CHUNK_TIGHT, CHUNK_TIGHT), [8 * MB; 2]);
        assert_eq!(tiles_for(true, CHUNK_NORMAL, CHUNK_NORMAL), [16 * MB; 2]);
        assert_eq!(tiles_for(true, MB, MB), [4 * MB; 2]);
        assert_eq!(tiles_for(true, CHUNK_TIGHT, MOST), [MOST; 2], "a longer piece still fits");
        assert_eq!(tiles_for(false, CHUNK_TIGHT, CHUNK_TIGHT), [128 * MB, 32 * MB]);
        for len in [STEP, CHUNK_TIGHT, 9 * MB, MOST] {
            let [wanted, least] = tiles_for(true, CHUNK_TIGHT, len);
            assert!(wanted >= len && least >= len && wanted.is_multiple_of(STEP));
        }
    }

    #[test]
    fn a_small_tile_heap_fits_where_a_large_one_left_too_little() {
        let limit = 90_532;
        let floor = margin_threshold_mb(limit);
        let room = |margin| Room {
            margin_mb: margin,
            available_mb: 14_000,
            total_mb: 65_000,
            committed_mb: limit - margin,
            limit_mb: limit,
            job_limit_mb: 0,
        };
        let block = |on, margin| {
            let [wanted, least] = tiles_for(on, CHUNK_TIGHT, CHUNK_TIGHT);
            room(margin).pc_block(wanted, least, Instead::Nothing)
        };
        assert_eq!(block(false, floor + 128), Some(128 * MB));
        assert_eq!(block(false, floor + 32), Some(32 * MB));
        assert_eq!(block(false, floor + 31), None);
        assert_eq!(block(true, floor + 128), Some(8 * MB));
        assert_eq!(block(true, floor + 8), Some(8 * MB));
        assert_eq!(block(true, floor + 7), None);
        let short_of_ram = Room { available_mb: 2_048 + 7, ..room(floor + 4_096) };
        assert_eq!(short_of_ram.pc_block(8 * MB, 8 * MB, Instead::Nothing), None);
    }

    #[test]
    fn a_tile_heap_takes_the_place_of_one_on_the_card_under_the_margin() {
        let limit = 90_532;
        let floor = margin_threshold_mb(limit);
        let room = |margin| Room {
            margin_mb: margin,
            available_mb: 15_546,
            total_mb: 62_874,
            committed_mb: limit - margin,
            limit_mb: limit,
            job_limit_mb: 0,
        };
        let block = |margin, instead| room(margin).pc_block(8 * MB, 8 * MB, instead);
        assert_eq!(block(3_550, Instead::Nothing), None);
        for instead in [Instead::CardWithRoom, Instead::FullCard] {
            assert_eq!(block(3_550, instead), Some(8 * MB));
            assert_eq!([block(8, instead), block(7, instead)], [Some(8 * MB), None], "the heap itself must fit");
            assert_eq!(room(floor + 128).pc_block(128 * MB, 32 * MB, instead), Some(128 * MB));
            assert_eq!(room(3_550).pc_block(128 * MB, 32 * MB, instead), Some(32 * MB), "no larger than it must be");
            assert_eq!(Room::UNKNOWN.pc_block(8 * MB, 8 * MB, instead), Some(8 * MB));
        }
    }

    #[test]
    fn past_the_ceiling_of_the_card_only_the_last_of_the_ram_is_kept() {
        let healthy = |available| Room {
            margin_mb: 16_571,
            available_mb: available,
            total_mb: 16_068,
            committed_mb: 35_500 - 16_571,
            limit_mb: 35_500,
            job_limit_mb: 0,
        };
        let block = |available, instead| healthy(available).pc_block(8 * MB, 8 * MB, instead);
        assert_eq!([block(2_056, Instead::CardWithRoom), block(2_055, Instead::CardWithRoom)], [Some(8 * MB), None]);
        assert_eq!([block(984, Instead::Nothing), block(984, Instead::CardWithRoom)], [None; 2]);
        assert_eq!([block(984, Instead::FullCard), block(520, Instead::FullCard)], [Some(8 * MB); 2]);
        assert_eq!(block(519, Instead::FullCard), None);
    }

    #[test]
    fn the_card_is_looked_at_only_when_the_switch_asks_for_it() {
        assert_eq!(instead_for(false, || unreachable!()), Instead::Nothing);
        assert_eq!(
            [instead_for(true, || true), instead_for(true, || false)],
            [Instead::CardWithRoom, Instead::FullCard]
        );
    }

    #[test]
    fn a_copy_heap_is_small_only_when_the_game_waits_on_a_pressed_pc() {
        assert_eq!(copies_for(true, true, true, HEAP), MOST);
        assert_eq!(copies_for(true, true, true, 16 * MB), 16 * MB);
        assert_eq!(copies_for(true, true, false, HEAP), HEAP, "one is made ahead beside it");
        assert_eq!(copies_for(true, false, true, HEAP), HEAP, "a heap on the card");
        assert_eq!(copies_for(false, true, true, HEAP), HEAP);
        for kind in [Kind::Card, Kind::CardTilesFixed, Kind::CardGeometryTiles, Kind::PcTiles] {
            assert_eq!(copies(kind, HEAP), HEAP);
        }
    }

    #[test]
    fn small_tile_heaps_keep_four_empty_ones() {
        assert_eq!([spares_for(true, true), spares_for(false, true), spares_for(true, false)], [4, 1, 1]);
        for kind in [Kind::Card, Kind::Upload, Kind::CardTilesFixed, Kind::CardGeometryTiles] {
            assert_eq!(spares(kind as usize), 1);
        }
        let keep = spares_for(true, true);
        let mut pool = Pool::<u8>::EMPTY;
        let heaps: Vec<usize> = (0..6).map(|h| pool.install(h, 8 * MB, 8 * MB)).collect();
        let released = heaps.iter().filter(|&&h| pool.put_keeping(h, 0, 8 * MB, || 0, keep).is_some()).count();
        assert_eq!((released, pool.held()), (2, (4, 32 * MB, 4, 32 * MB)));
        assert_eq!(pool.idle_spares_past(10_000, 10_000, crate::memory::heaps::pool::Keep::NONE).len(), 4, "a short PC takes them back once idle");
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(switch_on(None) && switch_on(Some("1")) && !switch_on(Some(" 0 ")));
    }
}
