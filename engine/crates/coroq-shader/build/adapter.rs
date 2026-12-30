// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

pub type Files = BTreeMap<String, String>;

type Lines<'a> = &'a [(&'a str, &'a str)];

#[derive(Clone, Copy)]
pub struct Maker<'a> {
    pub cards: &'a str,
    pub lines: Lines<'a>,
    pub files: &'a [&'a str],
}

pub const NVIDIA: Maker<'static> =
    Maker { cards: "NVIDIA", lines: NVIDIA_LINES, files: &["emit/bitcode/opt/own_lights.rs"] };

pub const AMD: Maker<'static> = Maker {
    cards: "AMD",
    lines: AMD_LINES,
    files: &[
        "emit/amd.rs",
        "emit/bitcode/amd.rs",
        "emit/bitcode/opt/lane_reads.rs",
        "emit/bitcode/opt/nests.rs",
        "emit/bitcode/opt/place.rs",
        "emit/rdna.rs",
    ],
};

pub const INTEL: Maker<'static> = Maker { cards: "Intel", lines: INTEL_LINES, files: &["emit/intel.rs"] };

pub const MAKERS: [Maker<'static>; 3] = [NVIDIA, AMD, INTEL];

const NVIDIA_LINES: Lines<'static> = &[
    ("emit/bitcode/opt.rs", "pub(crate) mod own_lights;"),
    (
        "emit/bitcode/opt.rs",
        "if wave32 && passes & (FOLD | DEAD) == (FOLD | DEAD) && own_lights::own_lights_on() && self.own_lights() {
            self.rounds(passes, branches, wave32);
            self.more_blocks(passes);
        }",
    ),
    ("emit/lower.rs", "_ => vendor != super::Vendor::Nvidia,"),
    (
        "emit/lower.rs",
        "let on = || *ON.get_or_init(|| !std::env::var(LISTED_SHIFTS).is_ok_and(|value| value.trim() == \"0\"));",
    ),
];

const AMD_LINES: Lines<'static> = &[
    ("emit/bitcode.rs", "pub(super) mod amd;"),
    ("emit/mod.rs", "mod amd;"),
    (
        "emit/mod.rs",
        "pub use amd::{
    AmdProfile, Generation, Kills, amd_profile, amd_sources, lane_bits_stay, listed_kills, places_values,
    set_amd_profile, whole_lane_reads, whole_waves, with_drops_masked,
};",
    ),
    (
        "emit/mod.rs",
        "(KillExits::Auto, Vendor::Amd) if amd_profile().leave() => KillForm::Leave,",
    ),
    (
        "emit/mod.rs",
        "let apart = amd::kills_apart(by_hash::hash(c));
    let stays = apart.is_some();
    if apart == Some(amd::Kills::Leave) && !structure::live_quad_sources(p).is_empty() {
        fired(\"AMD-KILLS-LEAVE\");
        return structure::without_live_quads(|| translate_structured(c, native, p));
    }",
    ),
    ("emit/mod.rs", " || amd::asks_at_entry(hash)"),
    ("emit/bitcode/opt.rs", "pub(crate) mod lane_reads;"),
    ("emit/bitcode/opt.rs", "mod nests;"),
    ("emit/bitcode/opt.rs", "mod place;"),
    ("emit/bitcode/opt.rs", "Within(usize, Box<Key>),"),
    ("emit/bitcode/opt.rs", "let bits_stay = crate::emit::lane_bits_stay();"),
    (
        "emit/bitcode/opt.rs",
        "let key = if bits_stay && self.lane_bit(i) { Key::Within(b, Box::new(key)) } else { key };",
    ),
    (
        "emit/shader.rs",
        "if super::amd::mask_drops(&mut self) {
            passes |= super::bitcode::opt::DEAD;
        }",
    ),
    (
        "emit/shader.rs",
        "if self.threads.is_some() && self.mesh.is_none() && super::places_values() {
                self.m.place_values(passes);
            }",
    ),
    (
        "emit/shader.rs",
        "if let Some(wide) = super::amd::nests_joins(self.threads.is_some() && self.mesh.is_none())
            && self.m.nest_joins(wide) > 0
        {
            super::fired(\"MV-NEST-JOINS\");
        }",
    ),
    (
        "emit/shader.rs",
        "let nonuniform = super::amd::nonuniform_index(index, nonuniform);",
    ),
    (
        "emit/shader.rs",
        "let index = if super::amd_profile().scalar() {
            super::amd::heap_index(self, block, index, sampler, nonuniform)
        } else {
            index
        };",
    ),
    (
        "emit/shader.rs",
        "if super::amd_profile().dimensions() && self.m.guard_buffer_dimensions() {
            self.flags |= flags::WAVE_OPS;
        }",
    ),
    (
        "emit/shader.rs",
        "if super::whole_lane_reads() && self.m.whole_lane_reads() > 0 {
            super::fired(\"AMD-WHOLE-LANE-READS\");
        }",
    ),
    (
        "emit/shader.rs",
        "let coherent = super::amd_profile().coherent() && super::amd::cohere(&mut self);",
    ),
    (
        "emit/shader.rs",
        "let ops = if coherent { super::amd::root_flags(&mut self, ops) } else { ops };",
    ),
    (
        "emit/lower.rs",
        "#[path = \"rdna.rs\"]
mod rdna;",
    ),
    (
        "emit/lower.rs",
        "if wave == 64 && super::host_vendor() == super::Vendor::Amd && super::amd::keeps_whole_waves(group) {
                s.wave_size = Some(64);
            }",
    ),
    (
        "emit/lower.rs",
        "if rdna::takes(rdna::MAX_MIN) {
            return self.binary(if max { 35 } else { 36 }, a, b);
        }",
    ),
    (
        "emit/lower.rs",
        "if let Some(r) = self.rdna_med3(a, b, third) {
            return r;
        }",
    ),
    (
        "emit/lower.rs",
        "if rdna::takes(rdna::FRACT) && below_one == f32::from_bits(0x3F7F_FFFF) {
            return r;
        }",
    ),
    (
        "emit/lower.rs",
        "if let Some(r) = self.rdna_legacy(a, b) {
            return r;
        }",
    ),
];

const INTEL_LINES: Lines<'static> = &[
    (
        "emit/mod.rs",
        "pub use lower::intel::{
    IntelProfile, VIEW_INT32, VIEW_INTEGER, VIEW_SIGNED, intel_profile, intel_sources, set_intel_profile,
    with_intel_profile,
};",
    ),
    (
        "emit/lower.rs",
        "#[path = \"intel.rs\"]
pub(super) mod intel;",
    ),
    (
        "emit/lower.rs",
        "if let Some(r) = intel::atomic(self, (site, src), guard, op, (h, off), (&vals, old))? {
                if returns {
                    self.write(inst, Reg::V(reg), r, None);
                }
                return Ok(());
            }",
    ),
    (
        "emit/lower.rs",
        "if let Some(r) = intel::perm_bytes(self, a, b, sel) {
                    return Ok(r);
                }",
    ),
    (
        "emit/lower.rs",
        "if let Some(r) = intel::median(self, a, b, third) {
            return r;
        }",
    ),
    (
        "emit/lower.rs",
        r#"if op == "umax"
                && wide
                && let Some(old) = intel::texel_max(self, (site, src), guard, kind, &cs, &vals, cache.glc)?
            {
                for (value, to) in old.into_iter().zip(reg..) {
                    self.write(inst, Reg::V(to), value, None);
                }
                return Ok(());
            }"#,
    ),
];

const EMULATION_LINES: Lines<'static> = &[
    ("emit/mod.rs", "pub mod emulated;"),
    ("emit/mod.rs", "emulated::of_waves(native.wave64);"),
    ("emit/bitcode.rs", "pub(super) mod emulated;"),
    ("emit/bitcode.rs", "round_limits: Vec<u32>,"),
    ("emit/lower.rs", "self.s.m.mark_round_limit(over);"),
    ("emit/shader.rs", "super::emulated::rewrite(&mut self);"),
    ("emit/key.rs", "|| super::emulated::scoped()"),
    ("emit/by_hash.rs", "any |= super::emulated::feed(&mut f, &c);"),
];

const EMULATION: &[&str] = &[
    "emit/emulated.rs",
    "emit/bitcode/emulated.rs",
    "emit/bitcode/emulated/exchanges.rs",
    "emit/bitcode/emulated/lanes.rs",
    "emit/bitcode/emulated/votes.rs",
    "emit/bitcode/emulated/weights.rs",
];
const EMULATION_TESTS: [&str; 5] = [
    "emit/emulated/drawable.rs",
    "emit/emulated/probe.rs",
    "emit/emulated/samples.rs",
    "emit/bitcode/emulated/alone.rs",
    "emit/bitcode/emulated/bare.rs",
];

const MESH_FOLD_LINES: Lines<'static> = &[
    ("emit/mod.rs", "pub mod mesh_fold;"),
    ("emit/bitcode.rs", "pub(super) mod mesh_fold;"),
    ("emit/shader.rs", "super::mesh_fold::apply(&mut self, passes);"),
    ("emit/key.rs", "\"COROQ_MESH_FOLD\","),
    ("emit/key.rs", "\"COROQ_MESH_FOLD_FORKS\","),
    ("emit/key.rs", "\"COROQ_MESH_KEEP\","),
    ("emit/key.rs", "|| super::mesh_fold::held()"),
    ("emit/by_hash.rs", "any |= super::mesh_fold::feed(decoded.as_ref(), &mut f);"),
    ("emit/lower.rs", "let folding = super::mesh_fold::Fallback::new();"),
    ("emit/lower.rs", "Ok(_) if folding.again() => {}"),
    (
        "emit/lower.rs",
        "Fields::Sopp { imm }
                if name == \"s_sendmsg\" && imm & 0xF == GS_ALLOC_REQ && super::mesh_fold::wants_request(&self.s) =>
            {
                if let Some(Ok(word)) = inst.read(Reg::S(crate::ir::M0)).map(|v| self.i32_of(v)) {
                    super::mesh_fold::request(&mut self.s, self.cur, word);
                }
                Ok(())
            }",
    ),
    (
        "emit/bitcode/interp.rs",
        "#[cfg(feature = \"test-kernels\")]
pub(in crate::emit) mod lanes;",
    ),
];

const MESH_FOLD: &[&str] = &[
    "emit/mesh_fold.rs",
    "emit/bitcode/mesh_fold.rs",
    "emit/bitcode/mesh_fold/keep.rs",
    "emit/bitcode/mesh_fold/keep/flow.rs",
    "emit/bitcode/mesh_fold/keep/reach.rs",
    "emit/bitcode/mesh_fold/keep/shape.rs",
];
const MESH_FOLD_PROBES: &[&str] =
    &["emit/mesh_fold/probe.rs", "emit/bitcode/mesh_fold/probe.rs", "emit/bitcode/interp/lanes.rs"];

fn strip(files: &mut Files, lines: Lines<'_>, modules: &[&str]) -> Vec<String> {
    let mut lost = Vec::new();
    for &(path, line) in lines {
        match files.get_mut(path).filter(|source| source.contains(line)) {
            Some(source) => *source = source.replace(line, ""),
            None => lost.push(format!("{path} no longer holds {line:?}")),
        }
    }
    lost.extend(modules.iter().filter(|&&module| files.remove(module).is_none()).map(|module| format!("{module} is gone")));
    lost
}

pub fn without(files: &mut Files, maker: &Maker<'_>) -> Vec<String> {
    strip(files, maker.lines, maker.files)
}

pub fn without_emulation(files: &mut Files) -> Vec<String> {
    files.retain(|rel, _| !EMULATION_TESTS.contains(&rel.as_str()));
    strip(files, EMULATION_LINES, EMULATION)
}

pub fn without_mesh_fold(files: &mut Files) -> Vec<String> {
    files.retain(|rel, _| !MESH_FOLD_PROBES.contains(&rel.as_str()));
    strip(files, MESH_FOLD_LINES, MESH_FOLD)
}

fn only(files: &Files, modules: &[&str]) -> Files {
    files.iter().filter(|(rel, _)| modules.contains(&rel.as_str())).map(|(rel, text)| (rel.clone(), text.clone())).collect()
}

pub fn emulation(files: &Files) -> Files {
    only(files, EMULATION)
}

pub fn mesh_fold(files: &Files) -> Files {
    only(files, MESH_FOLD)
}
