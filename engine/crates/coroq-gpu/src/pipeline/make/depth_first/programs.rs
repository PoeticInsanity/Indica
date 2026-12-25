// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::native::StageIo;
use coroq_shader::{Container, FourCC, HwStage};

use super::super::super::Shader;
use super::super::super::host::Stage;
use super::state::word;

const EXPORTS_DEPTH: u32 = 0b111;
const KILLS: u32 = 1 << 6;
const EXPORTS_COVERAGE: u32 = 1 << 8;
const DEPTH_FIRST_BY_ORDER: u32 = 1 << 12;

const TARGET: u32 = 64;
const ROW: usize = 8;

fn follows_its_pixels(control: u32, quad: bool) -> Result<(), &'static str> {
    if control & (EXPORTS_DEPTH | EXPORTS_COVERAGE) != 0 {
        return Err("its program says the depth, the stencil or the samples");
    }
    if control & DEPTH_FIRST_BY_ORDER != 0 && (quad || control & KILLS != 0) {
        return Err("its program leaves pixels out behind their depth");
    }
    Ok(())
}

fn control(pixel: &Shader) -> Option<u32> {
    let container = Container::parse(&pixel.container).ok()?;
    let programs = coroq_shader::native_programs(container.part(FourCC::DXIL)?.data).ok()?;
    programs.iter().find_map(|program| match (program.stage, &program.io) {
        (HwStage::Ps, StageIo::Ps { db_shader_control, .. }) => Some(*db_shader_control),
        _ => None,
    })
}

fn exported(signature: &[u8]) -> Result<u32, &'static str> {
    const UNREAD: &str = "what its program writes is not read";
    let [count, first] = [0, 1].map(|n| word(signature, n));
    let (count, first) = count.zip(first).filter(|(_, first)| first % 4 == 0).ok_or(UNREAD)?;
    (0..count.min(64) as usize).try_fold(0, |all, n| {
        let of = |field: usize| word(signature, first as usize / 4 + ROW * n + field).ok_or(UNREAD);
        match (of(3)?, of(5)?) {
            (TARGET, target @ 0..8) => Ok(all | (of(6)? & 15) << (4 * target)),
            _ => Err("its program writes more than colours"),
        }
    })
}

pub(super) fn writes([first, pixel]: [&Stage; 2]) -> Result<u32, &'static str> {
    for stage in [first, pixel] {
        let translated = stage.translated();
        if translated.replaced {
            return Err("one of its programs is ours");
        }
        let stores = [translated.stores, translated.stores_by_address, translated.stores_images, !stage.root_uavs.is_empty()];
        if stores.contains(&true) || !stage.promoted_table_uavs.is_empty() || stage.promoted_uav_bundle.is_some() {
            return Err("one of its programs writes memory");
        }
    }
    follows_its_pixels(control(&pixel.shader).ok_or("its program does not say what it does")?, pixel.quad)?;
    let code = pixel.shader.code(pixel.quad, pixel.lean).ok_or("its program is not there")?;
    let container = Container::parse(&code).map_err(|_| "its program is not read")?;
    exported(container.part(FourCC::OSG1).ok_or("its program says no output")?.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature(rows: &[(u32, u32, u8)]) -> Vec<u8> {
        let head = [rows.len() as u32, 8];
        let row = |&(system, target, mask): &(u32, u32, u8)| [0, 0, target, system, 3, target, u32::from(mask), 0];
        head.into_iter().chain(rows.iter().flat_map(row)).flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn a_program_writes_the_channels_its_outputs_name() {
        assert_eq!(exported(&signature(&[(TARGET, 0, 15), (TARGET, 1, 15), (TARGET, 2, 3)])), Ok(0x3ff));
        assert_eq!(exported(&signature(&[(TARGET, 2, 0xf7)])), Ok(0x700), "what it never writes is told in the next byte");
        assert_eq!(exported(&signature(&[])), Ok(0));
        for more in [65, 66, 69] {
            assert!(exported(&signature(&[(TARGET, 0, 15), (more, u32::MAX, 1)])).is_err());
        }
        let cut = signature(&[(TARGET, 0, 15), (TARGET, 1, 15)]);
        assert!(exported(&cut[..cut.len() - 12]).is_err() && exported(&[]).is_err());
    }

    #[test]
    fn a_program_that_leaves_pixels_out_behind_their_depth_is_left_as_it_is() {
        assert!(follows_its_pixels(KILLS, false).is_ok() && follows_its_pixels(KILLS, true).is_ok());
        assert!(follows_its_pixels(DEPTH_FIRST_BY_ORDER, false).is_ok());
        assert!(follows_its_pixels(DEPTH_FIRST_BY_ORDER | KILLS, false).is_err());
        assert!(follows_its_pixels(DEPTH_FIRST_BY_ORDER, true).is_err());
        assert!([1, 2, 4, EXPORTS_COVERAGE].iter().all(|&more| follows_its_pixels(KILLS | more, false).is_err()));
    }
}
