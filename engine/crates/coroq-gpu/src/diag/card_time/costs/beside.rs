// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;

use windows::core::{PCWSTR, w};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use super::network::{Net, ROUND, Scene, Work, card_of, queue};
use super::starts::{a_second, share};
use super::*;
use crate::host::Host;
use crate::presentation::upscale::nr::clean_exit;
use crate::presentation::upscale::nr::on_card::queued::{Answer, Record, offered};
use crate::presentation::upscale::nr::on_card::{Shown, apart, read};

const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const FULL: [u32; 2] = [2560, 1440];
const SENDS: usize = 11;
const HALF: usize = 5;
const UNTIL_IT_WRITES: usize = 8;
const UPLOADED: u32 = 2 << 20;
const MOVED: u32 = 24;
const LIMIT: Duration = Duration::from_secs(60);

const HALFWAY: usize = 0;
const DRAWN: usize = 1;
const BEGUN: usize = 2;
const READY: usize = 3;
const FIRST: usize = 4;
const SECOND: usize = 5;
const MARKS: usize = 6;

const SOURCE: &str = "
ByteAddressBuffer from : register(t0);
RWByteAddressBuffer to : register(u0);
[numthreads(64, 1, 1)]
void upload(uint id : SV_DispatchThreadID) { to.Store4(id * 16, from.Load4(id * 16)); }
";

#[derive(Clone, Copy, PartialEq)]
enum Placed {
    Nowhere,
    Behind,
    Beside,
}

struct Way {
    name: &'static str,
    placed: Placed,
    raised: bool,
    copied: bool,
    hasty: bool,
}

impl Way {
    const fn of(name: &'static str, placed: Placed) -> Way {
        Way { name, placed, raised: false, copied: false, hasty: false }
    }
}

const WAYS: [Way; 5] = [
    Way::of("the title alone", Placed::Nowhere),
    Way::of("the answer behind it, on its queue", Placed::Behind),
    Way::of("the answer on a compute queue, beside the next picture", Placed::Beside),
    Way { raised: true, ..Way::of("the same, that queue of high priority", Placed::Beside) },
    Way { copied: true, ..Way::of("the same, the title's uploads on the copy queue", Placed::Beside) },
];

struct Marks {
    heap: ID3D12QueryHeap,
    reads: [ID3D12Resource; MARKS / 2],
}

struct Told {
    every: f64,
    mean: f64,
    lasts: f64,
    ready: f64,
    late: [f64; 2],
}

struct Rig<'a> {
    host: &'static Host,
    bench: &'a Bench,
    scene: &'a Scene<'a>,
    given: [Shown; 2],
    picture: ID3D12Resource,
    kept: [ID3D12Resource; 2],
    window: ID3D12Resource,
    marks: Marks,
    display: ID3D12CommandQueue,
    titles: [Vec<Side>; 2],
    screens: [[Side; 2]; 2],
    uploads: [[Vec<Side>; 2]; 2],
    _alive: (ID3D12PipelineState, [ID3D12Resource; 2]),
}

fn stop_at_the_first_error(device: ID3D12Device) {
    let tell = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |wrong| {
        tell(wrong);
        if let Err(lost) = unsafe { device.GetDeviceRemovedReason() } {
            std::thread::sleep(Duration::from_millis(100));
            println!("the card is lost: {lost}{}", last_words(&device));
        }
        unsafe { TerminateProcess(GetCurrentProcess(), 1) };
    }));
}

fn copied(l: &ID3D12GraphicsCommandList7, from: &ID3D12Resource, to: &ID3D12Resource) {
    let (source, target) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    unsafe {
        l.ResourceBarrier(&[transition(from, COMMON, source), transition(to, COMMON, target)]);
        l.CopyResource(to, from);
        l.ResourceBarrier(&[transition(from, source, COMMON), transition(to, target, COMMON)]);
    }
}

fn clock(queue: &ID3D12CommandQueue) -> impl Fn(u64) -> f64 + use<> {
    let (mut card, mut here) = (0, 0);
    let each = unsafe {
        queue.GetClockCalibration(&mut card, &mut here).expect("both clocks");
        1e3 / queue.GetTimestampFrequency().expect("a frequency") as f64
    };
    let now = here as f64 * 1e3 / a_second() as f64;
    move |at| now - card.saturating_sub(at) as f64 * each
}

fn named(queue: ID3D12CommandQueue, name: PCWSTR) -> ID3D12CommandQueue {
    unsafe { queue.SetName(name) }.expect("a name");
    queue
}

fn send(side: &Side) {
    unsafe { side.queue.ExecuteCommandLists(&[Some(side.list.clone())]) };
}

fn places(expected: &[u8], picture: &[u8]) -> String {
    let [expected, picture] = [expected, picture].map(|bytes| bytes.as_chunks::<4>().0);
    let all: Vec<usize> = (0..expected.len()).filter(|&i| expected[i] != picture[i]).collect();
    let (Some(&first), Some(&last)) = (all.first(), all.last()) else { return String::new() };
    let [from, to] = [first, last].map(|i| [i % FULL[0] as usize, i / FULL[0] as usize]);
    format!(", {} pixels from {from:?} to {to:?}, the first {:?} for {:?}", all.len(), picture[first], expected[first])
}

fn upload_pass(bench: &Bench) -> ID3D12PipelineState {
    let code = compile(SOURCE, s!("upload"), s!("cs_5_1")).expect("a shader");
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(&bench.root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    unsafe { bench.device.CreateComputePipelineState(&desc) }.expect("a pipeline")
}

fn uploads(
    bench: &Bench,
    pass: Option<&ID3D12PipelineState>,
    [from, to]: [&ID3D12Resource; 2],
) -> [Vec<Side>; 2] {
    let (kind, name) = if pass.is_some() {
        (D3D12_COMMAND_LIST_TYPE_COMPUTE, w!("uploads"))
    } else {
        (D3D12_COMMAND_LIST_TYPE_COPY, w!("copies"))
    };
    let queue = named(queue(bench, kind, D3D12_COMMAND_QUEUE_PRIORITY_NORMAL), name);
    let upload = |l: &ID3D12GraphicsCommandList7| unsafe {
        if let Some(pass) = pass {
            l.SetComputeRootSignature(&bench.root);
            l.SetPipelineState(pass);
            l.SetComputeRootShaderResourceView(2, from.GetGPUVirtualAddress());
            l.SetComputeRootUnorderedAccessView(4, to.GetGPUVirtualAddress());
            l.Dispatch(UPLOADED / 1024, 1, 1);
        } else {
            l.CopyBufferRegion(to, 0, from, 0, u64::from(UPLOADED));
        }
    };
    [0, 1].map(|_| (0..SENDS).map(|_| bench.on(queue.clone(), &upload)).collect())
}

impl Marks {
    fn new(device: &ID3D12Device) -> Marks {
        let count = 2 * MARKS as u32;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
        let mut heap: Option<ID3D12QueryHeap> = None;
        unsafe { device.CreateQueryHeap(&desc, &mut heap) }.expect("a query heap");
        let reads = std::array::from_fn(|_| buffer(device, D3D12_HEAP_TYPE_READBACK, 8 * u64::from(count)));
        Marks { heap: heap.expect("a query heap"), reads }
    }

    fn set(&self, l: &ID3D12GraphicsCommandList7, slot: usize, what: usize) {
        let (kind, at) = (D3D12_QUERY_TYPE_TIMESTAMP, (slot * MARKS + what) as u32);
        unsafe {
            l.EndQuery(&self.heap, kind, at);
            l.ResolveQueryData(&self.heap, kind, at, 1, &self.reads[what / 2], 8 * u64::from(at));
        }
    }

    fn told(&self, slot: usize) -> [u64; MARKS] {
        std::array::from_fn(|what| unsafe {
            let (read, mut mapped) = (&self.reads[what / 2], std::ptr::null_mut());
            read.Map(0, None, Some(&mut mapped)).expect("mapped");
            let at = mapped.cast::<u64>().add(slot * MARKS + what).read();
            read.Unmap(0, None);
            at
        })
    }
}

impl Told {
    fn of(seen: &[[u64; MARKS]], placed: Placed, queues: [&ID3D12CommandQueue; MARKS / 2]) -> Told {
        let clocks = queues.map(clock);
        let at: Vec<[f64; MARKS]> =
            seen.iter().map(|marks| std::array::from_fn(|what| clocks[what / 2](marks[what]))).collect();
        let there = if placed == Placed::Nowhere { DRAWN } else { READY };
        let within = |from: usize, to: usize| share(at.iter().map(|at| at[to] - at[from]).collect(), 0.5);
        let next = |from: usize, to: usize| share(at.windows(2).map(|two| two[1][to] - two[0][from]).collect(), 0.5);
        let two = at.windows(3).map(|three| (three[2][DRAWN] - three[0][DRAWN]) / 2.0);
        let last = at.len() - 1;
        Told {
            every: share(two.collect(), 0.5),
            mean: (at[last][DRAWN] - at[0][DRAWN]) / last as f64,
            lasts: within(BEGUN, READY),
            ready: within(DRAWN, READY),
            late: [within(there, FIRST), -next(SECOND, HALFWAY)],
        }
    }
}

impl<'a> Rig<'a> {
    fn new(host: &'static Host, bench: &'a Bench, scene: &'a Scene<'a>) -> Self {
        let (device, [width, height]) = (&bench.device, FULL);
        let given = [0, MOVED].map(|by| Shown::moved(host, FULL, by));
        let display = queue(bench, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_PRIORITY_HIGH);
        let display = named(display, w!("display"));
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let made = || texture(device, [width, height, 1], format, D3D12_RESOURCE_FLAG_NONE, COMMON);
        let (picture, kept, window) = (made(), [made(), made()], made());
        let marks = Marks::new(device);
        let round = ROUND.len() as u32;
        let each = (scene.work.passes / (2 * round)).max(1) * round;
        let part = |slot: usize, at: usize| {
            bench.on(bench.queue.clone(), &|l| {
                if at == 0 {
                    scene.clear(l);
                }
                let first = at as u32 * each;
                (first..first + each).for_each(|i| scene.pass(l, ROUND[(i % round) as usize], i));
                if at == HALF - 1 {
                    marks.set(l, slot, HALFWAY);
                }
                if at == SENDS - 1 {
                    copied(l, &given[slot].picture.texture, &picture);
                    marks.set(l, slot, DRAWN);
                }
            })
        };
        let titles = [0, 1].map(|slot| (0..SENDS).map(|at| part(slot, at)).collect());
        let screens = [0, 1].map(|slot| {
            [FIRST, SECOND].map(|what| {
                bench.on(display.clone(), &|l| {
                    copied(l, &kept[slot], &window);
                    marks.set(l, slot, what);
                })
            })
        });
        let pass = upload_pass(bench);
        let bytes = [D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_DEFAULT].map(|heap| buffer(device, heap, u64::from(UPLOADED)));
        let uploads = [Some(&pass), None].map(|pass| uploads(bench, pass, bytes.each_ref()));
        let _alive = (pass, bytes);
        Self { host, bench, scene, given, picture, kept, window, marks, display, titles, screens, uploads, _alive }
    }

    fn told(&self) -> Vec<String> {
        errors(&self.bench.device.cast().expect("the debug layer, COROQ_D3D12_DEBUG=1"))
    }

    fn landed(&self, fence: &ID3D12Fence, value: u64) {
        let start = Instant::now();
        loop {
            let done = unsafe { fence.GetCompletedValue() };
            if done >= value {
                break;
            }
            assert!(start.elapsed() < LIMIT, "the card is at {done} of {value} after {LIMIT:?}");
            std::thread::sleep(Duration::from_micros(200));
        }
        unsafe { self.bench.device.GetDeviceRemovedReason() }.expect("the card is there");
        self.bench.still_there();
    }

    fn run_on(&self, queue: &ID3D12CommandQueue, record: &dyn Fn(&ID3D12GraphicsCommandList7)) {
        let side = self.bench.on(queue.clone(), record);
        send(&side);
        unsafe { queue.Signal(&side.done, 1) }.expect("signalled");
        self.landed(&side.done, 1);
    }

    fn answered(&self, answer: &Answer, own: &ID3D12CommandQueue, n: u64) -> Side {
        let slot = (n % 2) as usize;
        self.bench.on(own.clone(), &|l| {
            let long = || (0..self.scene.work.layers).for_each(|i| self.scene.step(l, Net::Memory, i));
            self.marks.set(l, slot, BEGUN);
            answer.give(l, n, [&self.picture, &self.kept[slot]], &long);
            self.marks.set(l, slot, READY);
        })
    }

    fn played(&self, way: &Way, own: &ID3D12CommandQueue, answer: Option<&Answer>, count: u64) -> Told {
        let (bench, graphics, display) = (self.bench, &self.bench.queue, &self.display);
        let fence = || unsafe { bench.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let [drawn, answered, shown, uploaded] = [fence(), fence(), fence(), fence()];
        let beside = way.placed == Placed::Beside;
        let mut answers = [None, None];
        let mut seen: Vec<[u64; MARKS]> = Vec::new();
        for n in 0..count + 2 {
            let slot = (n % 2) as usize;
            if n == count {
                unsafe { graphics.Signal(&drawn, 2 * count + 1) }.expect("signalled");
            }
            if n >= 2 {
                self.landed(&shown, n - 1);
                seen.push(self.marks.told(slot));
            }
            if n >= count {
                continue;
            }
            answers[slot] = answer.map(|answer| self.answered(answer, own, n));
            let (title, uploads) = (&self.titles[slot], &self.uploads[usize::from(way.copied)][slot]);
            let draw = |part: Range<usize>| {
                for i in part {
                    let value = n * SENDS as u64 + i as u64 + 1;
                    send(&uploads[i]);
                    unsafe {
                        uploads[i].queue.Signal(&uploaded, value).expect("signalled");
                        graphics.Wait(&uploaded, value).expect("held");
                    }
                    send(&title[i]);
                }
            };
            unsafe {
                draw(0..HALF);
                graphics.Signal(&drawn, 2 * n + 1).expect("signalled");
                draw(HALF..UNTIL_IT_WRITES);
                if beside && !way.hasty {
                    graphics.Wait(&answered, n).expect("held");
                }
                draw(UNTIL_IT_WRITES..SENDS);
                if !beside {
                    answers[slot].iter().for_each(send);
                }
                graphics.Signal(&drawn, 2 * n + 2).expect("signalled");
                let (ready, value) = if beside { (&answered, n + 1) } else { (&drawn, 2 * n + 2) };
                if beside {
                    own.Wait(&drawn, 2 * n + 2).expect("held");
                    answers[slot].iter().for_each(send);
                    own.Signal(&answered, n + 1).expect("signalled");
                }
                let [first, second] = &self.screens[slot];
                display.Wait(ready, value).expect("held");
                send(first);
                display.Wait(&drawn, 2 * n + 3).expect("held");
                send(second);
                display.Signal(&shown, n + 1).expect("signalled");
            }
        }
        Told::of(&seen[seen.len() / 4..], way.placed, [graphics, own, display])
    }

    fn seen(&self, way: &Way, real: bool, count: u64) -> (Told, [Vec<u8>; 2]) {
        let priority = if way.raised { D3D12_COMMAND_QUEUE_PRIORITY_HIGH } else { D3D12_COMMAND_QUEUE_PRIORITY_NORMAL };
        let compute = (way.placed == Placed::Beside)
            .then(|| named(queue(self.bench, D3D12_COMMAND_LIST_TYPE_COMPUTE, priority), w!("answers")));
        let own = compute.as_ref().unwrap_or(&self.bench.queue);
        self.run_on(&self.bench.queue, &|l| {
            (0..2).for_each(|slot| copied(l, &self.given[1 - slot].picture.texture, &self.kept[slot]));
        });
        let run = |record: Record| self.run_on(own, &|l| record(l));
        let answer = (way.placed != Placed::Nowhere).then(|| Answer::new(self.host, &self.given[0], real, &run));
        let told = self.played(way, own, answer.as_ref(), count);
        let pictures = self.kept.each_ref().map(|kept| read(self.host, kept, COMMON));
        let shown = read(self.host, &self.window, COMMON) == pictures[(count + 1) as usize % 2];
        assert!(shown, "{}: the window does not show the last picture", way.name);
        (told, pictures)
    }

    fn compared(&self, real: bool, count: u64) {
        let play = |way: &Way| self.seen(way, real, count);
        let there: Vec<_> = WAYS.iter().map(play).collect();
        let back: Vec<_> = WAYS.iter().rev().map(play).collect();
        let all: Vec<_> = WAYS.iter().zip(there.into_iter().zip(back.into_iter().rev())).collect();
        let each = |at: usize, what: fn(&Told) -> f64| {
            let (_, ((there, _), (back, _))) = &all[at];
            [what(there), what(back)]
        };
        let middle = |[a, b]: [f64; 2]| (a + b) / 2.0;
        let every = |at: usize| each(at, |told| told.every);
        let (alone, behind) = (every(0), every(1));
        for (at, way) in WAYS.iter().enumerate() {
            let now = every(at);
            let of = |what: fn(&Told) -> f64| middle(each(at, what));
            let (mean, soon, later) = (of(|told| told.mean), of(|told| told.late[0]), of(|told| told.late[1]));
            println!("{:6.2} ms a picture ({:.2} then {:.2}, {mean:.2} on average): {}", middle(now), now[0], now[1], way.name);
            println!("          on the window {soon:.2} ms after it is ready, then {later:.2} ms after half of the next one");
            if way.placed != Placed::Nowhere {
                let (lasts, ready) = (of(|told| told.lasts), of(|told| told.ready));
                println!("          the answer takes {lasts:.2} ms and is there {ready:.2} ms after its picture");
            }
            if way.placed == Placed::Beside {
                let [first, second] = [0, 1].map(|pass| (behind[pass] - now[pass]) / (behind[pass] - alone[pass]) * 100.0);
                let gain = middle(behind) - middle(now);
                let hidden = gain / (middle(behind) - middle(alone)) * 100.0;
                println!("          {gain:+.2} ms a picture, {hidden:.0} % of the answer hidden ({first:.0} then {second:.0})");
            }
        }
        println!("the answer costs {:.2} ms a picture behind the title", middle(behind) - middle(alone));
        let [before, first] = [0, 1].map(|at| &all[at].1.0.1);
        assert!(before.iter().zip(first).all(|(before, first)| apart(before, first).1 > 2), "the answer was not written");
        assert!(apart(&first[0], &first[1]).1 > 2, "two answers in a row are alike: a wrong order would not show");
        let most = if real { 2 } else { 0 };
        let mut worst = 0;
        for (way, ((_, there), (_, back))) in &all {
            let expected = if way.placed == Placed::Nowhere { before } else { first };
            for (expected, picture) in expected.iter().zip(there).chain(expected.iter().zip(back)) {
                let (mean, now) = apart(expected, picture);
                println!("apart by {mean:.4} on average, {now} at most, of 255{}: {}", places(expected, picture), way.name);
                worst = worst.max(now);
            }
        }
        assert!(worst <= most, "not the same pictures");
    }
}

fn asked(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

fn in_a_rig(software: bool, longer: u32, play: impl FnOnce(&Rig)) {
    let host = crate::host::host().expect("a Direct3D 12 device");
    stop_at_the_first_error(host.device.clone());
    let size = if software {
        Size { items: 16, lists: 4, runs: 1, warm: Duration::ZERO }
    } else {
        Size { items: 64, lists: 4, runs: 15, warm: Duration::from_millis(150) }
    };
    let mut bench = Bench::new(host.device.clone(), size);
    bench.queue = named(host.graphics().0.clone(), w!("title"));
    let mut scene = Scene::new(&bench, Work::small());
    if software {
        scene.work.layers *= longer;
    } else {
        scene.fit();
    }
    println!("{}, {FULL:?}", card_of(&bench.device));
    play(&Rig::new(host, &bench, &scene));
}

#[test]
#[ignore = "plays pictures with the package's DLSS 5 beside the start of the next ones, run alone with --ignored --nocapture"]
fn what_dlss_5_hides_beside_the_start_of_the_next_picture() {
    let software = asked("COROQ_D3D12_WARP");
    assert!(software || asked("COROQ_D3D12_DRED"), "a real card wants COROQ_D3D12_DRED=1");
    in_a_rig(software, 1, |rig| {
        println!("a stand-in for DLSS 5");
        rig.compared(false, if software { 4 } else { 40 });
        if software {
            let told = rig.told();
            assert!(told.is_empty(), "{} errors: {:#?}", told.len(), &told[..told.len().min(8)]);
            println!("no error from the debug layer");
        } else {
            offered(rig.host).expect("DLSS 5 is offered");
            println!("DLSS 5");
            rig.compared(true, 120);
            clean_exit(0);
        }
    });
}

#[test]
#[ignore = "lets two queues of the software card meet on one picture, run alone with --ignored --nocapture"]
fn a_title_that_does_not_wait_for_the_answer_is_found_out() {
    assert!(asked("COROQ_D3D12_WARP"), "on the software card only");
    in_a_rig(true, 4, |rig| {
        let seen = |hasty| {
            let (_, pictures) = rig.seen(&Way { hasty, ..Way::of("beside", Placed::Beside) }, false, 4);
            (pictures, rig.told())
        };
        let [(right, before), (wrong, after)] = [seen(false), seen(true)];
        let apart = [0, 1].map(|at| apart(&right[at], &wrong[at]));
        println!("apart by {apart:?} (mean and most, of 255); {} errors, the first: {:?}", after.len(), after.first());
        assert!(before.is_empty(), "{before:#?}");
        assert!(apart.iter().any(|(_, most)| *most > 2), "the pictures do not show it");
    });
}
