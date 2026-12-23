// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

pub(super) type Span = (u64, u64, usize);

const DEFAULT_MB: u64 = 512;
const LEAST_MB: u64 = 64;
const MOST_MB: u64 = 1 << 20;
const STEP_MB: u64 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Block {
    pub(super) class: usize,
    pub(super) there: Vec<Span>,
}

impl Block {
    fn takes(&self, at: u64, size: u64, most: u64) -> bool {
        let (top, largest) = self
            .there
            .iter()
            .fold((at + size, size.max(most)), |(top, largest), &(from, to, _)| (top.max(to), largest.max(to - from)));
        top <= largest
    }

    pub(super) fn within(&self, most: u64) -> bool {
        self.takes(0, 0, most)
    }
}

pub(super) fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let most = most_of(std::env::var("COROQ_ALIAS_HEAP_MAX_MB").ok().as_deref());
        if most == u64::MAX {
            tracing::info!("alias pool blocks: one for each kind of member, whatever its size (COROQ_ALIAS_HEAP_MAX_MB=0)");
        } else {
            tracing::info!(
                "alias pool blocks: at most {} MB each, but the size of a larger member where there is one, so that past \
                 the card's room Windows moves a part of the pool and not all of it (COROQ_ALIAS_HEAP_MAX_MB: \
                 {DEFAULT_MB} unless set, {LEAST_MB} at the least, 0 one block for each kind)",
                most >> 20
            );
        }
        most
    })
}

fn most_of(asked: Option<&str>) -> u64 {
    match asked.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => u64::MAX,
        asked => (asked.unwrap_or(DEFAULT_MB).clamp(LEAST_MB, MOST_MB) / STEP_MB * STEP_MB) << 20,
    }
}

pub(super) fn find(
    blocks: &[Block],
    class: usize,
    size: u64,
    most: u64,
    mut lowest: impl FnMut(usize, &[Span]) -> Option<u64>,
) -> Option<(usize, u64)> {
    blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| block.class == class)
        .find_map(|(n, block)| lowest(n, &block.there).filter(|&at| block.takes(at, size, most)).map(|at| (n, at)))
}

pub(super) fn put(blocks: &mut Vec<Block>, (n, at): (usize, u64), class: usize, size: u64, member: usize) {
    if n == blocks.len() {
        blocks.push(Block { class, there: Vec::new() });
    }
    blocks[n].there.push((at, at + size, member));
}

pub(super) fn block_of(blocks: &[Block], members: usize) -> Vec<usize> {
    let mut of = vec![0; members];
    for (n, block) in blocks.iter().enumerate() {
        for &(_, _, i) in &block.there {
            of[i] = n;
        }
    }
    of
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub(super) bytes: u64,
    pub(super) alignment: u64,
    pub(super) flags: i32,
}

pub(super) fn take_again<H>(aside: &mut Vec<H>, wanted: Shape, shape: impl Fn(&H) -> Shape) -> Option<H> {
    let (_, n) = aside
        .iter()
        .enumerate()
        .filter_map(|(n, heap)| {
            let had = shape(heap);
            (had.flags == wanted.flags && had.alignment >= wanted.alignment && had.bytes >= wanted.bytes)
                .then_some((had.bytes, n))
        })
        .min()?;
    Some(aside.remove(n))
}

pub(super) fn set_aside<H>(aside: &mut Vec<H>, retired: Vec<H>, shape: impl Fn(&H) -> Shape) -> Vec<H> {
    let bytes = |heaps: &[H], flags: i32| heaps.iter().map(&shape).filter(|s| s.flags == flags).map(|s| s.bytes).sum::<u64>();
    let mut larger: Vec<i32> = retired.iter().map(|h| shape(h).flags).collect();
    larger.sort_unstable();
    larger.dedup();
    larger.retain(|&flags| bytes(&retired, flags) > bytes(aside, flags));
    let of_larger = |h: &H| larger.contains(&shape(h).flags);
    let (mut let_go, kept): (Vec<H>, Vec<H>) = std::mem::take(aside).into_iter().partition(of_larger);
    let (taken, smaller): (Vec<H>, Vec<H>) = retired.into_iter().partition(of_larger);
    let_go.extend(smaller);
    aside.extend(kept);
    aside.extend(taken);
    let_go
}

#[cfg(test)]
mod tests {
    use super::super::{
        Console, Gathered, One, PAGE, RuleTable, buffer_desc, buffer_pages, bytes_of, facts_of, formats, in_blocks,
        pack_within, packing, read_sources,
    };
    use super::*;

    const MB: u64 = 1 << 20;
    const P: u64 = PAGE as u64;
    const LIMITS: [u64; 4] = [64 * MB, 128 * MB, 512 * MB, u64::MAX];

    struct Numbers(u64);

    impl Numbers {
        fn next(&mut self, below: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % below
        }
    }

    fn one(n: usize, size: u64) -> One {
        One { address: (n + 1) * PAGE, desc: buffer_desc(size), size, alignment: P, heap: 0, start: None }
    }

    fn same(shares: &[(usize, usize)], n: usize) -> Vec<Vec<bool>> {
        let mut table = vec![vec![false; n]; n];
        for &(i, j) in shares {
            table[i][j] = true;
            table[j][i] = true;
        }
        table
    }

    fn packed(ones: &[One]) -> Vec<packing::Packed> {
        ones.iter()
            .map(|o| packing::Packed { size: o.size, alignment: o.alignment, heap: o.heap, address: o.address })
            .collect()
    }

    fn respects(ones: &[One], (offsets, placed): &(Vec<u64>, Vec<Block>), shares: &[Vec<bool>], most: u64) -> bool {
        packing::layout_respects(&packed(ones), offsets, placed, shares, |_, _| u64::MAX, most)
    }

    fn pool(seed: u64) -> (Vec<One>, Vec<Vec<bool>>, Vec<Vec<u64>>) {
        let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15 ^ (seed + 1));
        let ones: Vec<One> = (0..70)
            .map(|n| {
                let size = match numbers.next(20) {
                    0 => (520 + numbers.next(300)) * MB,
                    1..8 => (1 + numbers.next(180)) * MB,
                    _ => (1 + numbers.next(400)) * P,
                };
                One {
                    alignment: if numbers.next(8) == 0 { 4 * MB } else { P },
                    heap: numbers.next(3) as usize,
                    ..one(n, size)
                }
            })
            .collect();
        let n = ones.len();
        let (mut shares, mut room) = (vec![vec![false; n]; n], vec![vec![0; n]; n]);
        for i in 0..n {
            for j in i + 1..n {
                let smaller = ones[i].size.min(ones[j].size);
                let may = numbers.next(2) == 0;
                let bytes = if numbers.next(3) == 0 { numbers.next(smaller + 1) } else { smaller };
                (shares[i][j], shares[j][i]) = (may, may);
                (room[i][j], room[j][i]) = (bytes, bytes);
            }
        }
        (ones, shares, room)
    }

    #[test]
    fn members_lie_whole_aligned_and_only_over_those_they_may_share_with() {
        for seed in 0..40 {
            let (ones, shares, room) = pool(seed);
            for most in LIMITS {
                let (offsets, placed) = pack_within(&ones, &shares, Some(&room), most);
                assert!(
                    packing::layout_respects(&packed(&ones), &offsets, &placed, &shares, |i, j| room[i][j], most),
                    "{seed} {most}"
                );
                let of = block_of(&placed, ones.len());
                for (i, a) in ones.iter().enumerate() {
                    assert_eq!(offsets[i] % a.alignment, 0);
                    assert_eq!(placed[of[i]].class, a.heap);
                    let end = placed[of[i]].there.iter().map(|p| p.1).max().unwrap();
                    let largest = placed[of[i]].there.iter().map(|p| ones[p.2].size).max().unwrap();
                    assert!(offsets[i] + a.size <= end && (end <= most || end == largest));
                    for (j, b) in ones.iter().enumerate().skip(i + 1).filter(|&(j, _)| of[i] == of[j]) {
                        let over = (offsets[i] + a.size).min(offsets[j] + b.size).saturating_sub(offsets[i].max(offsets[j]));
                        assert!(over == 0 || (shares[i][j] && over <= room[i][j]), "{seed} {most} {i} {j}");
                    }
                }
            }
        }
    }

    #[test]
    fn without_a_limit_members_lie_where_one_heap_for_each_kind_had_them() {
        fn one_heap(ones: &[One], shares: &[Vec<bool>], room: &[Vec<u64>]) -> Vec<u64> {
            let mut order: Vec<usize> = (0..ones.len()).collect();
            order.sort_by_key(|&i| (std::cmp::Reverse(ones[i].size), ones[i].address));
            let mut offsets = vec![0; ones.len()];
            for (done, &i) in order.iter().enumerate() {
                let there: Vec<usize> = order[..done].iter().copied().filter(|&j| ones[j].heap == ones[i].heap).collect();
                let mut ends: Vec<u64> = there.iter().map(|&j| offsets[j] + ones[j].size).chain([0]).collect();
                ends.sort_unstable();
                offsets[i] = ends
                    .into_iter()
                    .map(|end| end.next_multiple_of(ones[i].alignment))
                    .find(|&at| {
                        there.iter().all(|&j| {
                            let over = (at + ones[i].size).min(offsets[j] + ones[j].size).saturating_sub(at.max(offsets[j]));
                            over == 0 || (shares[i][j] && over <= room[i][j])
                        })
                    })
                    .unwrap();
            }
            offsets
        }
        for seed in 0..20 {
            let (ones, shares, room) = pool(seed);
            let (offsets, placed) = pack_within(&ones, &shares, Some(&room), u64::MAX);
            assert_eq!(offsets, one_heap(&ones, &shares, &room));
            assert_eq!(placed.len(), 3);
        }
    }

    #[test]
    fn a_member_larger_than_a_block_gets_one_of_its_own_size_and_shares_it() {
        let ones = [one(0, 700 * MB), one(1, 600 * MB), one(2, 100 * MB), one(3, 100 * MB)];
        let shares = same(&[(0, 1), (0, 2)], 4);
        let laid = pack_within(&ones, &shares, None, 512 * MB);
        assert!(respects(&ones, &laid, &shares, 512 * MB));
        assert_eq!(block_of(&laid.1, 4), [0, 0, 0, 1]);
        assert_eq!(laid.0, [0, 0, 600 * MB, 0]);
        assert_eq!(super::super::heap_bytes(&ones, &laid.1[0].there), (700 * MB, P));
        assert_eq!(super::super::heap_bytes(&ones, &laid.1[1].there), (100 * MB, P));
    }

    #[test]
    fn a_larger_member_joins_a_block_only_where_it_covers_the_rest() {
        let small = Block { class: 0, there: vec![(0, 100 * MB, 0), (400 * MB, 500 * MB, 1)] };
        assert!(small.takes(0, 700 * MB, 512 * MB));
        assert!(!small.takes(P, 700 * MB, 512 * MB));
        assert!(small.takes(500 * MB, 12 * MB, 512 * MB));
        assert!(!small.takes(500 * MB, 12 * MB + P, 512 * MB));
        assert!(small.takes(500 * MB, 900 * MB, u64::MAX));
        let large = Block { class: 0, there: vec![(0, 700 * MB, 0)] };
        assert!(large.within(512 * MB) && large.takes(600 * MB, 100 * MB, 512 * MB));
        assert!(!large.takes(700 * MB, P, 512 * MB));
        assert!(!Block { class: 0, there: vec![(P, 700 * MB, 0)] }.within(512 * MB));
    }

    #[test]
    fn members_that_share_still_do_once_the_pool_is_cut() {
        let ones: Vec<One> = (0..12).map(|n| one(n, 200 * MB)).collect();
        let shares = same(&[(0, 1), (2, 3), (4, 5), (6, 7), (8, 9), (10, 11)], 12);
        for (most, blocks, largest) in [(u64::MAX, 1, 1200), (512 * MB, 3, 400), (64 * MB, 6, 200)] {
            let laid = pack_within(&ones, &shares, None, most);
            assert!(respects(&ones, &laid, &shares, most));
            let bytes: Vec<u64> = laid.1.iter().map(|b| super::super::heap_bytes(&ones, &b.there).0 / MB).collect();
            assert_eq!((bytes.len(), bytes.iter().max(), bytes.iter().sum()), (blocks, Some(&largest), 1200u64));
        }
    }

    #[test]
    fn every_order_of_packing_respects_the_blocks() {
        for seed in 0..12 {
            let (ones, shares, room) = pool(seed);
            let packed = packed(&ones);
            let mut order: Vec<usize> = (0..ones.len()).collect();
            order.sort_by_key(|&i| (std::cmp::Reverse(ones[i].size), ones[i].address));
            let hints: Vec<u64> = (0..ones.len() as u64).map(|n| n * 37 * P).collect();
            let expanded = vec![false; ones.len()];
            for most in LIMITS {
                let first = pack_within(&ones, &shares, Some(&room), most);
                let bytes = |placed: &[Block]| placed.iter().map(|b| super::super::heap_bytes(&ones, &b.there).0).sum::<u64>();
                let before = bytes(&first.1);
                let (offsets, placed) =
                    packing::multi_order_pack(&packed, most, &order, &hints, &expanded, &shares, |i, j| room[i][j], true, first);
                assert!(packing::layout_respects(&packed, &offsets, &placed, &shares, |i, j| room[i][j], most));
                assert!(bytes(&placed) <= before);
            }
        }
    }

    #[test]
    fn a_layout_that_breaks_a_rule_is_told_apart() {
        let ones = [one(0, 4 * P), one(1, 4 * P), One { heap: 1, ..one(2, P) }];
        let shares = same(&[], 3);
        let good = || pack_within(&ones, &shares, None, 64 * MB);
        assert!(respects(&ones, &good(), &shares, 64 * MB));
        assert!(respects(&ones, &good(), &shares, 8 * P));
        assert!(!respects(&ones, &good(), &shares, 7 * P));
        let broken = |change: &dyn Fn(&mut Vec<u64>, &mut Vec<Block>)| {
            let (mut offsets, mut placed) = good();
            change(&mut offsets, &mut placed);
            !respects(&ones, &(offsets, placed), &shares, 64 * MB)
        };
        assert!(broken(&|offsets, placed| {
            offsets[1] = 3 * P;
            placed[0].there[1] = (3 * P, 7 * P, 1);
        }));
        assert!(broken(&|offsets, placed| {
            offsets[1] = 4 * P + 1;
            placed[0].there[1] = (4 * P + 1, 8 * P + 1, 1);
        }));
        assert!(broken(&|offsets, _| offsets[1] = 0));
        assert!(broken(&|_, placed| placed[0].there[1].1 = 5 * P));
        assert!(broken(&|_, placed| placed[1].there.clear()));
        assert!(broken(&|_, placed| placed.push(Block { class: 1, there: vec![(0, P, 2)] })));
        assert!(broken(&|_, placed| placed[1].class = 0));
    }

    #[test]
    fn a_buffer_moved_off_a_texture_opens_another_block_when_its_own_is_full() {
        let texture = One { desc: Default::default(), ..one(0, 40 * MB) };
        let ones = [texture, one(1, 40 * MB)];
        let shares = same(&[(0, 1)], 2);
        let pages: Vec<Console> = ones.iter().map(|o| Console { on_pages: Vec::new(), bytes: o.size }).collect();
        for (most, blocks, offset) in [(u64::MAX, [0, 0], 40 * MB), (128 * MB, [0, 0], 40 * MB), (64 * MB, [0, 1], 0)] {
            let (offsets, placed) = pack_within(&ones, &shares, None, most);
            assert_eq!((offsets.as_slice(), placed.len()), ([0, 0].as_slice(), 1));
            let laid = buffer_pages::protect(&ones, &pages, &shares, None, most, offsets, placed);
            assert!(respects(&ones, &laid, &same(&[], 2), most));
            assert_eq!((block_of(&laid.1, 2).as_slice(), laid.0[1]), (blocks.as_slice(), offset));
        }
    }

    #[test]
    fn what_the_blocks_take_counts_the_buffers_moved_off_the_textures() {
        let ones = vec![One { desc: Default::default(), ..one(0, 40 * MB) }, one(1, 30 * MB)];
        let shares = same(&[(0, 1)], 2);
        let table = RuleTable {
            any: shares.clone(),
            shares,
            refused: [0; 3],
            same_layout_sharing: 0,
            reads: Vec::new(),
            read_through_left: 0,
        };
        let console = ones.iter().map(|o| Console { on_pages: Vec::new(), bytes: o.size }).collect();
        let all = vec![vec![[0, 0]]; 2];
        let there = Gathered { members: 2, one_heap: true, under: Vec::new(), ones, all, console, table };
        let packed = pack_within(&there.ones, &there.table.shares, None, super::most()).1;
        let laid = in_blocks(&there, &formats::Policy::current().without_own());
        assert_eq!([bytes_of(&there.ones, &packed), bytes_of(&there.ones, &laid.placed)], [40 * MB, 70 * MB]);
        assert_eq!(laid.cut, 40 * MB);
    }

    #[test]
    fn a_copy_read_under_another_layout_keeps_its_writer_and_lies_apart_from_it() {
        let ones = [one(0, 300 * MB), one(1, 300 * MB), one(2, 300 * MB)];
        let page = |n: usize| vec![[n, 0]];
        let (pages, any) = ([page(0), page(0), page(0)], same(&[(0, 1), (0, 2), (1, 2)], 3));
        let shares = same(&[(0, 2)], 3);
        for (most, blocks) in [(u64::MAX, [0, 0, 0]), (512 * MB, [0, 1, 0])] {
            let laid = pack_within(&ones, &shares, None, most);
            assert!(respects(&ones, &laid, &shares, most));
            let of = block_of(&laid.1, 3);
            assert_eq!(of, blocks);
            assert!(of[0] != of[1] || laid.0[0].abs_diff(laid.0[1]) >= 300 * MB);
            assert_eq!(read_sources(&ones, &[(1, 0)]), [(ones[1].address, ones[0].address)].into());
            let spans: Vec<(usize, u64, u64)> = (0..3).map(|i| (of[i], laid.0[i], laid.0[i] + ones[i].size)).collect();
            assert!(facts_of(&pages, &any, &spans).iter().all(|f| f.partial == 0 && f.partners == 2));
        }
    }

    #[test]
    fn members_at_the_same_offset_of_two_blocks_are_not_laid_over_one_another() {
        let pages = [vec![[0, 0], [1, 0]], vec![[1, 0], [2, 0]]];
        let any = same(&[(0, 1)], 2);
        let laid = |spans: [(usize, u64, u64); 2]| facts_of(&pages, &any, &spans).iter().map(|f| f.laid).collect::<Vec<_>>();
        assert_eq!(laid([(0, 0, 2 * P), (0, P, 3 * P)]), [1, 1]);
        assert_eq!(laid([(0, 0, 2 * P), (1, 0, 2 * P)]), [0, 0]);
    }

    #[test]
    fn a_heap_set_aside_serves_only_its_own_kind_and_the_smallest_that_fits_goes_first() {
        const TARGETS: i32 = 0x84;
        const TEXTURES: i32 = 0x44;
        const BUFFERS: i32 = 0xc0;
        let shape = |bytes, alignment, flags| Shape { bytes, alignment, flags };
        let of = |s: &Shape| *s;
        let mut aside = vec![shape(512 * MB, P, TARGETS), shape(300 * MB, P, TARGETS), shape(512 * MB, 4 * MB, TEXTURES)];
        assert_eq!(take_again(&mut aside, shape(256 * MB, P, BUFFERS), of), None);
        assert_eq!(take_again(&mut aside, shape(100 * MB, 4 * MB, TARGETS), of), None);
        assert_eq!(take_again(&mut aside, shape(256 * MB, P, TARGETS), of), Some(shape(300 * MB, P, TARGETS)));
        assert_eq!(take_again(&mut aside, shape(256 * MB, P, TARGETS), of), Some(shape(512 * MB, P, TARGETS)));
        assert_eq!(take_again(&mut aside, shape(P, P, TARGETS), of), None);
        assert_eq!(take_again(&mut aside, shape(512 * MB + P, P, TEXTURES), of), None);
        assert_eq!(take_again(&mut aside, shape(P, P, TEXTURES), of), Some(shape(512 * MB, 4 * MB, TEXTURES)));
        assert!(aside.is_empty());

        let retired = vec![shape(512 * MB, P, TARGETS), shape(90 * MB, P, TARGETS), shape(8 * MB, P, TEXTURES)];
        assert!(set_aside(&mut aside, retired.clone(), of).is_empty());
        assert_eq!(aside, retired);
        let smaller = vec![shape(600 * MB, P, TARGETS), shape(P, P, BUFFERS)];
        assert_eq!(set_aside(&mut aside, smaller, of), [shape(600 * MB, P, TARGETS)]);
        assert_eq!(aside.len(), 4);
        let let_go = set_aside(&mut aside, vec![shape(400 * MB, P, TARGETS), shape(300 * MB, P, TARGETS)], of);
        assert_eq!(let_go, retired[..2]);
        assert_eq!(
            aside,
            [
                shape(8 * MB, P, TEXTURES),
                shape(P, P, BUFFERS),
                shape(400 * MB, P, TARGETS),
                shape(300 * MB, P, TARGETS)
            ]
        );
    }

    #[test]
    fn the_system_takes_every_member_where_the_layout_puts_it() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::Win32::Graphics::Dxgi::*;

        let device = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let adapter: IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("WARP device");
            device.expect("WARP device")
        };
        let picture = |width: u64, height: u32, format, samples, flags| D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let target = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        let both = target | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let descs = [
            picture(1920, 1080, DXGI_FORMAT_R16G16B16A16_FLOAT, 1, both),
            picture(960, 540, DXGI_FORMAT_R11G11B10_FLOAT, 1, both),
            picture(640, 360, DXGI_FORMAT_R8G8B8A8_UNORM, 4, target),
            picture(960, 540, DXGI_FORMAT_D32_FLOAT, 1, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL),
            picture(1024, 1024, DXGI_FORMAT_R16G16B16A16_FLOAT, 1, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS),
            picture(480, 270, DXGI_FORMAT_R8G8B8A8_UNORM, 1, D3D12_RESOURCE_FLAG_NONE),
            buffer_desc(5 * MB + 17),
            buffer_desc(3 * P),
        ];
        let kinds = [
            D3D12_HEAP_FLAG_ALLOW_ONLY_RT_DS_TEXTURES,
            D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES,
            D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        ];
        let ones: Vec<One> = (0..24)
            .map(|n| {
                let desc = descs[n % descs.len()];
                let info = unsafe { device.GetResourceAllocationInfo(0, &[desc]) };
                One { desc, alignment: info.Alignment.max(P), heap: super::super::kind(&desc), ..one(n, info.SizeInBytes) }
            })
            .collect();
        let pairs: Vec<(usize, usize)> = (0..24).flat_map(|i| (i + 8..24).step_by(8).map(move |j| (i, j))).collect();
        for shares in [same(&pairs, 24), same(&[], 24)] {
            let laid = pack_within(&ones, &shares, None, 12 * MB);
            assert!(respects(&ones, &laid, &shares, 12 * MB));
            assert!(laid.1.iter().any(|b| b.there.iter().any(|p| p.1 > 12 * MB)));
            assert!(ones.iter().any(|o| o.alignment > P));
            for block in &laid.1 {
                let (bytes, alignment) = super::super::heap_bytes(&ones, &block.there);
                let desc = D3D12_HEAP_DESC {
                    SizeInBytes: bytes,
                    Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    Alignment: alignment,
                    Flags: kinds[block.class],
                };
                let mut heap: Option<ID3D12Heap> = None;
                unsafe { device.CreateHeap(&desc, &mut heap) }.expect("a block");
                let heap = heap.expect("a block");
                assert_eq!(super::super::heap_shape(&heap), Shape { bytes, alignment, flags: kinds[block.class].0 });
                for &(at, _, i) in &block.there {
                    let mut made: Option<ID3D12Resource> = None;
                    let state = D3D12_RESOURCE_STATE_COMMON;
                    unsafe { device.CreatePlacedResource(&heap, at, &ones[i].desc, state, None, &mut made) }.expect("a member");
                    assert!(made.is_some());
                }
            }
        }
    }

    #[test]
    fn the_size_of_a_block_is_read_from_the_switch() {
        for (asked, most) in [
            (None, 512 * MB),
            (Some("words"), 512 * MB),
            (Some(" 256 "), 256 * MB),
            (Some("130"), 128 * MB),
            (Some("1"), 64 * MB),
            (Some("0"), u64::MAX),
            (Some("18446744073709551615"), 1 << 40),
        ] {
            assert_eq!(most_of(asked), most);
        }
    }
}
