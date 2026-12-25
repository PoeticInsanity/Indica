// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::created::subobjects;

const BLEND: u32 = 8;
const DEPTH: u32 = 11;
const TARGETS: u32 = 15;
const DEPTH_FORMAT: u32 = 16;
const SAMPLES: u32 = 17;
const DEPTH_AND_BOUNDS: u32 = 21;

const TARGET_ARRAY: usize = 36;

const KEEP: u32 = 1;
const ZERO: u32 = 2;
const REPLACE: u32 = 3;
const EQUAL: u32 = 3;
const LESS_EQUAL: u32 = 4;
const GREATER_EQUAL: u32 = 7;
const ALWAYS: u32 = 8;

const CUT_SHORT: &str = "a state cut short";

#[derive(Debug)]
pub(super) struct Twinned {
    pub(super) depth: Vec<u8>,
    pub(super) equal: Vec<u8>,
    pub(super) equal_depth: Vec<u8>,
    pub(super) writes: u32,
}

pub(super) fn word(data: &[u8], n: usize) -> Option<u32> {
    data.get(4 * n..4 * n + 4)?.try_into().ok().map(u32::from_le_bytes)
}

fn with(state: &[u8], kind: u32, data: &[u8]) -> Vec<u8> {
    let mut twin = state.to_vec();
    twin.extend_from_slice(&kind.to_le_bytes());
    twin.extend_from_slice(&(data.len() as u32).to_le_bytes());
    twin.extend_from_slice(data);
    twin
}

fn written(blend: Option<&[u8]>, targets: &[u8]) -> Result<u32, &'static str> {
    let of = |data: &[u8], n: usize| word(data, n).ok_or(CUT_SHORT);
    if let Some(blend) = blend
        && of(blend, 0)? != 0
    {
        return Err("its alpha says which samples it covers");
    }
    let mut writes = 0;
    for i in 0..of(targets, 8)?.min(8) as usize {
        if of(targets, i)? == 0 {
            continue;
        }
        let mask = match blend {
            None => 15,
            Some(blend) => {
                let at = 2 + 10 * if of(blend, 1)? != 0 { i } else { 0 };
                if of(blend, at)? != 0 || of(blend, at + 1)? != 0 {
                    return Err("it blends");
                }
                of(blend, at + 9)? & 15
            }
        };
        writes |= mask << (4 * i);
    }
    Ok(writes)
}

fn equal(depth: &[u8]) -> Result<Vec<u8>, &'static str> {
    const WRITTEN: usize = 1;
    const COMPARED: usize = 2;
    const STENCIL: usize = 3;
    const MASKS: usize = 4;
    const FACES: [usize; 2] = [5, 9];
    let of = |n: usize| word(depth, n).ok_or(CUT_SHORT);
    if of(0)? == 0 || of(WRITTEN)? == 0 {
        return Err("it does not test and write depth");
    }
    if !matches!(of(COMPARED)?, LESS_EQUAL | GREATER_EQUAL) {
        return Err("of two pixels at one depth, it does not keep the last");
    }
    let [read, written, ..] = of(MASKS)?.to_le_bytes();
    let mut now = vec![(WRITTEN, 0), (COMPARED, EQUAL), (MASKS, u32::from(read))];
    for face in FACES {
        let [failed, too_far, passed, compared] = [of(face)?, of(face + 1)?, of(face + 2)?, of(face + 3)?];
        if of(STENCIL)? != 0 && [failed, too_far] != [KEEP; 2] {
            return Err("its stencil changes where a test fails");
        }
        if of(STENCIL)? != 0 && read & written != 0 && compared != ALWAYS {
            return Err("its stencil test looks at what it writes");
        }
        if of(STENCIL)? != 0 && !matches!(passed, KEEP | ZERO | REPLACE) {
            return Err("its stencil counts what is drawn");
        }
        now.push((face + 2, KEEP));
    }
    let mut twin = depth.to_vec();
    for (n, value) in now {
        twin[4 * n..4 * n + 4].copy_from_slice(&value.to_le_bytes());
    }
    Ok(twin)
}

pub(super) fn twinned(state: &[u8]) -> Result<Twinned, &'static str> {
    let [mut blend, mut targets] = [None; 2];
    let (mut depth, mut depth_format, mut samples) = (None, 0, 1);
    for (kind, data) in subobjects(state) {
        match kind {
            BLEND => blend = Some(data),
            DEPTH | DEPTH_AND_BOUNDS => depth = Some((kind, data)),
            TARGETS => targets = Some(data),
            DEPTH_FORMAT => depth_format = word(data, 0).unwrap_or(0),
            SAMPLES => samples = word(data, 0).unwrap_or(0),
            _ => {}
        }
    }
    let (Some((kind, depth)), Some(targets), 1..) = (depth, targets, depth_format) else {
        return Err("no depth beside its colours");
    };
    if samples != 1 {
        return Err("more than a sample a pixel");
    }
    if kind == DEPTH_AND_BOUNDS && word(depth, 13).is_none_or(|bounded| bounded != 0) {
        return Err("it tests depth against bounds");
    }
    let (writes, equal) = (written(blend, targets)?, equal(depth)?);
    if writes == 0 {
        return Err("it writes no colour");
    }
    let colourless = |state: &[u8]| with(state, TARGETS, &[0; TARGET_ARRAY]);
    let equal = with(state, kind, &equal);
    Ok(Twinned { depth: colourless(state), equal_depth: colourless(&equal), equal, writes })
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::super::super::created::read_state;
    use super::*;

    const INVERT: u32 = 6;
    const NOT_EQUAL: u32 = 6;

    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    fn all(parts: &[(u32, Vec<u8>)]) -> Vec<u8> {
        parts.iter().fold(Vec::new(), |state, (kind, data)| with(&state, *kind, data))
    }

    fn blend(masks: [u32; 3], blended: bool) -> Vec<u8> {
        let of = |mask: u32| [u32::from(blended), 0, 2, 1, 1, 2, 1, 1, 4, mask];
        let each: Vec<u32> = masks.into_iter().chain([15; 5]).flat_map(of).collect();
        bytes(&[&[0, 1][..], &each].concat())
    }

    fn depth([written, compared]: [u32; 2], [read, stencil]: [u32; 2], failed: u32) -> Vec<u8> {
        let face = [failed, KEEP, REPLACE, NOT_EQUAL];
        bytes(&[&[1, written, compared, 1, read | stencil << 8][..], &face, &face].concat())
    }

    fn leaf() -> [(u32, Vec<u8>); 7] {
        let targets = [29, 28, 34, 0, 0, 0, 0, 0, 3];
        [
            (BLEND, blend([15, 15, 3], false)),
            (9, bytes(&[u32::MAX])),
            (DEPTH, depth([1, GREATER_EQUAL], [0x80, 0x7f], KEEP)),
            (14, bytes(&[3])),
            (TARGETS, bytes(&targets)),
            (DEPTH_FORMAT, bytes(&[20])),
            (SAMPLES, bytes(&[1, 0])),
        ]
    }

    pub(in super::super) fn of_a_leaf() -> Vec<u8> {
        all(&leaf())
    }

    #[test]
    fn a_leaf_has_a_twin_without_its_colours_and_one_where_the_depth_is_its_own() {
        const LAST: [(&str, &str); 4] = [
            ("DepthWriteMask: D3D12_DEPTH_WRITE_MASK(1)", "DepthWriteMask: D3D12_DEPTH_WRITE_MASK(0)"),
            ("DepthFunc: D3D12_COMPARISON_FUNC(7)", "DepthFunc: D3D12_COMPARISON_FUNC(3)"),
            ("StencilWriteMask: 127", "StencilWriteMask: 0"),
            ("StencilPassOp: D3D12_STENCIL_OP(3)", "StencilPassOp: D3D12_STENCIL_OP(1)"),
        ];
        let state = of_a_leaf();
        let twinned = twinned(&state).expect("twins");
        assert_eq!(twinned.writes, 0x3ff);
        let [title, first, last, proof] =
            [&state, &twinned.depth, &twinned.equal, &twinned.equal_depth].map(|state| read_state(state).describe());
        let changed = LAST.iter().fold(title.clone(), |text, (before, after)| {
            assert!(text.contains(before), "{before}: {text}");
            text.replace(before, after)
        });
        assert_eq!(last, changed);
        let before_the_targets = |text: &str| text.split("D3D12_RT_FORMAT_ARRAY").next().map(str::to_owned);
        assert_eq!(before_the_targets(&first), before_the_targets(&title));
        assert!(first.contains("NumRenderTargets: 0") && title.contains("NumRenderTargets: 3"), "{first}");
        assert_eq!(first.split_once("NumRenderTargets: 0").map(|t| t.1), title.split_once("NumRenderTargets: 3").map(|t| t.1));
        let but_the_depth = LAST.iter().fold(first.clone(), |text, (before, after)| text.replace(before, after));
        assert_eq!(proof, but_the_depth, "the proof's has the first one's programs and the last one's depth");
    }

    #[test]
    fn what_would_not_draw_the_same_twice_has_no_twins() {
        let but = |kind: u32, data: Vec<u8>| {
            let mut parts = leaf();
            parts.iter_mut().filter(|part| part.0 == kind).for_each(|part| part.1.clone_from(&data));
            twinned(&all(&parts)).map(|twinned| twinned.writes)
        };
        let [masks, all_bits] = [[0x80, 0x7f], [0x80, 0xff]];
        assert_eq!(but(DEPTH, depth([1, LESS_EQUAL], masks, KEEP)), Ok(0x3ff));
        assert_eq!(but(BLEND, blend([15, 0, 3], false)), Ok(0x30f));
        let greater = depth([1, 5], masks, KEEP);
        assert_eq!(but(DEPTH, greater), Err("of two pixels at one depth, it does not keep the last"));
        assert_eq!(but(DEPTH, depth([0, GREATER_EQUAL], masks, KEEP)), Err("it does not test and write depth"));
        assert_eq!(but(DEPTH, depth([1, GREATER_EQUAL], all_bits, KEEP)), Err("its stencil test looks at what it writes"));
        assert_eq!(but(DEPTH, depth([1, GREATER_EQUAL], masks, REPLACE)), Err("its stencil changes where a test fails"));
        let mut counts = depth([1, GREATER_EQUAL], masks, KEEP);
        counts[4 * 7..4 * 8].copy_from_slice(&INVERT.to_le_bytes());
        assert_eq!(but(DEPTH, counts), Err("its stencil counts what is drawn"));
        assert_eq!(but(BLEND, blend([15, 15, 3], true)), Err("it blends"));
        assert_eq!(but(BLEND, blend([0; 3], false)), Err("it writes no colour"));
        assert_eq!(but(BLEND, bytes(&[1, 1])), Err("its alpha says which samples it covers"));
        assert_eq!(but(TARGETS, vec![0; TARGET_ARRAY]), Err("it writes no colour"));
        assert_eq!(but(DEPTH_FORMAT, bytes(&[0])), Err("no depth beside its colours"));
        assert_eq!(but(SAMPLES, bytes(&[4, 0])), Err("more than a sample a pixel"));
        assert_eq!(but(DEPTH, vec![1; 9]), Err(CUT_SHORT));
        let bounded = |bounds: u32| {
            let mut parts = leaf().to_vec();
            parts.push((DEPTH_AND_BOUNDS, [depth([1, GREATER_EQUAL], masks, KEEP), bytes(&[bounds])].concat()));
            twinned(&all(&parts)).map(|twinned| twinned.writes)
        };
        assert_eq!([bounded(0), bounded(1)], [Ok(0x3ff), Err("it tests depth against bounds")]);
        assert!(twinned(&[]).is_err());
    }
}
