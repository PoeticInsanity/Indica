// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::content_cache::CacheKey;
use coroq_shader::emit::{HostShader, StaticSampler, UserData};
use coroq_shader::resource::RootIndexedView;
use coroq_shader::{HwStage, RootType};

pub(super) const MAGIC: &[u8; 4] = b"VSH4";

const STAGES: [HwStage; 8] = [
    HwStage::Ls,
    HwStage::Hs,
    HwStage::Es,
    HwStage::Gs,
    HwStage::Vs,
    HwStage::Ps,
    HwStage::Ms,
    HwStage::Cs,
];

fn root_code(r: RootType) -> u32 {
    match r {
        RootType::Constants => 0,
        RootType::Descriptor => 1,
        RootType::Table => 2,
        RootType::ImmediateSampler => 3,
        RootType::ResourceHeap => 4,
        RootType::SamplerHeap => 5,
        RootType::Other(x) => 6 + x,
    }
}

fn root_type(code: u32) -> RootType {
    match code {
        0 => RootType::Constants,
        1 => RootType::Descriptor,
        2 => RootType::Table,
        3 => RootType::ImmediateSampler,
        4 => RootType::ResourceHeap,
        5 => RootType::SamplerHeap,
        x => RootType::Other(x - 6),
    }
}

fn entry_digest(key: &CacheKey, body: &[u8]) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    hash.update(key.as_bytes());
    hash.update(body);
    hash.finalize()
}

pub(super) const FORMAT: u32 = coroq_shader::emit::key::BODY_FORMAT;

pub(super) fn digest_body_bytes(body: &[u8]) -> u64 {
    let mut hash = blake3::Hasher::new();
    hash.update(b"kelvaroq translation body\0");
    hash.update(&FORMAT.to_le_bytes());
    hash.update(body);
    u64::from_be_bytes(hash.finalize().as_bytes()[..8].try_into().unwrap())
}

pub(super) fn bind(key: &CacheKey, mut body: Vec<u8>) -> Vec<u8> {
    let digest = entry_digest(key, &body);
    body.extend_from_slice(digest.as_bytes());
    body
}

pub(super) fn verified<'a>(key: &CacheKey, bytes: &'a [u8]) -> Option<&'a [u8]> {
    let (body, digest) = bytes.split_last_chunk::<{ blake3::OUT_LEN }>()?;
    (body.starts_with(MAGIC) && entry_digest(key, body).as_bytes() == digest).then_some(body)
}

pub(super) fn encode(s: &HostShader) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let word = |out: &mut Vec<u8>, v: u32| out.extend(v.to_le_bytes());
    let stage = STAGES.iter().position(|&x| x == s.stage).unwrap_or(0) as u32;
    word(&mut out, stage);
    word(&mut out, s.dxil.len() as u32);
    out.extend(&s.dxil);
    word(&mut out, s.user_data.len() as u32);
    for u in &s.user_data {
        for v in [u.index, u32::from(u.slot), root_code(u.root), u.dword] {
            word(&mut out, v);
        }
    }
    word(&mut out, s.samplers.len() as u32);
    for sampler in &s.samplers {
        for &v in sampler {
            word(&mut out, v);
        }
    }
    word(&mut out, s.static_samplers.len() as u32);
    for t in &s.static_samplers {
        let [u, v, w] = t.address;
        let words = [
            t.filter,
            u,
            v,
            w,
            t.mip_lod_bias.to_bits(),
            t.max_anisotropy,
            t.comparison,
            t.border,
            t.min_lod.to_bits(),
            t.max_lod.to_bits(),
        ];
        for v in words {
            word(&mut out, v);
        }
    }
    for slots in [&s.root_cbvs, &s.root_srvs, &s.root_uavs] {
        word(&mut out, slots.len() as u32);
        out.extend(slots);
    }
    word(&mut out, s.root_indexed_views.len() as u32);
    for view in &s.root_indexed_views {
        for value in [
            u32::from(view.table_slot),
            u32::from(view.constant_slot),
            view.constant_dword,
            view.byte_offset,
            u32::from(view.shift),
        ] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.half_views.len() as u32);
    for &(slot, dword) in &s.half_views {
        word(&mut out, u32::from(slot));
        word(&mut out, dword);
    }
    word(&mut out, s.half_accesses);
    for n in s.lds_meetings {
        word(&mut out, n);
    }
    word(&mut out, s.constant_reads.len() as u32);
    for &(slot, dword, end, computed) in &s.constant_reads {
        for value in [u32::from(slot), dword, end, computed] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.slot_views.len() as u32);
    for &(slot, entry) in &s.slot_views {
        word(&mut out, u32::from(slot));
        word(&mut out, entry);
    }
    word(&mut out, s.direct_cbvs.len() as u32);
    for &(slot, entry, end) in &s.direct_cbvs {
        for value in [u32::from(slot), entry, end] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.promoted_cbvs.len() as u32);
    for &(reg, slot, entry) in &s.promoted_cbvs {
        for value in [u32::from(reg), u32::from(slot), entry] {
            word(&mut out, value);
        }
    }
    word(&mut out, s.promoted_srvs.len() as u32);
    for &(reg, slot, entry, max_bytes) in &s.promoted_srvs {
        for value in [u32::from(reg), u32::from(slot), entry, max_bytes] {
            word(&mut out, value);
        }
    }
    for list in [&s.promoted_table_srvs, &s.promoted_samplers, &s.promoted_table_uavs] {
        word(&mut out, list.len() as u32);
        for &(reg, slot, entry, last) in list {
            for value in [u32::from(reg), u32::from(slot), entry, u32::from(last)] {
                word(&mut out, value);
            }
        }
    }
    for value in [u32::from(s.promoted_bundle), u32::from(s.raw_uav_shift_base), u32::from(s.packed_shifts)] {
        word(&mut out, value);
    }
    out
}

pub(super) fn decode(key: &CacheKey, bytes: &[u8]) -> Option<HostShader> {
    decode_body(verified(key, bytes)?)
}

fn decode_body(body: &[u8]) -> Option<HostShader> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let (head, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some(head)
        }
        fn word(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn list(&mut self) -> Option<Vec<u8>> {
            let n = self.word()? as usize;
            Some(self.take(n)?.to_vec())
        }
    }
    let mut r = Reader(body);
    if r.take(4)? != MAGIC {
        return None;
    }
    let stage = *STAGES.get(r.word()? as usize)?;
    let dxil = r.list()?;
    let n = r.word()? as usize;
    let mut user_data = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        user_data.push(UserData {
            index: r.word()?,
            slot: u8::try_from(r.word()?).ok()?,
            root: root_type(r.word()?),
            dword: r.word()?,
        });
    }
    let n = r.word()? as usize;
    let mut samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        samplers.push([r.word()?, r.word()?, r.word()?, r.word()?]);
    }
    let n = r.word()? as usize;
    let mut static_samplers = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        static_samplers.push(StaticSampler {
            filter: r.word()?,
            address: [r.word()?, r.word()?, r.word()?],
            mip_lod_bias: f32::from_bits(r.word()?),
            max_anisotropy: r.word()?,
            comparison: r.word()?,
            border: r.word()?,
            min_lod: f32::from_bits(r.word()?),
            max_lod: f32::from_bits(r.word()?),
        });
    }
    let root_cbvs = r.list()?;
    let root_srvs = r.list()?;
    let root_uavs = r.list()?;
    let n = r.word()? as usize;
    let mut root_indexed_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        root_indexed_views.push(RootIndexedView {
            table_slot: u8::try_from(r.word()?).ok()?,
            constant_slot: u8::try_from(r.word()?).ok()?,
            constant_dword: r.word()?,
            byte_offset: r.word()?,
            shift: u8::try_from(r.word()?).ok().filter(|&s| s < 32)?,
        });
    }
    let n = r.word()? as usize;
    let mut half_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        half_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let half_accesses = r.word()?;
    let lds_meetings = [r.word()?, r.word()?];
    let n = r.word()? as usize;
    let mut constant_reads = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        constant_reads.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut slot_views = Vec::with_capacity(n.min(256));
    for _ in 0..n {
        slot_views.push((u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut direct_cbvs = Vec::with_capacity(n.min(coroq_shader::emit::DIRECT_CBVS));
    for _ in 0..n {
        direct_cbvs.push((u8::try_from(r.word()?).ok()?, r.word()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut promoted_cbvs = Vec::with_capacity(n.min(64));
    for _ in 0..n {
        promoted_cbvs.push((u8::try_from(r.word()?).ok()?, u8::try_from(r.word()?).ok()?, r.word()?));
    }
    let n = r.word()? as usize;
    let mut promoted_srvs = Vec::with_capacity(n.min(64));
    for _ in 0..n {
        promoted_srvs.push((u8::try_from(r.word()?).ok()?, u8::try_from(r.word()?).ok()?, r.word()?, r.word()?));
    }
    let mut quads = || -> Option<Vec<(u8, u8, u32, u8)>> {
        let n = r.word()? as usize;
        let mut list = Vec::with_capacity(n.min(64));
        for _ in 0..n {
            list.push((
                u8::try_from(r.word()?).ok()?,
                u8::try_from(r.word()?).ok()?,
                r.word()?,
                u8::try_from(r.word()?).ok()?,
            ));
        }
        Some(list)
    };
    let promoted_table_srvs = quads()?;
    let promoted_samplers = quads()?;
    let promoted_table_uavs = quads()?;
    let promoted_bundle = u8::try_from(r.word()?).ok()?;
    let raw_uav_shift_base = u8::try_from(r.word()?).ok()?;
    let packed_shifts = match r.word()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    r.0.is_empty().then_some(HostShader {
        stage,
        dxil,
        user_data,
        samplers,
        static_samplers,
        root_cbvs,
        root_srvs,
        root_uavs,
        root_indexed_views,
        half_views,
        half_accesses,
        lds_meetings,
        constant_reads,
        slot_views,
        direct_cbvs,
        promoted_cbvs,
        promoted_srvs,
        promoted_table_srvs,
        promoted_bundle,
        promoted_samplers,
        promoted_table_uavs,
        raw_uav_shift_base,
        packed_shifts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shader(k: u8) -> HostShader {
        HostShader {
            stage: HwStage::Ps,
            dxil: vec![k; 12],
            user_data: Vec::new(),
            samplers: Vec::new(),
            static_samplers: Vec::new(),
            root_cbvs: vec![1, 2],
            root_srvs: Vec::new(),
            root_uavs: Vec::new(),
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: 0,
            lds_meetings: [0; 2],
            constant_reads: Vec::new(),
            slot_views: Vec::new(),
            direct_cbvs: Vec::new(),
            promoted_cbvs: vec![(128, 3, 7)],
            promoted_srvs: Vec::new(),
            promoted_table_srvs: vec![(128, 4, 9, 1)],
            promoted_bundle: 2,
            promoted_samplers: Vec::new(),
            promoted_table_uavs: Vec::new(),
            raw_uav_shift_base: 5,
            packed_shifts: true,
        }
    }

    #[test]
    fn an_entry_reads_back_under_its_own_key_only() {
        let key = CacheKey::for_version("shader.dxil", 5, b"one program");
        let other = CacheKey::for_version("shader-quad-mask.dxil", 5, b"one program");
        let entry = bind(&key, encode(&shader(3)));
        assert_eq!(decode(&key, &entry), Some(shader(3)));
        assert_eq!(decode(&other, &entry), None);
        let mut flipped = entry.clone();
        flipped[8] ^= 1;
        assert_eq!(decode(&key, &flipped), None);
        assert_eq!(decode(&key, &entry[..entry.len() - 1]), None);
    }
}
