// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use coroq_shader::emit::sites::{RTAS_VIEWS, SLOT_RTAS};
use coroq_shader::emit::{PROMOTED_CBV_BASE, PROMOTED_SRV_BASE, PROMOTED_TABLE_SRV_SPACE, ROOT_CBV_SPACE};

use super::File;

macro_rules! promotion_contract {
    ($stem:literal) => {
        ($stem, [
            include_str!(concat!("../../../../../shaders/replace/", $stem, ".cbvs")),
            include_str!(concat!("../../../../../shaders/replace/", $stem, ".srvs")),
            include_str!(concat!("../../../../../shaders/replace/", $stem, ".tsrvs")),
            include_str!(concat!("../../../../../shaders/replace/", $stem, ".tuavs")),
        ])
    };
}

pub(super) const PROMOTIONS: &[(&str, [&str; 4])] = &[
    promotion_contract!("2dc364df5d3278b8.compute"),
    promotion_contract!("34fb51b8a0312e82.compute"),
    promotion_contract!("8bbcbda6008eaa37.compute"),
    promotion_contract!("915ed81ea580a276.compute"),
    promotion_contract!("940c2635dc1312f4.compute"),
    promotion_contract!("f0c91b4d2578f5bf.compute"),
];

const MOST_TABLE_UAVS: usize = 16;

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_PROMOTED_REPLACEMENTS").ok().as_deref());
        tracing::info!(
            enabled = on,
            promote_bindings = coroq_shader::emit::global_promote_bindings_enabled(),
            programs = PROMOTIONS.len(),
            "shader replacements: replacements written for promoted bindings (COROQ_PROMOTED_REPLACEMENTS)"
        );
        on
    })
}

pub(super) fn usable(hash: &str) -> bool {
    if super::FOG_PROGRAMS.contains(&hash) {
        return coroq_shader::emit::global_promote_bindings_enabled() || std::env::var_os("COROQ_PROMOTE_BINDINGS").is_none();
    }
    enabled() && coroq_shader::emit::promote_bindings_enabled()
}

fn switch_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

pub(super) fn read_cbvs(path: &Path) -> Result<Vec<(u8, u8, u32)>, String> {
    cbvs_of(&std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?)
}

pub(super) fn cbvs_of(text: &str) -> Result<Vec<(u8, u8, u32)>, String> {
    let mut out: Vec<(u8, u8, u32)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| format!("line {}: {what} (expected `<b_reg> <table_slot> <entry>`)", n + 1);
        let words: Vec<u32> = line
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad("not three decimal numbers"))?;
        let &[b_reg, slot, entry] = words.as_slice() else {
            return Err(bad("not three numbers"));
        };
        let b_reg = u8::try_from(b_reg)
            .ok()
            .filter(|&r| r >= PROMOTED_CBV_BASE)
            .ok_or_else(|| bad("b_reg out of the promoted CBV range"))?;
        let slot = u8::try_from(slot).map_err(|_| bad("root parameter out of range"))?;
        if out.iter().any(|&(r, _, _)| r == b_reg) {
            return Err(bad(&format!("root CBV b{b_reg} declared twice")));
        }
        out.push((b_reg, slot, entry));
    }
    if out.is_empty() {
        return Err("it declares no root CBV".to_owned());
    }
    Ok(out)
}

pub(super) fn read_srvs(path: &Path) -> Result<(u32, Vec<(u8, u8, u32, u32)>), String> {
    srvs_of(&std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?)
}

fn shift_line(parts: &[&str], bad: impl Fn(&str) -> String) -> Result<Option<u32>, String> {
    let ["shift", dword] = parts else {
        return Ok(None);
    };
    let dword: u32 = dword.parse().map_err(|_| bad("shift dword not a decimal number"))?;
    if dword >= 32 {
        return Err(bad("shift dword out of range (< 32)"));
    }
    Ok(Some(dword))
}

pub(super) fn srvs_of(text: &str) -> Result<(u32, Vec<(u8, u8, u32, u32)>), String> {
    let mut shift: Option<u32> = None;
    let mut out: Vec<(u8, u8, u32, u32)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| {
            format!("line {}: {what} (expected `shift <dword>` or `<t_reg> <table_slot> <entry> <max_bytes>`)", n + 1)
        };
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let Some(dword) = shift_line(&parts, bad)? {
            if shift.replace(dword).is_some() {
                return Err(bad("shift dword declared twice"));
            }
            continue;
        }
        let words: Vec<u32> = parts
            .into_iter()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| bad("not four decimal numbers"))?;
        let &[t_reg, slot, entry, max_bytes] = words.as_slice() else {
            return Err(bad("not four numbers"));
        };
        let t_reg = u8::try_from(t_reg)
            .ok()
            .filter(|&r| r >= PROMOTED_SRV_BASE && r < PROMOTED_SRV_BASE + 16 && r < SLOT_RTAS)
            .ok_or_else(|| bad("t_reg out of the promoted SRV range"))?;
        let slot = u8::try_from(slot).map_err(|_| bad("root parameter out of range"))?;
        if !(16..=0x1_0000).contains(&max_bytes) {
            return Err(bad("max_bytes out of range (16..=65536)"));
        }
        if out.iter().any(|&(r, _, _, _)| r == t_reg) {
            return Err(bad(&format!("root SRV t{t_reg} declared twice")));
        }
        out.push((t_reg, slot, entry, max_bytes));
    }
    if out.is_empty() {
        return Err("it declares no root SRV".to_owned());
    }
    let shift = shift.ok_or("no `shift <dword>` line")?;
    Ok((shift, out))
}

pub(super) fn read_tsrvs(path: &Path) -> Result<(Option<u32>, Vec<(u8, u8, u32, u8)>), String> {
    tsrvs_of(&std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?)
}

fn shape_of(word: &str, uav: bool) -> Option<u8> {
    let shape = match word {
        "raw" if !uav => 11,
        "buf" if !uav => 10,
        "bufu" if !uav => 10 | 0x80,
        "texcube" if !uav => 5,
        "tex1d" => 1,
        "tex1du" => 1 | 0x80,
        "tex2d" => 2,
        "tex2du" => 2 | 0x80,
        "tex3d" => 4,
        "tex3du" => 4 | 0x80,
        "tex1darray" => 6,
        "tex2darray" => 7,
        "tex2darrayu" => 7 | 0x80,
        _ => return None,
    };
    Some(shape)
}

pub(super) fn tsrvs_of(text: &str) -> Result<(Option<u32>, Vec<(u8, u8, u32, u8)>), String> {
    let mut shift: Option<u32> = None;
    let mut out: Vec<(u8, u8, u32, u8)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| {
            format!("line {}: {what} (expected `shift <dword>` or `<t_reg> <table_slot> <entry> <shape>`)", n + 1)
        };
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let Some(dword) = shift_line(&parts, bad)? {
            if shift.replace(dword).is_some() {
                return Err(bad("shift dword declared twice"));
            }
            continue;
        }
        let &[t_reg, slot, entry, shape] = parts.as_slice() else {
            return Err(bad("not four words"));
        };
        let t_reg: u8 = t_reg.parse().map_err(|_| bad("t_reg out of range"))?;
        let slot: u8 = slot.parse().map_err(|_| bad("root parameter out of range"))?;
        let entry: u32 = entry.parse().map_err(|_| bad("entry out of range"))?;
        let shape = shape_of(shape, false).ok_or_else(|| bad("unknown SRV shape"))?;
        if shape == 11 && t_reg >= 16 {
            return Err(bad("a raw table SRV's t_reg must be below 16"));
        }
        if out.iter().any(|&(r, _, _, _)| r == t_reg) {
            return Err(bad(&format!("table SRV t{t_reg} declared twice")));
        }
        out.push((t_reg, slot, entry, shape));
    }
    if out.is_empty() {
        return Err("it declares no table SRV".to_owned());
    }
    Ok((shift, out))
}

pub(super) fn read_tuavs(path: &Path) -> Result<Vec<(u8, u8, u32, u8)>, String> {
    tuavs_of(&std::fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?)
}

pub(super) fn tuavs_of(text: &str) -> Result<Vec<(u8, u8, u32, u8)>, String> {
    let mut out: Vec<(u8, u8, u32, u8)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = |what: &str| format!("line {}: {what} (expected `<u_reg> <table_slot> <entry> <shape>`)", n + 1);
        let parts: Vec<&str> = line.split_whitespace().collect();
        let &[u_reg, slot, entry, shape] = parts.as_slice() else {
            return Err(bad("not four words"));
        };
        let u_reg: u8 = u_reg.parse().map_err(|_| bad("u_reg out of range"))?;
        let slot: u8 = slot.parse().map_err(|_| bad("root parameter out of range"))?;
        let entry: u32 = entry.parse().map_err(|_| bad("entry out of range"))?;
        let shape = shape_of(shape, true).ok_or_else(|| bad("unknown UAV shape"))?;
        if out.iter().any(|&(r, _, _, _)| r == u_reg) {
            return Err(bad(&format!("table UAV u{u_reg} declared twice")));
        }
        out.push((u_reg, slot, entry, shape));
    }
    if out.is_empty() {
        return Err("it declares no table UAV".to_owned());
    }
    if out.len() > MOST_TABLE_UAVS {
        return Err(format!("it declares {} table UAVs, more than {MOST_TABLE_UAVS}", out.len()));
    }
    Ok(out)
}

impl File {
    pub(super) fn uses_promoted_bindings(&self) -> bool {
        !(self.cbvs.is_empty() && self.srvs.is_empty() && self.tsrvs.is_empty() && self.tuavs.is_empty())
    }

    pub(super) fn missing_promotion(&self) -> Option<&super::Binding> {
        fn covered(first: u32, last: u32, has: impl Fn(u8) -> bool) -> bool {
            (first..=last).all(|r| u8::try_from(r).is_ok_and(&has))
        }
        self.bindings.iter().find(|b| match (b.space, b.kind) {
            (ROOT_CBV_SPACE, 2) => {
                !covered(b.lower.max(PROMOTED_CBV_BASE.into()), b.upper, |r| self.cbvs.iter().any(|v| v.0 == r))
            }
            (ROOT_CBV_SPACE, 4) if !b.structure() => {
                let first = b.lower.max(PROMOTED_SRV_BASE.into());
                let last = b.upper.min(u32::from(SLOT_RTAS) - 1);
                !covered(first, last, |r| self.srvs.iter().any(|v| v.0 == r))
            }
            (PROMOTED_TABLE_SRV_SPACE, 3 | 4) => {
                !covered(b.lower, b.upper, |r| self.tsrvs.iter().any(|&(t, _, _, shape)| t == r && b.matches_shape(shape)))
            }
            (PROMOTED_TABLE_SRV_SPACE, 6) => {
                !covered(b.lower, b.upper, |r| self.tuavs.iter().any(|&(u, _, _, shape)| u == r && b.matches_shape(shape)))
            }
            (PROMOTED_TABLE_SRV_SPACE, 5 | 7..=9) => true,
            _ => false,
        })
    }

    pub(super) fn validate_shifts(&self) -> Result<(), String> {
        if let (Some(root), Some(table)) = (self.srv_shift_dword, self.tsrv_shift_dword)
            && root != table
        {
            return Err(format!(".srvs and .tsrvs name different shift dwords ({root} and {table})"));
        }
        for &(t, _, _, shape) in &self.tsrvs {
            if shape != 11 {
                continue;
            }
            if self.srv_shift_dword.or(self.tsrv_shift_dword).is_none() {
                return Err("a raw table SRV without a shift dword".to_owned());
            }
            let root = PROMOTED_SRV_BASE + (15 - t);
            if self.srvs.iter().any(|s| s.0 == root) {
                return Err(format!("t{root} space{ROOT_CBV_SPACE} and raw t{t} space{PROMOTED_TABLE_SRV_SPACE} use the same shift bits"));
            }
        }
        Ok(())
    }

    pub(super) fn validate_contract(&self) -> Result<(), String> {
        let stem = self.path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let Some((_, [cbvs, srvs, tsrvs, tuavs])) = PROMOTIONS.iter().find(|(name, _)| *name == stem) else {
            return Ok(());
        };
        let (shift, roots) = srvs_of(srvs)?;
        let (table_shift, tables) = tsrvs_of(tsrvs)?;
        if self.cbvs != cbvs_of(cbvs)?
            || self.srvs != roots
            || self.srv_shift_dword != Some(shift)
            || self.tsrvs != tables
            || self.tsrv_shift_dword != table_shift
            || self.tuavs != tuavs_of(tuavs)?
        {
            return Err("its sidecars differ from the shipped replacement's".to_owned());
        }
        Ok(())
    }

    pub(super) fn validate_sidecars(&self, shipped: bool) -> Result<(), String> {
        if let Some(binding) = self.missing_promotion() {
            return Err(format!("no binding sidecar, or an incompatible one, for its {binding}"));
        }
        self.validate_shifts()?;
        if !shipped {
            return Ok(());
        }
        self.validate_contract()?;
        let bound = |space, kind, reg: u8| {
            self.bindings.iter().any(|b| b.space == space && b.kind == kind && (b.lower..=b.upper).contains(&u32::from(reg)))
        };
        if self.cbvs.iter().any(|b| !bound(ROOT_CBV_SPACE, 2, b.0))
            || self.srvs.iter().any(|t| !bound(ROOT_CBV_SPACE, 4, t.0))
            || self.tsrvs.iter().any(|t| !bound(PROMOTED_TABLE_SRV_SPACE, if t.3 == 11 { 4 } else { 3 }, t.0))
            || self.tuavs.iter().any(|u| !bound(PROMOTED_TABLE_SRV_SPACE, 6, u.0))
        {
            return Err("a binding sidecar declares a register the container does not bind".to_owned());
        }
        if self.uses_promoted_bindings() {
            for k in 0..RTAS_VIEWS {
                let slot = u32::from(SLOT_RTAS + k);
                let required = self
                    .bindings
                    .iter()
                    .any(|b| b.space == ROOT_CBV_SPACE && b.structure() && (b.lower..=b.upper).contains(&slot));
                if required != self.views.iter().any(|v| v.k == k) {
                    return Err(format!("no .views declaration, or an incompatible one, for t{slot}"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Binding, File, View, with_promoted};
    use super::{PROMOTIONS, cbvs_of, srvs_of, switch_on, tsrvs_of, tuavs_of};
    use coroq_shader::emit::{HostShader, PROMOTED_TABLE_SRV_SPACE, ROOT_CBV_SPACE, SLOT_SHIFTS, SLOT_TABLES, UserData};
    use coroq_shader::{HwStage, RootType};

    fn file(name: &str) -> File {
        File {
            path: std::path::PathBuf::from(name),
            bytes: vec![1],
            digest_set: false,
            bindings: Vec::new(),
            views: Vec::new(),
            heap: false,
            interface: None,
            host_wave16: false,
            cbvs: Vec::new(),
            srvs: Vec::new(),
            srv_shift_dword: None,
            tsrvs: Vec::new(),
            tsrv_shift_dword: None,
            tuavs: Vec::new(),
        }
    }

    fn host() -> HostShader {
        HostShader {
            stage: HwStage::Cs,
            dxil: Vec::new(),
            user_data: vec![UserData { index: 4, slot: 0, root: RootType::Table, dword: 0 }],
            samplers: Vec::new(),
            static_samplers: Vec::new(),
            root_cbvs: Vec::new(),
            root_srvs: vec![SLOT_TABLES, SLOT_SHIFTS],
            root_uavs: Vec::new(),
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: 0,
            lds_meetings: [0; 2],
            constant_reads: Vec::new(),
            slot_views: Vec::new(),
            direct_cbvs: Vec::new(),
            promoted_cbvs: Vec::new(),
            promoted_srvs: Vec::new(),
            promoted_table_srvs: Vec::new(),
            promoted_bundle: 0,
            promoted_samplers: Vec::new(),
            promoted_table_uavs: Vec::new(),
            raw_uav_shift_base: 0,
            packed_shifts: false,
        }
    }

    fn binding(kind: u32, space: u32, lower: u32, upper: u32, resource_kind: Option<u32>) -> Binding {
        Binding { kind, space, lower, upper, resource_kind }
    }

    #[test]
    fn the_shipped_sidecars_parse_and_match_their_contract() {
        for &(stem, [cbvs, srvs, tsrvs, tuavs]) in PROMOTIONS {
            let mut f = file(&format!("{stem}.dxil"));
            assert!(f.validate_contract().is_err(), "{stem}");
            f.cbvs = cbvs_of(cbvs).unwrap();
            let (shift, roots) = srvs_of(srvs).unwrap();
            f.srv_shift_dword = Some(shift);
            f.srvs = roots;
            (f.tsrv_shift_dword, f.tsrvs) = tsrvs_of(tsrvs).unwrap();
            f.tuavs = tuavs_of(tuavs).unwrap();
            assert!(f.validate_contract().is_ok(), "{stem}");
            assert!(f.validate_shifts().is_ok(), "{stem}");
            assert!(f.uses_promoted_bindings());
            f.tsrvs[0].2 += 1;
            assert!(f.validate_contract().is_err(), "{stem}");
        }
    }

    #[test]
    fn the_shipped_promotions_fit_a_root_signature() {
        for &(stem, [cbvs, srvs, tsrvs, tuavs]) in PROMOTIONS {
            let mut f = file(&format!("{stem}.dxil"));
            f.cbvs = cbvs_of(cbvs).unwrap();
            let (shift, roots) = srvs_of(srvs).unwrap();
            f.srv_shift_dword = Some(shift);
            f.srvs = roots;
            (f.tsrv_shift_dword, f.tsrvs) = tsrvs_of(tsrvs).unwrap();
            f.tuavs = tuavs_of(tuavs).unwrap();
            f.bindings.push(binding(4, ROOT_CBV_SPACE, u32::from(SLOT_TABLES), u32::from(SLOT_TABLES), Some(11)));
            let with = with_promoted(host(), &f).unwrap();
            assert!(with.root_dwords() <= 60, "{stem}: {}", with.root_dwords());
            let (own, bundled) = with.table_srv_split();
            assert_eq!(own.len() + bundled.len(), f.tsrvs.len(), "{stem}");
            assert_eq!(bundled.is_empty(), f.tsrvs.len() < 30, "{stem}");
            assert!(own.iter().zip(own.iter().skip(1)).all(|(a, b)| a.0 < b.0), "{stem}");
            if let Some((first, count)) = with.bundle_range() {
                assert!(own.iter().all(|v| v.0 < first), "{stem}");
                assert!(bundled.iter().all(|v| (first..first + count).contains(&v.0)), "{stem}");
            }
        }
    }

    #[test]
    fn too_many_bindings_for_a_root_signature_are_refused() {
        let mut f = file("x");
        f.cbvs = (0..24).map(|k| (128 + k, 0, u32::from(k))).collect();
        assert!(with_promoted(host(), &f).is_ok());
        f.cbvs.extend((24..30).map(|k| (128 + k, 0, u32::from(k))));
        assert!(with_promoted(host(), &f).is_err());
        f.cbvs.truncate(24);
        f.tsrvs = (0..12).map(|k| (k, 1, u32::from(k), 2)).collect();
        let with = with_promoted(host(), &f).unwrap();
        assert_eq!((with.promoted_bundle, with.root_dwords()), (9, 60));
    }

    #[test]
    fn a_promoted_register_needs_its_sidecar() {
        let mut f = file("2dc364df5d3278b8.compute.dxil");
        f.bindings.push(binding(2, ROOT_CBV_SPACE, 128, 129, None));
        assert!(f.missing_promotion().is_some());
        f.cbvs.push((128, 0, 0));
        assert!(f.missing_promotion().is_some());
        f.cbvs.push((129, 0, 1));
        assert!(f.missing_promotion().is_none());
        f.bindings.push(binding(4, ROOT_CBV_SPACE, 252, 252, Some(11)));
        assert!(f.missing_promotion().is_none(), "the table lists are not promoted");
    }

    #[test]
    fn table_views_must_have_the_container_shape() {
        let mut f = file("x");
        f.bindings = vec![binding(3, PROMOTED_TABLE_SRV_SPACE, 0, 0, Some(10)), binding(6, PROMOTED_TABLE_SRV_SPACE, 0, 0, Some(2))];
        f.tsrvs.push((0, 0, 0, 2));
        f.tuavs.push((0, 0, 0, 0x82));
        assert_eq!(f.missing_promotion().unwrap().kind, 3);
        f.tsrvs[0].3 = 0x8a;
        assert!(f.missing_promotion().is_none());
        f.tuavs[0].3 = 7;
        assert_eq!(f.missing_promotion().unwrap().kind, 6);
        f.tuavs[0].3 = 2;
        f.bindings[0] = binding(4, PROMOTED_TABLE_SRV_SPACE, 0, 0, Some(11));
        assert!(f.missing_promotion().is_some());
        f.tsrvs[0].3 = 11;
        assert!(f.missing_promotion().is_none());
    }

    #[test]
    fn raw_shift_fields_do_not_overlap() {
        let mut f = file("x");
        f.srvs.push((128, 0, 0, 16));
        f.srv_shift_dword = Some(7);
        f.tsrvs.push((15, 0, 1, 11));
        assert!(f.validate_shifts().is_err());
        f.tsrvs[0].0 = 14;
        assert!(f.validate_shifts().is_ok());
        f.tsrv_shift_dword = Some(6);
        assert!(f.validate_shifts().is_err());
        f.tsrv_shift_dword = Some(7);
        assert!(f.validate_shifts().is_ok());
    }

    #[test]
    fn shipped_sidecars_match_in_both_directions() {
        let mut f = file("x");
        f.cbvs.push((128, 0, 0));
        assert!(f.validate_sidecars(true).is_err());
        assert!(f.validate_sidecars(false).is_ok());
        f.bindings.push(binding(2, ROOT_CBV_SPACE, 128, 128, None));
        assert!(f.validate_sidecars(true).is_ok());
        f.bindings.push(binding(4, ROOT_CBV_SPACE, 248, 248, Some(16)));
        assert!(f.validate_sidecars(true).is_err());
        f.views.push(View { k: 0, slot: 1, dword: 8, positions: false });
        assert!(f.validate_sidecars(true).is_ok());
    }

    #[test]
    fn sidecar_lines() {
        assert_eq!(tuavs_of("# outputs\n0 1 16 tex2d\n1 1 17 tex2du\n"), Ok(vec![(0, 1, 16, 2), (1, 1, 17, 0x82)]));
        for bad in ["", "0 1 16", "0 1 16 raw", "0 1 16 buf", "0 1 16 tex2d\n0 1 17 tex2d"] {
            assert!(tuavs_of(bad).is_err(), "{bad:?}");
        }
        assert!(srvs_of("128 1 0 96\n").is_err(), "no shift line");
        assert!(srvs_of("shift 7\n127 1 0 96\n").is_err(), "below the promoted range");
        assert!(cbvs_of("127 1 0\n").is_err());
        assert!(tsrvs_of("16 0 1 raw\n").is_err());
        assert!(!switch_on(None) && switch_on(Some("1")) && switch_on(Some(" On ")) && !switch_on(Some(" Off ")));
    }
}
