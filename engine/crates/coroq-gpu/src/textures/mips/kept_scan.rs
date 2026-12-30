// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use super::{Name, Store, recent};
use crate::diag::turns::Turns;
use crate::textures::heap;

static TURNS: Turns = Turns::of("COROQ_MIP_SCAN_LEAN");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scan {
    ByTexture,
    ByPass,
    Beside,
}

fn scan() -> Scan {
    static SCAN: OnceLock<Scan> = OnceLock::new();
    *SCAN.get_or_init(|| {
        let scan = parse(std::env::var("COROQ_MIP_SCAN_LEAN").ok().as_deref());
        tracing::info!(
            ?scan,
            "mip handles: the passes over the kept textures find the heap of each {} (COROQ_MIP_SCAN_LEAN: 0, looked up \
             once a texture; 1, once a pass; unset, written beside it when it is kept)",
            match scan {
                Scan::ByTexture => "by a look-up for each",
                Scan::ByPass => "by one look-up a pass, the evacuation reading only the handles of the heap it empties",
                Scan::Beside => "beside it, the evacuation reading only the handles of the heap it empties",
            }
        );
        scan
    })
}

fn parse(value: Option<&str>) -> Scan {
    match value.map(str::trim) {
        Some("0") => Scan::ByTexture,
        Some("1") => Scan::ByPass,
        _ => Scan::Beside,
    }
}

pub(super) fn on() -> bool {
    scan() != Scan::ByTexture
}

#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub(super) name: Name,
    pub(super) at: Instant,
    pub(super) moment: u64,
    pub(super) bytes: u64,
    pub(super) returned: bool,
    piece: Option<(usize, u64)>,
}

impl Kept {
    pub(super) fn now(name: Name, made: Option<&ID3D12Resource>, bytes: u64, returned: bool) -> Kept {
        let piece = made.and_then(heap::piece_of);
        Kept { name, at: Instant::now(), moment: crate::host::moment(), bytes, returned, piece }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeptPiece {
    pub(super) since: u64,
    pub(super) moment: u64,
    pub(super) recent: bool,
    pub(super) piece: Option<(usize, u64)>,
}

impl Store {
    pub(super) fn kept_pieces(&self) -> Vec<KeptPiece> {
        let scan = if scan() == Scan::Beside && !TURNS.on() { Scan::ByPass } else { scan() };
        self.pieces_by(scan, Instant::now())
    }

    pub(super) fn pieces_by(&self, scan: Scan, now: Instant) -> Vec<KeptPiece> {
        let made = |k: &Kept| self.by_name.get(&k.name).and_then(|s| s.hosted.made());
        let pieces: Vec<Option<(usize, u64)>> = match scan {
            Scan::ByTexture => self.kept.values().map(|k| made(k).and_then(heap::piece_of)).collect(),
            Scan::ByPass => {
                let textures: Vec<usize> = self.kept.values().map(|k| made(k).map_or(0, |t| t.as_raw() as usize)).collect();
                heap::pieces_of(&textures)
            }
            Scan::Beside => self.kept.values().map(|k| k.piece.or_else(|| made(k).and_then(heap::piece_of))).collect(),
        };
        let time = recent::time();
        let recent = |k: &Kept| now.saturating_duration_since(k.at) < time;
        let of = |((&since, k), piece): ((&u64, &Kept), _)| KeptPiece { since, moment: k.moment, recent: recent(k), piece };
        self.kept.iter().zip(pieces).map(of).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::textures::events::{Hosted, Maker, handle_shape};

    #[test]
    fn the_switch_goes_back_a_step_at_a_time() {
        let asked = [None, Some(""), Some(" 1 "), Some("0"), Some("2")].map(parse);
        assert_eq!(asked, [Scan::Beside, Scan::Beside, Scan::ByPass, Scan::ByTexture, Scan::Beside]);
    }

    #[test]
    fn the_heap_written_beside_a_kept_texture_is_the_one_a_look_up_finds() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "the_heap_written_beside_a_kept_texture_is_the_one_a_look_up_finds", true);
        }
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let key = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
        let shape = handle_shape(&key, 0).expect("a shape");
        let textures: Vec<Arc<Hosted>> = (0..5).map(|_| Hosted::for_handle(&shape).expect("a texture")).collect();
        let name = |path| Name { path, index: 0, first: 0 };
        let mut store = Store::default();
        let keep = |store: &mut Store, path: usize| {
            store.release_with(name(path as u32), &textures[path], || Some(64 << 10), |_| {}, false);
        };
        for (path, texture) in textures.iter().enumerate() {
            assert!(path == 3 || texture.texture(Maker::Thread).is_some());
            assert!(store.enter(name(path as u32), key, texture));
            keep(&mut store, path);
        }
        let told = |store: &Store| {
            let now = Instant::now();
            let [beside, by_pass, by_texture] = [Scan::Beside, Scan::ByPass, Scan::ByTexture].map(|scan| store.pieces_by(scan, now));
            assert_eq!((&beside, &beside), (&by_pass, &by_texture));
            beside.iter().map(|k| (k.since, k.recent, k.piece.is_some())).collect::<Vec<_>>()
        };
        let kept = |since, placed| (since, true, placed);
        assert_eq!(told(&store), [kept(1, true), kept(2, true), kept(3, true), kept(4, false), kept(5, true)]);
        assert!(textures[3].texture(Maker::Thread).is_some());
        assert_eq!(told(&store)[3], kept(4, true), "made after it was kept");
        assert!(store.find(name(1), &key, 0).is_some());
        assert_eq!(told(&store), [kept(1, true), kept(3, true), kept(4, true), kept(5, true)]);
        keep(&mut store, 1);
        store.kept.get_mut(&1).unwrap().at -= recent::USUAL;
        assert_eq!(told(&store), [(1, false, true), kept(3, true), kept(4, true), kept(5, true), kept(6, true)]);
        assert_eq!(store.drop_kept(3, 1), Some(64 << 10));
        assert_eq!((told(&store).len(), store.kept_bytes), (4, 4 * (64 << 10)));
        let pieces = store.pieces_by(Scan::Beside, Instant::now());
        assert_eq!(pieces[0].piece, heap::piece_of(textures[0].made().unwrap()));
    }
}
