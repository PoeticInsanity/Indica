// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::Command;

use super::super::Vendor;
use super::super::key::{LATER_SWITCHES, hex};
use super::super::lower::set_host_max_wave;
use super::super::profile::TEST_VENDOR;
use super::super::whole_wires;
use super::*;
use crate::native::{HwStage, MeshIo, NativeProgram, StageIo};

const CHILD: &str = "COROQ_TEST_LATER_SWITCH";
const SECOND_TARGET_ALONE: u32 = 0xF0;

enum Changed {
    Listed(u64),
    Rewritten(&'static Code),
    Read(StageIo),
}

fn a_program_changed_by(switch: &str) -> Option<Changed> {
    use Changed::{Listed, Read, Rewritten};
    let mesh = MeshIo {
        outputs: Vec::new(),
        clip_cntl: 0,
        threads: 128,
        max_vertices: 128,
        max_primitives: 128,
        topology: 2,
        lds_bytes: 0,
    };
    let pixel = StageIo::Ps { inputs: Vec::new(), input_addr: 0, db_shader_control: 0, patches: Vec::new() };
    let slots = WHOLE.iter().find(|e| e.1 == Rule::LocalWaves).expect("a program run by local waves");
    Some(match switch {
        "COROQ_BOUNDED_SCALAR_READS" => Listed(BOUNDED_SCALAR_READS[0]),
        "COROQ_COMPACT_EXPORTS" => Read(pixel),
        "COROQ_CUBE_ARRAYS" => Listed(CUBE_ARRAYS[0].0),
        "COROQ_EARLY_LEAF_KILLS" => Rewritten(&EARLY_LEAF_KILLS[0]),
        "COROQ_GI_LOW_HISTORY" => Rewritten(&GI_LOW_HISTORY[0]),
        "COROQ_HAIR_SHADOWS_WIDE" => Listed(HAIR_SHADOWS[0]),
        "COROQ_HALVES_MEET" => Listed(HALVES_MEET[0].0),
        "COROQ_LAMP_SHADOW_FENCE" => Listed(LAMP_SHADOWS[0]),
        "COROQ_LANE_SLOTS" => Listed(slots.0),
        "COROQ_LIGHT_WORDS_SHARED" => Listed(LIGHT_WORDS[0].0),
        "COROQ_LOCAL_WAVE_BODY" => Listed(LOCAL_WAVE_BODY[0].0),
        "COROQ_MESH_FOLD" | "COROQ_MESH_FOLD_FORKS" | "COROQ_MESH_KEEP" => Read(StageIo::Ms(mesh)),
        "COROQ_PLAIN_PRODUCTS" => Listed(PLAIN.programs[0]),
        "COROQ_RAY_ID_READS" => Listed(RAY_ID_READS[0].0),
        "COROQ_SHADOW_ATLAS_ORDER" => Rewritten(&SHADOW_ATLAS[0]),
        "COROQ_SUBMERGED_VOLUME_COLUMNS" => Listed(SUBMERGED_VOLUME_COLUMNS),
        "COROQ_SUN_TILE_PACK" => Rewritten(&SUN_TILE_PACK[0]),
        "COROQ_SURFACE_RELIEF" => Listed(SURFACE_RELIEF[0].0),
        "COROQ_WHOLE_WIRES" => Rewritten(&whole_wires::RULES[0]),
        "COROQ_WIDE_TILES" => Rewritten(&WIDE_TILES[0].code),
        _ => return None,
    })
}

fn rules_of(program: Changed) -> String {
    let (hash, code, io) = match program {
        Changed::Listed(hash) => (hash, None, None),
        Changed::Rewritten(code) => (0, Some((code.len, code.fnv)), None),
        Changed::Read(io) => (0, None, Some(io)),
    };
    let decoded = io.map(|io| {
        let stage = if matches!(io, StageIo::Ms(_)) { HwStage::Ms } else { HwStage::Ps };
        let (layout, used, code) = (Vec::new(), Vec::new(), Vec::new());
        let program = NativeProgram { stage, wave64: false, vgprs: 1, layout, used, io, code };
        Decoded { program, cb_shader_mask: SECOND_TARGET_ALONE }
    });
    hex(&ruled(Feed(blake3::Hasher::new()), false, hash, code, Rules::default(), &decoded))
}

fn rules_with(switch: &str, value: &str) -> String {
    let name = concat!(module_path!(), "::two_values_of_a_later_switch_never_share_a_program");
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command.args(["--exact", name.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"]);
    for other in LATER_SWITCHES.iter().chain(crate::SWITCHES) {
        command.env_remove(other);
    }
    let output = command.env(CHILD, switch).env(switch, value).output().expect("a process");
    let said = String::from_utf8_lossy(&output.stdout);
    let rules = said.lines().find_map(|line| line.split_once("its rules are ")).map(|(_, rules)| rules.to_owned());
    rules.unwrap_or_else(|| panic!("{switch}={value}: {said}\n{}", String::from_utf8_lossy(&output.stderr)))
}

#[test]
fn two_values_of_a_later_switch_never_share_a_program() {
    if let Ok(switch) = std::env::var(CHILD) {
        TEST_VENDOR.set(Some(Vendor::Nvidia));
        set_host_max_wave(32);
        whole_wires::set_host_conservative(false);
        let program = a_program_changed_by(&switch).expect("a program");
        println!("\nits rules are {}", rules_of(program));
        return;
    }
    let unnamed: Vec<_> = LATER_SWITCHES.iter().filter(|switch| a_program_changed_by(switch).is_none()).collect();
    assert!(unnamed.is_empty(), "no program has {unnamed:?} in its key: their place is in `SWITCHES`");
    let shared: Vec<_> = LATER_SWITCHES.iter().filter(|switch| rules_with(switch, "0") == rules_with(switch, "1")).collect();
    assert!(shared.is_empty(), "a program has one key with {shared:?} at 0 and at 1");
}
