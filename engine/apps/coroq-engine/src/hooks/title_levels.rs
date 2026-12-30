// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use coroq_hle::settings::levels::{self, SWITCH};

use super::title_has;

mod decals;
mod far_shadows;
mod full_water_reflections;
mod fur;
mod grass;
mod imposters;
mod long_shadows;
mod relief;
mod screen_occlusion;
mod skin;
mod sun_screen;
mod textures;
mod water;
mod water_lighting;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

type Part = (&'static str, unsafe fn(usize) -> Result<(), String>, fn(usize));

const PARTS: [Part; 14] = [
    ("textures of people, vehicles and weapons", textures::place, textures::applied),
    ("distance of the grass", grass::place, grass::applied),
    ("water's reflections of the screen", water::place, water::applied),
    ("long shadows", long_shadows::place, long_shadows::applied),
    ("distance of the decals", decals::place, decals::applied),
    ("detail of the imposters", imposters::place, imposters::applied),
    ("layers of the fur", fur::place, |_| {}),
    ("small shadows of the sun", sun_screen::place, |_| {}),
    ("sun shadows from far away", far_shadows::place, far_shadows::applied),
    ("occlusion worked out on the screen", screen_occlusion::place, screen_occlusion::applied),
    ("light inside the water", water_lighting::place, water_lighting::applied),
    ("light in the skin", skin::place, skin::applied),
    ("water's reflections at full size", full_water_reflections::place, full_water_reflections::applied),
    ("relief of the surfaces", |_| Ok(()), relief::applied),
];

static PLACED: AtomicU32 = AtomicU32::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);

struct Cell(AtomicU32);

impl Cell {
    const fn of(bits: u32) -> Self {
        Self(AtomicU32::new(bits))
    }

    const fn holding(value: f32) -> Self {
        Self::of(value.to_bits())
    }

    fn at(&'static self) -> usize {
        self.0.as_ptr() as usize
    }

    fn put(&self, bits: u32) {
        self.0.store(bits, Relaxed);
    }

    fn set(&self, value: f32) {
        self.put(value.to_bits());
    }
}

fn through(steps: &[(&[u8], usize)]) -> Vec<u8> {
    const PUSH_RAX: u8 = 0x50;
    const MOV_RAX: [u8; 2] = [0x48, 0xB8];
    const POP_RAX_RET: [u8; 2] = [0x58, 0xC3];
    let mut code = vec![PUSH_RAX];
    for (at_rax, address) in steps {
        code.extend(MOV_RAX);
        code.extend(address.to_le_bytes());
        code.extend(*at_rax);
    }
    code.extend(POP_RAX_RET);
    code
}

unsafe fn instead_of(at: usize, code: &[u8], steps: &[(&[u8], usize)]) -> Result<(), String> {
    unsafe { coroq_loader::call_stub(at, code, &through(steps)) }.map_err(|e| e.to_string())
}

pub(super) fn reflections_made_again(lists_apart: bool) {
    full_water_reflections::at_reset(lists_apart);
}

pub(super) fn applied() {
    let (placed, base) = (PLACED.load(Relaxed), BASE.load(Relaxed));
    for (at, (_, _, applied)) in PARTS.iter().enumerate() {
        if placed & 1 << at != 0 {
            applied(base);
        }
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "it stays as the title has it";
    if !levels::on() {
        tracing::info!("levels the engine makes: none ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("levels the engine makes: the title's code is not known for this build, none is placed");
        return;
    }
    BASE.store(base, Relaxed);
    let mut placed = 0;
    for (at, (what, place, _)) in PARTS.iter().enumerate() {
        match unsafe { place(base) } {
            Ok(()) => placed |= 1 << at,
            Err(why) => tracing::warn!("levels the engine makes: {what}: {why}: {WITHOUT} ({SWITCH})"),
        }
    }
    PLACED.store(placed, Relaxed);
    let names: Vec<_> = PARTS.iter().enumerate().filter(|(at, _)| placed & 1 << at != 0).map(|(_, (what, ..))| *what).collect();
    tracing::info!("levels the engine makes, once one is chosen: {} ({SWITCH}=0: none)", names.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stub_leaves_the_registers_it_borrows_as_they_were() {
        static ONE: Cell = Cell::holding(3.0);
        const LOAD: [u8; 4] = [0xC5, 0xFA, 0x10, 0x00];
        let code = through(&[(&LOAD, ONE.at())]);
        let whole = [&[0x48, 0x89, 0xC8, 0xE8, 1, 0, 0, 0, 0xC3][..], &code].concat();
        let run: extern "system" fn(u64) -> u64 =
            unsafe { std::mem::transmute(super::super::title_image::runnable(&whole)) };
        assert_eq!(run(0x1234_5678_9ABC_DEF0), 0x1234_5678_9ABC_DEF0);
    }
}
