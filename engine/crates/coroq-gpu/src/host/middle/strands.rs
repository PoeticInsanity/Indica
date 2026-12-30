// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    D3D12_RESOURCE_STATES, D3D12_ROOT_PARAMETER_TYPE_SRV, D3D12_ROOT_PARAMETER_TYPE_UAV, D3D12_SHADER_BYTECODE, ID3D12CommandList,
    ID3D12GraphicsCommandList, ID3D12PipelineState, ID3D12Resource, ID3D12RootSignature,
};

use super::ahead::Copies;
use super::compiled::{self, with_the_engine};
use super::{Why, lock};
use crate::diag::turns::Turns;
use crate::host::sends::changes_state;
use crate::host::{Host, retire, root_param_constants, root_param_descriptor, root_signature_from_params, transition};
use crate::memory::host_pools::Pool;
use crate::memory::shadow::Shadow;
use crate::presentation::between::{Carries, Grown, Points};
use crate::submission::barriers::card_writes::{Before, finish};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_HAIR";
const SOURCE: &str = include_str!("strands.hlsl");
const WORDS: usize = 16;
const AT_ONCE: u32 = 64;
const WIDEST: f32 = 0.5;
const SINCE_THE_ONE_BETWEEN: f32 = 0.5;

static TURNS: Turns = Turns::of(SWITCH);
static TOLD: AtomicU64 = AtomicU64::new(0);
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static PASS: OnceLock<Option<Pass>> = OnceLock::new();
static COUNTED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Kept {
    buffer: ID3D12Resource,
    size: u64,
}

unsafe impl Send for Kept {}

struct Pass {
    root: ID3D12RootSignature,
    program: ID3D12PipelineState,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

#[cfg(test)]
pub(super) fn with_the_engine_for_test() -> (&'static [u8], &'static str) {
    (with_the_engine!("strands"), SOURCE)
}

fn made(host: &Host) -> windows::core::Result<Pass> {
    let parameters = [
        root_param_constants(0, WORDS as u32),
        root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
    ];
    let root = root_signature_from_params(&host.device, &parameters)?;
    let code = compiled::code(with_the_engine!("strands"), SOURCE)?;
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(&root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    let program = unsafe { host.device.CreateComputePipelineState(&desc) }?;
    Ok(Pass { root, program })
}

fn pass() -> Option<&'static Pass> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    fn make() {
        let refused = |e: &windows::core::Error| {
            tracing::warn!(target: "coroq_gpu::host", "the image in the middle: strands of hair stay as the title's image has them ({e})");
        };
        _ = PASS.set(crate::host::host().and_then(|host| made(host).inspect_err(refused).ok()));
    }
    if !ASKED.swap(true, Ordering::Relaxed) {
        let aside = || std::thread::Builder::new().name("coroq-middle-hair".into()).spawn(make);
        if cfg!(test) || aside().is_err() {
            make();
        }
    }
    PASS.get()?.as_ref()
}

fn kept(host: &Host, size: u64) -> Option<ID3D12Resource> {
    let mut kept = lock(&KEPT);
    if kept.as_ref().is_none_or(|kept| kept.size < size) {
        let size = size.next_power_of_two();
        let made = Kept { buffer: host.uav_buffer(Pool::Copies, size)?, size };
        kept.replace(made).into_iter().for_each(|old| retire(old.buffer));
    }
    kept.as_ref().map(|kept| kept.buffer.clone())
}

pub(super) fn stores(buffer: &ID3D12Resource) -> bool {
    unsafe { buffer.GetDesc() }.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Goes {
    of: Points,
    ahead: f32,
    since: f32,
    whole: f32,
}

impl Goes {
    fn on(of: Points, [ahead, since]: [f32; 2], told: &[Range<u64>]) -> Goes {
        let place = of.place();
        let halved = told.iter().any(|told| told.start <= place.start && place.end <= told.end);
        Goes { of, ahead, since, whole: if halved { 1.0 / SINCE_THE_ONE_BETWEEN } else { 1.0 } }
    }

    fn words(&self, limbs: usize) -> [u32; WORDS] {
        let Goes { of, ahead, since, whole } = self;
        let row = |[x, y, z]: [f32; 3], last: &f32| [x, y, z, *last].map(f32::to_bits);
        let limbs = if of.worn { limbs as u32 } else { 0 };
        let words =
            [row(of.on, since), [WIDEST.to_bits(), of.many, limbs, ahead.to_bits()], row(of.low, whole), row(of.cell, &0.0)];
        std::array::from_fn(|n| words[n / 4][n % 4])
    }
}

fn limbs_told(host: &Host, limbs: &[Carries]) -> Option<ID3D12Resource> {
    let (table, at) = host.upload_buffer(Pool::Upload, size_of_val(limbs) as u64)?;
    unsafe { std::ptr::copy_nonoverlapping(limbs.as_ptr(), at.cast(), limbs.len()) };
    Some(table)
}

struct Part {
    copy: Arc<Shadow>,
    on_the_card: u64,
    beside: u64,
    goes: Goes,
}

pub(super) struct Strands {
    parts: Vec<Part>,
    limbs: Vec<Carries>,
    bytes: u64,
    points: [u64; 2],
}

impl Strands {
    pub(super) fn of(Grown { points: all, limbs, ahead }: Grown, since: f32, told: &[Range<u64>]) -> Option<Strands> {
        if all.is_empty() || pass().is_none() {
            return None;
        }
        let mut copies = Copies::beside(all.iter().map(Points::place).collect());
        let (mut parts, mut bytes, mut points) = (Vec::with_capacity(all.len()), 0, [0; 2]);
        for of in all {
            let known = copies.holding(&of.place()).filter(|(copy, _)| stores(&copy.buffer));
            points[usize::from(known.is_none())] += u64::from(of.many);
            if let Some((copy, on_the_card)) = known {
                parts.push(Part { copy: copy.clone(), on_the_card, beside: bytes, goes: Goes::on(of, [ahead, since + ahead], told) });
                bytes += of.bytes();
            }
        }
        Some(Strands { parts, limbs, bytes, points })
    }

    pub(super) fn since_the_one_between(points: Vec<Points>) -> Option<Strands> {
        Strands::of(Grown { points, ..Grown::default() }, SINCE_THE_ONE_BETWEEN, &[])
    }

    pub(super) fn places(&self) -> impl Iterator<Item = Range<u64>> + '_ {
        self.parts.iter().map(|part| part.goes.of.place())
    }

    pub(super) fn count(&self) {
        COUNTED.iter().zip(self.points).for_each(|(all, points)| _ = all.fetch_add(points, Ordering::Relaxed));
    }

    fn copies(&self) -> impl Iterator<Item = &Arc<Shadow>> {
        let first = |n: usize| self.parts[..n].iter().all(|before| !Arc::ptr_eq(&before.copy, &self.parts[n].copy));
        (0..self.parts.len()).filter(move |&n| first(n)).map(|n| &self.parts[n].copy)
    }

    fn moves(&self, list: &ID3D12GraphicsCommandList, kept: &ID3D12Resource, [title, ours]: [[D3D12_RESOURCE_STATES; 2]; 2]) {
        let mut barriers = vec![transition(kept, ours[0], ours[1])];
        let copies = self.copies().filter(|copy| changes_state(&copy.buffer));
        barriers.extend(copies.map(|copy| transition(&copy.buffer, title[0], title[1])));
        unsafe { list.ResourceBarrier(&barriers) };
        finish(list, Before::Compute);
    }

    fn go_on(&self, list: &ID3D12GraphicsCommandList, pass: &Pass, kept: &ID3D12Resource, limbs: Option<&ID3D12Resource>) {
        for Part { copy, on_the_card, beside, goes } in &self.parts {
            unsafe { list.CopyBufferRegion(kept, *beside, &copy.buffer, *on_the_card, goes.of.bytes()) };
        }
        let title = [D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS];
        let ours = [D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE];
        self.moves(list, kept, [title, ours]);
        unsafe {
            list.SetComputeRootSignature(&pass.root);
            list.SetPipelineState(&pass.program);
            list.SetComputeRootShaderResourceView(3, limbs.unwrap_or(kept).GetGPUVirtualAddress());
        }
        for Part { copy, on_the_card, beside, goes } in &self.parts {
            let words = goes.words(self.limbs.len());
            unsafe {
                list.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
                list.SetComputeRootShaderResourceView(1, kept.GetGPUVirtualAddress() + beside);
                list.SetComputeRootUnorderedAccessView(2, copy.buffer.GetGPUVirtualAddress() + on_the_card);
                list.Dispatch(goes.of.many.div_ceil(AT_ONCE), 1, 1);
            }
        }
    }

    fn go_back(&self, list: &ID3D12GraphicsCommandList, kept: &ID3D12Resource) {
        for Part { copy, on_the_card, beside, goes } in &self.parts {
            unsafe { list.CopyBufferRegion(&copy.buffer, *on_the_card, kept, *beside, goes.of.bytes()) };
        }
    }

    pub(super) fn told(&self, host: &Host, number: u64) -> Option<ID3D12CommandList> {
        if self.parts.is_empty() {
            return None;
        }
        let (pass, kept) = (pass()?, kept(host, self.bytes)?);
        let (name, held) = ("layer: hair, told where the image in the middle had it", self.copies().cloned().collect());
        let list = host.recorded_beside(number, name, held, |list| self.go_on(list, pass, &kept, None))?;
        TOLD.fetch_add(self.parts.iter().map(|part| u64::from(part.goes.of.many)).sum(), Ordering::Relaxed);
        Some(list)
    }

    pub(super) fn lists(&self, host: &Host, number: u64) -> Result<[Option<ID3D12CommandList>; 2], Why> {
        if self.parts.is_empty() {
            return Ok([None, None]);
        }
        let (pass, kept) = (pass().ok_or(Why::Room)?, kept(host, self.bytes).ok_or(Why::Room)?);
        let held = || self.copies().cloned().collect();
        let [on, back] = ["layer: hair, a part of its own step on, for the image in the middle", "layer: hair, back as the title left it"];
        let limbs = (!self.limbs.is_empty()).then(|| limbs_told(host, &self.limbs).ok_or(Why::Room)).transpose()?;
        let on = host.recorded_beside(number, on, held(), |list| self.go_on(list, pass, &kept, limbs.as_ref()));
        limbs.into_iter().for_each(retire);
        let on = on.ok_or(Why::Room)?;
        let back = host.recorded_beside(number, back, held(), |list| self.go_back(list, &kept)).ok_or(Why::Room)?;
        Ok([Some(on), Some(back)])
    }
}

pub(super) fn tells() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    let asked = || {
        let on = !std::env::var(SWITCH).is_ok_and(|asked| matches!(asked.trim(), "0" | "off" | "false"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the image after it is told where it had each point of hair, so that hair is blurred as far as \
             the head that wears it ({SWITCH}: 0 as if it had made the whole step)"
        );
        on
    };
    *ON.get_or_init(asked) && TURNS.on()
}

pub(super) fn told_taken() -> u64 {
    TOLD.swap(0, Ordering::Relaxed)
}

pub(super) fn taken() -> [u64; 2] {
    COUNTED.each_ref().map(|points| points.swap(0, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::{D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ};

    use super::*;
    use crate::device::primitive::{decode_half, encode_half};
    use crate::host::half_probe::{buffer, read_back};
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const AHEAD: f32 = 0.5;
    const SINCE: f32 = 1.0 + AHEAD;
    const LOW: [f32; 3] = [-0.25, -0.5, -1.0];
    const REACH: [f32; 3] = [0.5, 1.0, 2.0];
    const CELLS: f32 = 65535.0;
    const STILL: [[f32; 4]; 3] = [[0.0; 4]; 3];
    const HEAD: [f32; 3] = [0.0, 0.0, 0.6];
    const ARM: [[f32; 3]; 2] = [[0.15, 0.0, 0.1], [0.15, 0.0, -0.2]];
    const RAISED: [[f32; 3]; 2] = [[0.15, 0.0, 0.3], [0.1, 0.0, 0.6]];
    const OF_EACH: usize = 40;

    fn of(points: &[[u32; 4]], limbs: &[Carries]) -> Points {
        let (on, cell) = (REACH.map(|n| AHEAD * CELLS / n), REACH.map(|n| n / CELLS));
        Points { at: 0, many: points.len() as u32, on, low: LOW, cell, worn: !limbs.is_empty() }
    }

    fn moved(points: &[[u32; 4]], limbs: &[Carries]) -> Vec<[u32; 4]> {
        goes_on(points, limbs, Goes::on(of(points, limbs), [AHEAD, SINCE], &[]))
    }

    fn goes_on(points: &[[u32; 4]], limbs: &[Carries], goes: Goes) -> Vec<[u32; 4]> {
        let host = crate::host::host().expect("a device");
        let pass = made(host).expect("the program");
        let size = size_of_val(points) as u64;
        let held = buffer(&host.device, size, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ, D3D12_RESOURCE_FLAG_NONE).unwrap();
        unsafe {
            let mut at = std::ptr::null_mut();
            held.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(points.as_ptr(), at.cast(), points.len());
            held.Unmap(0, None);
        }
        let body = (!limbs.is_empty()).then(|| limbs_told(host, limbs).expect("room for them"));
        let words = goes.words(limbs.len());
        read_back(&host.device, &host.queues[0], points.len(), |list, written| {
            unsafe {
                list.SetComputeRootSignature(&pass.root);
                list.SetPipelineState(&pass.program);
                list.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
                list.SetComputeRootShaderResourceView(1, held.GetGPUVirtualAddress());
                list.SetComputeRootUnorderedAccessView(2, written);
                list.SetComputeRootShaderResourceView(3, body.as_ref().unwrap_or(&held).GetGPUVirtualAddress());
                list.Dispatch(goes.of.many.div_ceil(AT_ONCE), 1, 1);
            }
            Ok((pass, held, body))
        })
        .expect("the points come back")
    }

    fn point(at: [f32; 3], step: [f32; 3]) -> [u32; 4] {
        std::array::from_fn(|n| match at.get(n) {
            Some(at) => ((at - LOW[n]) / REACH[n] * CELLS).round() as u32 | u32::from(encode_half(step[n])) << 16,
            None => 0,
        })
    }

    fn place(of: &[u32; 4]) -> [f32; 3] {
        std::array::from_fn(|n| LOW[n] + (of[n] & 0xffff) as f32 * REACH[n] / CELLS)
    }

    fn step(of: &[u32; 4]) -> [f32; 3] {
        std::array::from_fn(|n| decode_half((of[n] >> 16) as u16))
    }

    fn nods(about: [f32; 3], angle: f32) -> [[f32; 4]; 3] {
        let (s, c) = angle.sin_cos();
        let row = |y: f32, z: f32| [0.0, y, z, -y * about[1] - z * about[2]];
        [[0.0; 4], row(c - 1.0, -s), row(s, c - 1.0)]
    }

    fn by(rows: &[[f32; 4]; 3], [x, y, z]: [f32; 3]) -> [f32; 3] {
        rows.map(|row| row[0] * x + row[1] * y + row[2] * z + row[3])
    }

    fn apart(one: [f32; 3], other: [f32; 3]) -> f32 {
        (0..3).map(|n| (one[n] - other[n]).powi(2)).sum::<f32>().sqrt()
    }

    fn head(back: f32, half: f32) -> Carries {
        Carries { from: HEAD, wide: 0.12, to: HEAD, unused: 0.0, half: nods(HEAD, half), back: nods(HEAD, back) }
    }

    fn arm([from, to]: [[f32; 3]; 2], back: f32, half: f32) -> Carries {
        Carries { from, wide: 0.05, to, unused: 0.0, half: nods(from, half), back: nods(from, back) }
    }

    fn grown_on(limb: &Carries) -> Vec<[u32; 4]> {
        let of = |n: usize| {
            let (part, turn) = (0.05 + 0.9 * n as f32 / OF_EACH as f32, n as f32);
            let at: [f32; 3] = std::array::from_fn(|n| limb.from[n] + part * (limb.to[n] - limb.from[n]));
            let at = [at[0] + limb.wide * turn.cos(), at[1] + limb.wide * turn.sin(), at[2]];
            point(at, by(&limb.back, at).map(|n| -n))
        };
        (0..OF_EACH).map(of).collect()
    }

    fn farthest_from(limb: &Carries, was: &[[u32; 4]], now: &[[u32; 4]]) -> f32 {
        let off = |(was, now): (&[u32; 4], &[u32; 4])| {
            let (from, goes) = (place(was), by(&limb.half, place(was)));
            let gone = std::array::from_fn(|n| step(was)[n] + place(now)[n] - from[n]);
            assert!(apart(step(now), gone) < 2e-4, "it is told as far as it went: {:?} for {gone:?}", step(now));
            apart(place(now), std::array::from_fn(|n| from[n] + goes[n]))
        };
        was.iter().zip(now).map(off).fold(0.0, f32::max)
    }

    fn points() -> Vec<[u32; 4]> {
        let moves = |n: usize| point([-0.2 + 0.006 * n as f32, 0.1, -0.5], [0.01, -0.02, 0.002 * n as f32]);
        let stay = [f32::INFINITY, 0.6].map(|far| point([0.1, 0.2, 0.3], [far, 0.0, 0.0]));
        (0..70).map(moves).chain(stay).collect()
    }

    fn told_half(points: &[[u32; 4]]) -> Vec<[u32; 4]> {
        let stands = Points { on: [0.0; 3], ..of(points, &[]) };
        goes_on(points, &[], Goes::on(stands, [0.0, SINCE_THE_ONE_BETWEEN], &[]))
    }

    #[test]
    fn hair_goes_on_by_its_own_step() {
        const NAME: &str = "hair_goes_on_by_its_own_step";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let points = points();
        for (n, (was, now)) in points.iter().zip(&moved(&points, &[])).enumerate() {
            let own = if n < 70 { step(was).map(|n| AHEAD * n) } else { [0.0; 3] };
            let wanted = std::array::from_fn(|n| place(was)[n] + own[n]);
            assert!(apart(place(now), wanted) < 5e-5, "point {n}: {:?} for {wanted:?}", place(now));
            if n < 70 {
                assert!(apart(step(now), step(was).map(|n| SINCE * n)) < 1e-4, "point {n}");
            } else {
                assert_eq!(now.map(|word| word >> 16), was.map(|word| word >> 16), "a step that means nothing is left");
            }
        }
    }

    #[test]
    fn hair_goes_with_the_limb_it_grows_on() {
        const NAME: &str = "hair_goes_with_the_limb_it_grows_on";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        for (what, limbs, close) in [
            ("an arm that swings back", [head(-0.02, 0.01), arm(ARM, -0.3, -0.1)], 2e-4),
            ("an arm that starts", [head(0.0, 0.0), arm(ARM, 0.0, 0.2)], 2e-4),
            ("a head that turns", [head(-0.2, 0.15), arm(ARM, 0.0, 0.0)], 2e-4),
            ("a hand at the ear", [head(0.0, 0.0), arm(RAISED, -0.4, 0.1)], 4e-3),
        ] {
            for (n, limb) in limbs.iter().enumerate() {
                let was = grown_on(limb);
                let off = farthest_from(limb, &was, &moved(&was, &limbs));
                assert!(off < close, "{what}: {off} from limb {n}");
            }
        }
        let limbs = [head(-0.02, 0.01), arm(ARM, -0.3, -0.1)];
        let was = grown_on(&limbs[1]);
        let off = farthest_from(&limbs[1], &was, &moved(&was, &limbs[..1]));
        assert!(off > 0.02, "it is the arm that makes the difference: {off}");
        let lost: Vec<_> = was.iter().map(|at| point(place(at), [f32::NAN; 3])).collect();
        for (was, now) in lost.iter().zip(&moved(&lost, &limbs)) {
            let goes = by(&limbs[1].half, place(was));
            let wanted = std::array::from_fn(|n| place(was)[n] + goes[n]);
            assert!(apart(place(now), wanted) < 2e-4, "{:?} for {wanted:?}", place(now));
            assert_eq!(now.map(|word| word >> 16), was.map(|word| word >> 16));
        }
        assert_eq!(STILL, nods(HEAD, 0.0));
    }

    #[test]
    fn hair_is_told_half_its_step_where_it_stands_and_goes_on_as_far_from_there() {
        const NAME: &str = "hair_is_told_half_its_step_where_it_stands_and_goes_on_as_far_from_there";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        crate::host::install_warp();
        let limbs = [head(-0.02, 0.01), arm(ARM, -0.3, -0.1)];
        for (points, limbs) in [(points(), &[][..]), (grown_on(&limbs[0]), &limbs[..]), (grown_on(&limbs[1]), &limbs[..])] {
            let told = told_half(&points);
            for (n, (was, now)) in points.iter().zip(&told).enumerate() {
                assert_eq!(place(now), place(was), "point {n} stands where the title has it");
                if n < 70 {
                    let half = step(was).map(|n| SINCE_THE_ONE_BETWEEN * n);
                    assert!(apart(step(now), half) < 5e-5, "point {n}: {:?} for {half:?}", step(now));
                } else {
                    assert_eq!(now.map(|word| word >> 16), was.map(|word| word >> 16));
                }
            }
            let of = of(&points, limbs);
            let known = of.place();
            let from_there = goes_on(&told, limbs, Goes::on(of, [AHEAD, SINCE], std::slice::from_ref(&known)));
            for (n, (straight, now)) in moved(&points, limbs).iter().zip(&from_there).enumerate() {
                assert!(apart(place(now), place(straight)) < 1e-4, "point {n}: {:?} for {:?}", place(now), place(straight));
                let steps = [now, straight].map(step);
                assert!(steps[0] == steps[1] || apart(steps[0], steps[1]) < 2e-4, "point {n}: {steps:?}");
            }
        }
    }

    #[test]
    fn hair_that_grew_again_since_it_was_told_goes_on_by_its_whole_step() {
        let of = of(&points(), &[]);
        let whole = Goes { of, ahead: AHEAD, since: SINCE, whole: 1.0 };
        let on = |told: &[Range<u64>]| Goes::on(of, [AHEAD, SINCE], told);
        assert_eq!(on(&[]), whole);
        assert_eq!(on(&[of.at..of.at + of.bytes() - 16, 4_000..5_000]), whole);
        assert_eq!(on(std::slice::from_ref(&(of.at..of.at + of.bytes()))), Goes { whole: 2.0, ..whole });
    }
}
