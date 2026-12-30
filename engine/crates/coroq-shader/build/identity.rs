// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::adapter::{self, Files, Maker};
use super::key::{self, Parts};

pub type Digest = [u8; 32];

pub struct Identities {
    pub common: Digest,
    pub amd: Digest,
    pub intel: Digest,
    pub emulated: Digest,
    pub mesh_fold: Digest,
}

pub fn of(files: &Files, parts: &Parts, tests_in_key: bool, makers: &[Maker<'_>; 3]) -> Result<Identities, Vec<String>> {
    let [nvidia, amd, intel] = makers;
    let split = !tests_in_key && parts.unsure.is_none();
    let mut lost = Vec::new();
    let mut shared = files.clone();
    if split {
        lost.extend(adapter::without_emulation(&mut shared));
        lost.extend(adapter::without_mesh_fold(&mut shared));
    }
    let mut without = |others: [&Maker<'_>; 2]| {
        let mut own = shared.clone();
        for maker in others.into_iter().filter(|_| split) {
            for why in adapter::without(&mut own, maker) {
                let why = format!("{} cards: {why}", maker.cards);
                if !lost.contains(&why) {
                    lost.push(why);
                }
            }
        }
        key::digest(&own, parts)
    };
    let made = Identities {
        common: without([amd, intel]),
        amd: without([nvidia, intel]),
        intel: without([nvidia, amd]),
        emulated: key::digest(&adapter::emulation(files), parts),
        mesh_fold: key::digest(&adapter::mesh_fold(files), parts),
    };
    if lost.is_empty() { Ok(made) } else { Err(lost) }
}
