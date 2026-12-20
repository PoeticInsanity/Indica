// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use super::{LANE_PAIRS, LOCAL_WAVES, CONSOLE_BRANCHES, Lower, Parts, SPLIT_JOINS, all_lane_blocks, host_uses_wave32, made_on, need, split_joins_checked};
use crate::gfx10::{Fields, NULL, Operand};
use crate::io::Input;
use crate::ir::{EXEC, Inst, Program, Reg, Value};
use crate::native::{HwStage, ResourceType, RootType, StageIo, UsedResource};
use crate::resource::{Address, MEMORY, Site, Source};
use crate::structure::{Atom, LaneExit, Structured};

fn is_uniform_scalar_op(inst: &Inst) -> bool {
    match inst.fields {
        Fields::Sop { .. } => matches!(
            inst.name(),
            "s_getpc_b64"
                | "s_mov_b32"
                | "s_movk_i32"
                | "s_cselect_b32"
                | "s_cselect_b64"
                | "s_sext_i32_i8"
                | "s_sext_i32_i16"
                | "s_brev_b32"
                | "s_not_b32"
                | "s_not_b64"
                | "s_add_u32"
                | "s_add_i32"
                | "s_addk_i32"
                | "s_sub_u32"
                | "s_sub_i32"
                | "s_addc_u32"
                | "s_subb_u32"
                | "s_mul_i32"
                | "s_mulk_i32"
                | "s_mul_hi_u32"
                | "s_mul_hi_i32"
                | "s_flbit_i32_b32"
                | "s_flbit_i32"
                | "s_bcnt0_i32_b32"
                | "s_bcnt1_i32_b32"
                | "s_ff1_i32_b32"
                | "s_bcnt0_i32_b64"
                | "s_bcnt1_i32_b64"
                | "s_ff1_i32_b64"
                | "s_bfe_u32"
                | "s_bfe_i32"
                | "s_bfm_b32"
                | "s_bitset0_b32"
                | "s_bitset1_b32"
                | "s_and_b32"
                | "s_or_b32"
                | "s_xor_b32"
                | "s_andn2_b32"
                | "s_orn2_b32"
                | "s_nand_b32"
                | "s_nor_b32"
                | "s_xnor_b32"
                | "s_and_b64"
                | "s_or_b64"
                | "s_xor_b64"
                | "s_andn2_b64"
                | "s_orn2_b64"
                | "s_nand_b64"
                | "s_nor_b64"
                | "s_xnor_b64"
                | "s_lshl_b32"
                | "s_lshr_b32"
                | "s_ashr_i32"
                | "s_lshl_b64"
                | "s_lshr_b64"
                | "s_ashr_i64"
                | "s_lshl1_add_u32"
                | "s_lshl2_add_u32"
                | "s_lshl3_add_u32"
                | "s_lshl4_add_u32"
                | "s_min_u32"
                | "s_max_u32"
                | "s_min_i32"
                | "s_max_i32"
                | "s_abs_i32"
                | "s_bitcmp0_b32"
                | "s_bitcmp1_b32"
                | "s_bitcmp0_b64"
                | "s_bitcmp1_b64"
                | "s_cmp_eq_u64"
                | "s_cmp_lg_u64"
                | "s_cmp_eq_i32"
                | "s_cmp_lg_i32"
                | "s_cmp_gt_i32"
                | "s_cmp_ge_i32"
                | "s_cmp_lt_i32"
                | "s_cmp_le_i32"
                | "s_cmp_eq_u32"
                | "s_cmp_lg_u32"
                | "s_cmp_gt_u32"
                | "s_cmp_ge_u32"
                | "s_cmp_lt_u32"
                | "s_cmp_le_u32"
                | "s_cmpk_eq_i32"
                | "s_cmpk_lg_i32"
                | "s_cmpk_gt_i32"
                | "s_cmpk_ge_i32"
                | "s_cmpk_lt_i32"
                | "s_cmpk_le_i32"
                | "s_cmpk_eq_u32"
                | "s_cmpk_lg_u32"
                | "s_cmpk_gt_u32"
                | "s_cmpk_ge_u32"
                | "s_cmpk_lt_u32"
                | "s_cmpk_le_u32"
        ),
        Fields::Smem { .. } => matches!(
            inst.name(),
            "s_load_dword"
                | "s_load_dwordx2"
                | "s_load_dwordx4"
                | "s_load_dwordx8"
                | "s_load_dwordx16"
                | "s_buffer_load_dword"
                | "s_buffer_load_dwordx2"
                | "s_buffer_load_dwordx4"
                | "s_buffer_load_dwordx8"
                | "s_buffer_load_dwordx16"
        ),
        _ => false,
    }
}

fn is_uniform_valu_op(inst: &Inst) -> bool {
    let Fields::Valu(v) = &inst.fields else {
        return false;
    };
    if v.dpp.is_some()
        || v.sdwa.is_some()
        || v.carry.is_some()
        || (v.opsel & 8) != 0
        || !matches!(v.dst, Some(Operand::Vector { .. }))
    {
        return false;
    }
    matches!(
        inst.name(),
        "v_mov_b32"
            | "v_add_f32"
            | "v_sub_f32"
            | "v_subrev_f32"
            | "v_mul_f32"
            | "v_mul_legacy_f32"
            | "v_rcp_f32"
            | "v_rcp_iflag_f32"
            | "v_rsq_f32"
            | "v_sqrt_f32"
            | "v_exp_f32"
            | "v_log_f32"
            | "v_sin_f32"
            | "v_cos_f32"
            | "v_ldexp_f32"
            | "v_max_f32"
            | "v_min_f32"
            | "v_min3_f32"
            | "v_max3_f32"
            | "v_med3_f32"
            | "v_fma_f32"
            | "v_mad_f32"
            | "v_mad_legacy_f32"
            | "v_madmk_f32"
            | "v_madak_f32"
            | "v_fmamk_f32"
            | "v_fmaak_f32"
            | "v_fma_mix_f32"
            | "v_floor_f32"
            | "v_trunc_f32"
            | "v_rndne_f32"
            | "v_ceil_f32"
            | "v_fract_f32"
            | "v_frexp_exp_i32_f32"
            | "v_frexp_mant_f32"
            | "v_cvt_f32_u32"
            | "v_cvt_f32_i32"
            | "v_cvt_u32_f32"
            | "v_cvt_i32_f32"
            | "v_cvt_rpi_i32_f32"
            | "v_cvt_flr_i32_f32"
            | "v_cvt_f32_f16"
            | "v_cvt_f32_ubyte0"
            | "v_cvt_f32_ubyte1"
            | "v_cvt_f32_ubyte2"
            | "v_cvt_f32_ubyte3"
            | "v_cvt_pkrtz_f16_f32"
            | "v_cvt_pknorm_i16_f32"
            | "v_cvt_pknorm_u16_f32"
            | "v_cvt_pk_u16_u32"
            | "v_cvt_pk_i16_i32"
            | "v_pack_b32_f16"
            | "v_add_nc_u32"
            | "v_sub_nc_u32"
            | "v_subrev_nc_u32"
            | "v_add_nc_i32"
            | "v_sub_nc_i32"
            | "v_mul_lo_u32"
            | "v_mul_hi_u32"
            | "v_mul_lo_i32"
            | "v_mul_hi_i32"
            | "v_mul_i32_i24"
            | "v_mul_hi_i32_i24"
            | "v_mul_u32_u24"
            | "v_mul_hi_u32_u24"
            | "v_mad_i32_i24"
            | "v_mad_u32_u24"
            | "v_mad_u32_u16"
            | "v_mad_i32_i16"
            | "v_lshlrev_b32"
            | "v_lshrrev_b32"
            | "v_ashrrev_i32"
            | "v_and_b32"
            | "v_or_b32"
            | "v_xor_b32"
            | "v_xnor_b32"
            | "v_not_b32"
            | "v_bfrev_b32"
            | "v_bfe_u32"
            | "v_bfe_i32"
            | "v_bfi_b32"
            | "v_bfm_b32"
            | "v_alignbit_b32"
            | "v_alignbyte_b32"
            | "v_perm_b32"
            | "v_xad_u32"
            | "v_lshl_add_u32"
            | "v_add_lshl_u32"
            | "v_add3_u32"
            | "v_lshl_or_b32"
            | "v_and_or_b32"
            | "v_or3_b32"
            | "v_xor3_b32"
            | "v_min_u32"
            | "v_max_u32"
            | "v_min_i32"
            | "v_max_i32"
            | "v_min3_u32"
            | "v_max3_u32"
            | "v_med3_u32"
            | "v_min3_i32"
            | "v_max3_i32"
            | "v_med3_i32"
            | "v_ffbh_u32"
            | "v_ffbl_b32"
            | "v_ffbh_i32"
            | "v_bcnt_u32_b32"
            | "v_add_f64"
            | "v_mul_f64"
            | "v_fma_f64"
            | "v_min_f64"
            | "v_max_f64"
            | "v_lshlrev_b64"
            | "v_lshrrev_b64"
            | "v_ashrrev_i64"
            | "v_cvt_f64_i32"
            | "v_cvt_f64_u32"
            | "v_cvt_f64_f32"
            | "v_cvt_i32_f64"
            | "v_cvt_u32_f64"
            | "v_cvt_f32_f64"
    )
}

pub(super) fn used_kind_of_leaf<'a>(
    x: &'a Parts<'a>,
    scalar: &HashMap<Site, Address>,
    leaf: &Source,
) -> Option<&'a UsedResource> {
    if let Source::Built { address, .. } = leaf {
        let rp = x.native.layout.get(address.param)?;
        return x
            .native
            .used
            .iter()
            .find(|u| u.root == RootType::Descriptor && u.user_data == rp.user_data);
    }
    let (Source::Loaded { load, first } | Source::Fetched { load, first }) = leaf else {
        return None;
    };
    let a = scalar.get(load)?;
    let rp = x.native.layout.get(a.param)?;
    if rp.root != RootType::Table {
        return None;
    }
    let dword = (a.offset / 4) + u32::from(*first);
    x.native
        .used
        .iter()
        .filter(|u| {
            u.root == RootType::Table
                && u.user_data == rp.user_data
                && u.table_offset_dwords <= dword
        })
        .max_by_key(|u| u.table_offset_dwords)
}

fn plain_wave_form(x: &Parts) -> bool {
    x.st.left.is_empty()
        && !(x.native.wave64 && host_uses_wave32())
        && !LANE_PAIRS.get()
        && !LOCAL_WAVES.get()
        && !made_on()
        && !CONSOLE_BRANCHES.get()
}

pub(super) struct UniformJoins {
    rpo: Vec<usize>,
    idom: Vec<usize>,
    succ: Vec<Vec<usize>>,
    pub(super) wave_uniform: HashSet<Value>,
}

impl UniformJoins {
    fn of<'a>(
        x: &'a Parts<'a>,
        scalar: &HashMap<Site, Address>,
        descriptors: &HashMap<(Site, bool), &'a Source>,
    ) -> Self {
        let (p, st, res) = (x.p, x.st, x.res);
        let n = p.blocks.len();
        let order = crate::ir::reverse_postorder(&p.blocks);
        let mut rpo = vec![usize::MAX; n];
        for (idx, &b) in order.iter().enumerate() {
            rpo[b] = idx;
        }
        let idom = crate::ir::idoms(&p.blocks, &order, &rpo);
        let mut succ = vec![Vec::new(); n];
        for (b, e) in st.exits.iter().enumerate() {
            match *e {
                LaneExit::Jump(t) => succ[b].push(t),
                LaneExit::Branch { taken, not_taken, .. } => {
                    succ[b].push(taken);
                    if not_taken != taken {
                        succ[b].push(not_taken);
                    }
                }
                LaneExit::End | LaneExit::Indirect => {}
            }
        }
        let in_loop: Vec<bool> = (0..n).map(|b| Self::can_reach(b, b, &succ)).collect();
        let is_mask = |v: Value| st.masks.contains_key(&v) || st.highs.contains_key(&v);
        let is_scalar_val = |reg: Reg, v: Value| {
            (matches!(reg, Reg::S(c) if c != EXEC && c != EXEC + 1) || reg == Reg::Scc)
                && !is_mask(v)
                && !st.scc_some.contains_key(&v)
        };
        let mut wave_uniform = HashSet::new();
        for &(reg, v) in &p.inputs {
            if matches!(reg, Reg::S(c) if c != EXEC && c != EXEC + 1 && c != 106 && c != 107 && c != 124)
                && !is_mask(v)
                && !st.scc_some.contains_key(&v)
                && !x
                    .io
                    .inputs
                    .iter()
                    .any(|&(iv, kind)| {
                        iv == v && matches!(kind, Input::MergedWaveInfo | Input::GroupInfo)
                    })
            {
                wave_uniform.insert(v);
            }
        }
        let mut vgpr_uniform = HashSet::new();
        for &(_, v) in &p.inputs {
            if x.io
                .inputs
                .iter()
                .any(|&(iv, kind)| iv == v && matches!(kind, Input::MeshGroup))
            {
                vgpr_uniform.insert(v);
            }
        }
        let read_is_uniform = |reg: Reg, rv: Value, wu: &HashSet<Value>| -> bool {
            is_scalar_val(reg, rv) && wu.contains(&rv)
        };
        let scalar_op_is_uniform = |inst: &Inst, op: &Operand, wu: &HashSet<Value>| -> bool {
            match *op {
                Operand::Scalar { code, .. } if code == NULL => true,
                Operand::Scalar { code, dwords } => (0..dwords).all(|k| {
                    inst.read(Reg::S(code + k))
                        .is_some_and(|rv| read_is_uniform(Reg::S(code + k), rv, wu))
                }),
                Operand::Const(253) => inst
                    .read(Reg::Scc)
                    .is_some_and(|rv| read_is_uniform(Reg::Scc, rv, wu)),
                Operand::Const(k) => crate::resource::inline(k).is_some(),
                Operand::Literal(_) => true,
                _ => false,
            }
        };
        let ps_src0_is_uniform = |inst: &Inst,
                                  op: &Operand,
                                  wu: &HashSet<Value>,
                                  vu: &HashSet<Value>|
         -> bool {
            match *op {
                Operand::Vector { reg, dwords } => (0..dwords).all(|k| {
                    inst.read(Reg::V(reg + k))
                        .is_some_and(|rv| vu.contains(&rv))
                }),
                _ => scalar_op_is_uniform(inst, op, wu),
            }
        };
        fn smem_src_ok(x: &Parts, scalar: &HashMap<Site, Address>, src: &Source) -> bool {
            match src {
                Source::Phi { args, .. } | Source::Select { args, .. } => {
                    !args.is_empty() && args.iter().all(|a| smem_src_ok(x, scalar, a))
                }
                Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => false,
                Source::Loaded { .. } | Source::Built { .. } | Source::Constant(_) => {
                    used_kind_of_leaf(x, scalar, src).is_none_or(|u| u.kind != ResourceType::Uav)
                }
            }
        }
        loop {
            let mut changed = false;
            for &b in &order {
                for phi in &p.blocks[b].phis {
                    if !wave_uniform.contains(&phi.value) && is_scalar_val(phi.reg, phi.value) {
                        let args_ok = p.blocks[b]
                            .preds
                            .iter()
                            .enumerate()
                            .filter(|&(_, &q)| rpo[q] != usize::MAX)
                            .all(|(k, _)| read_is_uniform(phi.reg, phi.args[k], &wave_uniform));
                        if args_ok
                            && Self::hammock_is_uniform(
                                p,
                                st,
                                &rpo,
                                &idom,
                                &succ,
                                &wave_uniform,
                                b,
                                None,
                            )
                        {
                            changed |= wave_uniform.insert(phi.value);
                        }
                    } else if !vgpr_uniform.contains(&phi.value) && matches!(phi.reg, Reg::V(_)) {
                        let args_ok = p.blocks[b]
                            .preds
                            .iter()
                            .enumerate()
                            .filter(|&(_, &q)| rpo[q] != usize::MAX)
                            .all(|(k, _)| vgpr_uniform.contains(&phi.args[k]));
                        if args_ok
                            && Self::hammock_is_uniform(
                                p,
                                st,
                                &rpo,
                                &idom,
                                &succ,
                                &wave_uniform,
                                b,
                                None,
                            )
                        {
                            changed |= vgpr_uniform.insert(phi.value);
                        }
                    }
                }
                for (i, inst) in p.blocks[b].insts.iter().enumerate() {
                    let name = inst.name();
                    if let Fields::Sop { src, .. } = &inst.fields
                        && name == "s_mov_b64"
                        && inst.writes.len() == 2
                    {
                        if let Some(&Operand::Scalar { code, .. }) = src.first()
                            && code != NULL
                        {
                            if code != EXEC && code != EXEC + 1 {
                                for (h, &(wreg, wv)) in inst.writes.iter().enumerate() {
                                    let src_reg = Reg::S(code + h as u8);
                                    if is_scalar_val(wreg, wv)
                                        && inst
                                            .read(src_reg)
                                            .is_some_and(|rv| read_is_uniform(src_reg, rv, &wave_uniform))
                                    {
                                        changed |= wave_uniform.insert(wv);
                                    }
                                }
                            }
                        } else if src
                            .first()
                            .is_some_and(|op| scalar_op_is_uniform(inst, op, &wave_uniform))
                            && inst
                                .reads
                                .iter()
                                .all(|&(reg, rv)| read_is_uniform(reg, rv, &wave_uniform))
                        {
                            for &(wreg, wv) in &inst.writes {
                                if is_scalar_val(wreg, wv) {
                                    changed |= wave_uniform.insert(wv);
                                }
                            }
                        }
                        continue;
                    }
                    let smem_ok = |cache: &crate::gfx10::Cache| -> bool {
                        if cache.glc {
                            return false;
                        }
                        if name.starts_with("s_buffer_load_") {
                            let Some(&src) = descriptors.get(&((b, i), false)) else {
                                return false;
                            };
                            return smem_src_ok(x, scalar, src);
                        }
                        let Some(a) = scalar.get(&(b, i)) else {
                            return false;
                        };
                        if a.param == MEMORY {
                            return false;
                        }
                        if let Some(rp) = x.native.layout.get(a.param)
                            && rp.root == RootType::Descriptor
                            && x.native.used.iter().any(|u| {
                                u.root == RootType::Descriptor
                                    && u.user_data == rp.user_data
                                    && u.kind == ResourceType::Uav
                            })
                        {
                            return false;
                        }
                        true
                    };
                    let sop_or_smem = is_uniform_scalar_op(inst)
                        && !res.waterfall.loads.contains(&(b, i))
                        && !inst
                            .writes
                            .iter()
                            .any(|&(r, _)| matches!(r, Reg::S(c) if c == EXEC || c == EXEC + 1))
                        && match &inst.fields {
                            Fields::Sop { src, .. } => src
                                .iter()
                                .all(|op| scalar_op_is_uniform(inst, op, &wave_uniform)),
                            Fields::Smem { cache, .. } => smem_ok(cache),
                            _ => false,
                        }
                        && inst
                            .reads
                            .iter()
                            .all(|&(reg, rv)| read_is_uniform(reg, rv, &wave_uniform));
                    let lane_to_scalar = match &inst.fields {
                        Fields::Valu(v)
                            if v.dpp.is_none()
                                && v.sdwa.is_none()
                                && name == "v_readfirstlane_b32" =>
                        {
                            !inst
                                .writes
                                .first()
                                .is_some_and(|w| res.waterfall.reads.contains(&w.1))
                                && ((x.native.stage != HwStage::Ps && !in_loop[b])
                                    || v.src.first().is_some_and(|op| {
                                        ps_src0_is_uniform(inst, op, &wave_uniform, &vgpr_uniform)
                                    }))
                        }
                        Fields::Valu(v)
                            if v.dpp.is_none()
                                && v.sdwa.is_none()
                                && name == "v_readlane_b32" =>
                        {
                            !inst
                                .writes
                                .first()
                                .is_some_and(|w| res.waterfall.reads.contains(&w.1))
                                && v.src.get(1).is_some_and(|op| {
                                    scalar_op_is_uniform(inst, op, &wave_uniform)
                                })
                                && ((x.native.stage != HwStage::Ps && !in_loop[b])
                                    || v.src.first().is_some_and(|op| {
                                        ps_src0_is_uniform(inst, op, &wave_uniform, &vgpr_uniform)
                                    }))
                        }
                        _ => false,
                    };
                    if sop_or_smem || lane_to_scalar {
                        for &(wreg, wv) in &inst.writes {
                            if is_scalar_val(wreg, wv) {
                                changed |= wave_uniform.insert(wv);
                            }
                        }
                    } else if let Fields::Valu(v) = &inst.fields
                        && st.guards[b][i].is_none()
                        && is_uniform_valu_op(inst)
                        && !inst.writes.is_empty()
                        && inst.writes.iter().all(|&(wreg, _)| matches!(wreg, Reg::V(_)))
                        && v.src.iter().all(|op| {
                            ps_src0_is_uniform(inst, op, &wave_uniform, &vgpr_uniform)
                        })
                        && inst.reads.iter().all(|&(reg, rv)| match reg {
                            Reg::V(r) => {
                                let is_dst_only = matches!(
                                    v.dst,
                                    Some(Operand::Vector { reg: d, dwords })
                                        if r >= d && r - d < dwords
                                ) && !v.src.iter().any(|op| {
                                    matches!(
                                        *op,
                                        Operand::Vector { reg: s, dwords }
                                            if r >= s && r - s < dwords
                                    )
                                });
                                is_dst_only || vgpr_uniform.contains(&rv)
                            }
                            Reg::S(c) if c == EXEC || c == EXEC + 1 => true,
                            Reg::S(106 | 107 | 124) => false,
                            _ => read_is_uniform(reg, rv, &wave_uniform),
                        })
                    {
                        for &(_, wv) in &inst.writes {
                            changed |= vgpr_uniform.insert(wv);
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        UniformJoins {
            rpo,
            idom,
            succ,
            wave_uniform,
        }
    }

    fn can_reach(from: usize, target: usize, succ: &[Vec<usize>]) -> bool {
        let mut seen = vec![false; succ.len()];
        let mut stack: Vec<usize> = succ[from].clone();
        while let Some(b) = stack.pop() {
            if b == target {
                return true;
            }
            if !std::mem::replace(&mut seen[b], true) {
                stack.extend_from_slice(&succ[b]);
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn hammock_is_uniform(
        p: &Program,
        st: &Structured,
        rpo: &[usize],
        idom: &[usize],
        succ: &[Vec<usize>],
        wave_uniform: &HashSet<Value>,
        join: usize,
        use_block: Option<usize>,
    ) -> bool {
        let mut preds = Vec::new();
        for &q in &p.blocks[join].preds {
            if rpo[q] != usize::MAX {
                if rpo[q] >= rpo[join] {
                    return false;
                }
                preds.push(q);
            }
        }
        if preds.len() <= 1 {
            return true;
        }
        if preds.len() > 64 {
            return false;
        }
        let dom = idom[join];
        if dom == join || dom == usize::MAX {
            return false;
        }
        let mut masks: HashMap<usize, u64> = HashMap::new();
        let mut stack = Vec::new();
        for (k, &q) in preds.iter().enumerate() {
            let bit = 1u64 << k;
            if masks.get(&q).copied().unwrap_or(0) & bit == 0 {
                *masks.entry(q).or_insert(0) |= bit;
                stack.push(q);
            }
            while let Some(b) = stack.pop() {
                if b == dom {
                    continue;
                }
                if b == join {
                    return false;
                }
                for &pred in &p.blocks[b].preds {
                    if rpo[pred] == usize::MAX {
                        continue;
                    }
                    let entry = masks.entry(pred).or_insert(0);
                    if *entry & bit == 0 {
                        *entry |= bit;
                        stack.push(pred);
                    }
                }
            }
        }
        let mut color: HashMap<usize, u8> = HashMap::with_capacity(masks.len());
        let mut dfs: Vec<(usize, usize)> = Vec::new();
        for &start in masks.keys() {
            if color.contains_key(&start) {
                continue;
            }
            color.insert(start, 1);
            dfs.push((start, 0));
            while let Some((u, idx)) = dfs.last_mut() {
                let u_node = *u;
                if *idx < succ[u_node].len() {
                    let s = succ[u_node][*idx];
                    *idx += 1;
                    if !masks.contains_key(&s) {
                        continue;
                    }
                    match color.get(&s).copied() {
                        Some(1) => return false,
                        Some(2) => {}
                        _ => {
                            color.insert(s, 1);
                            dfs.push((s, 0));
                        }
                    }
                } else {
                    color.insert(u_node, 2);
                    dfs.pop();
                }
            }
        }
        for &b in masks.keys() {
            for &s in &succ[b] {
                if !masks.contains_key(&s)
                    && s != join
                    && (s == dom || Self::can_reach(s, dom, succ))
                {
                    return false;
                }
            }
        }
        if Self::can_reach(join, dom, succ) {
            let Some(u) = use_block else {
                return false;
            };
            if u != join {
                if rpo[u] == usize::MAX || rpo[join] >= rpo[u] {
                    return false;
                }
                let mut between = HashSet::from([u]);
                let mut back = vec![u];
                while let Some(b) = back.pop() {
                    if b == join {
                        continue;
                    }
                    for &pred in &p.blocks[b].preds {
                        if rpo[pred] == usize::MAX {
                            continue;
                        }
                        if rpo[pred] >= rpo[b] {
                            return false;
                        }
                        if between.insert(pred) {
                            back.push(pred);
                        }
                    }
                }
                for &b in &between {
                    if b == u {
                        continue;
                    }
                    for &s in &succ[b] {
                        if !between.contains(&s) && (s == dom || Self::can_reach(s, dom, succ)) {
                            return false;
                        }
                    }
                }
            }
        }
        for (&b, &mask) in &masks {
            if mask.count_ones() <= 1 {
                continue;
            }
            match st.exits[b] {
                LaneExit::Branch { when, .. } => {
                    let uniform_branch = st.wide.contains(&b)
                        || st.bools.support(when).into_iter().all(|a| {
                            matches!(a, Atom::Uniform(v) if wave_uniform.contains(&v))
                        });
                    if !uniform_branch {
                        return false;
                    }
                }
                LaneExit::Jump(_) => {}
                LaneExit::End | LaneExit::Indirect => return false,
            }
        }
        true
    }

    fn is_uniform_join(&self, p: &Program, st: &Structured, join: usize, use_block: usize) -> bool {
        Self::hammock_is_uniform(
            p,
            st,
            &self.rpo,
            &self.idom,
            &self.succ,
            &self.wave_uniform,
            join,
            Some(use_block),
        )
    }
}

impl<'a> Lower<'a> {
    pub(super) fn whole_blocks(&self) -> Option<&[bool]> {
        self.whole_blocks.get_or_init(|| all_lane_blocks(self.x.st)).as_deref()
    }

    fn uniform_joins(&self) -> Option<&UniformJoins> {
        if !plain_wave_form(self.x) {
            return None;
        }
        self.uniform_joins
            .get_or_init(|| {
                self.whole_blocks()?;
                Some(UniformJoins::of(self.x, &self.scalar, &self.descriptors))
            })
            .as_ref()
    }

    pub(super) fn split_join(&self, src: &Source) -> bool {
        if !split_joins_checked() || self.joined_alike_at(src, self.cur_ir) {
            return false;
        }
        let wave = if self.x.native.wave64 { 64 } else { 32 };
        let widenable = matches!(self.x.native.io, StageIo::Cs(cs) if cs.threads.iter().product::<u32>() <= wave)
            && plain_wave_form(self.x)
            && self.whole_blocks().is_some();
        if !widenable || SPLIT_JOINS.get() {
            return true;
        }
        let mut preds = Vec::new();
        let mut visited = HashSet::new();
        self.collect_split_preds(src, self.cur_ir, &mut visited, &mut preds);
        if preds.is_empty() {
            return true;
        }
        preds.into_iter().for_each(need);
        self.split_join_needed.set(true);
        true
    }

    fn collect_split_preds(
        &self,
        src: &Source,
        at_block: usize,
        visited: &mut HashSet<(*const Source, usize)>,
        out: &mut Vec<usize>,
    ) {
        if !visited.insert((src as *const Source, at_block)) || self.joined_alike_at(src, at_block) {
            return;
        }
        match src {
            Source::Phi { block, args } => {
                let whole = self.whole_blocks();
                for (&q, arg) in self.x.p.blocks[*block].preds.iter().zip(args) {
                    if self.rpo[q] == usize::MAX {
                        continue;
                    }
                    if !whole.is_some_and(|w| w.get(q).copied().unwrap_or(false)) {
                        out.push(q);
                    }
                    self.collect_split_preds(arg, q, visited, out);
                }
            }
            Source::Select { args, .. } => {
                args.iter().for_each(|a| self.collect_split_preds(a, at_block, visited, out));
            }
            _ => {}
        }
    }

    fn joined_alike_at(&self, src: &Source, at_block: usize) -> bool {
        let key = (src as *const Source, at_block);
        if let Some(&cached) = self.joined_alike_memo.borrow().get(&key) {
            return cached;
        }
        let ans = match src {
            Source::Phi { block, args } => {
                let whole = self.whole_blocks();
                let all_whole = self.x.p.blocks[*block]
                    .preds
                    .iter()
                    .filter(|&&q| self.rpo[q] != usize::MAX)
                    .all(|&q| whole.is_some_and(|w| w.get(q).copied().unwrap_or(false)));
                let join_ok = all_whole
                    || self.uniform_joins().is_some_and(|uj| {
                        uj.is_uniform_join(self.x.p, self.x.st, *block, at_block) && self.leaves_wave_uniform(src, uj)
                    });
                join_ok
                    && self.x.p.blocks[*block]
                        .preds
                        .iter()
                        .zip(args)
                        .all(|(&q, a)| self.rpo[q] == usize::MAX || self.joined_alike_at(a, q))
            }
            Source::Select { scc, args } => {
                let at_whole = self.whole_blocks().is_some_and(|w| w.get(at_block).copied().unwrap_or(false));
                let scc_ok = at_whole || self.uniform_joins().is_some_and(|uj| uj.wave_uniform.contains(scc));
                scc_ok && args.iter().all(|a| self.joined_alike_at(a, at_block))
            }
            Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => false,
            Source::Loaded { load, .. } => !self.x.res.waterfall.loads.contains(load) && !self.helper_address(*load),
            Source::Built { .. } | Source::Constant(_) => true,
        };
        self.joined_alike_memo.borrow_mut().insert(key, ans);
        ans
    }

    fn leaves_wave_uniform(&self, src: &Source, uj: &UniformJoins) -> bool {
        match src {
            Source::Phi { args, .. } => args.iter().all(|a| self.leaves_wave_uniform(a, uj)),
            Source::Select { scc, args } => {
                uj.wave_uniform.contains(scc) && args.iter().all(|a| self.leaves_wave_uniform(a, uj))
            }
            Source::Loaded { load, .. } => {
                !self.x.res.waterfall.loads.contains(load)
                    && !self.helper_address(*load)
                    && self.scalar.get(load).is_some_and(|a| a.dynamic.is_none_or(|d| uj.wave_uniform.contains(&d)))
            }
            Source::Built { address, .. } => address.dynamic.is_none_or(|d| uj.wave_uniform.contains(&d)),
            Source::Constant(_) => true,
            Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => false,
        }
    }
}
