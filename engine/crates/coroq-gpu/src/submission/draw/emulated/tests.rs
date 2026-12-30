// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::emulated::samples::{Meshes, Pixels};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::canvas_for_test::*;
use super::super::title_for_test::{is_the_child, view_heap};
use super::*;
use crate::device::object::This;
use crate::memory::host_pools::Pool;
use crate::pipeline::host::emulated::tests::{Programs, install_the_card, on_warp, this_cards_lines};
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_COPY_DEST, ACCESS_INDIRECT_ARGUMENT, ACCESS_SHADER_RESOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_ALL,
    SYNC_COMPUTE_SHADING, SYNC_COPY, SYNC_EXECUTE_INDIRECT, SYNC_VERTEX_SHADING, Wait, noted as waits,
};
use crate::submission::indirect::emulated::once::{ALONE, BUFFERS, COUNTS, JOINED};
use crate::submission::indirect::emulated::tests::{REFUSED, behind, copied_by_a_dispatch, told, turned};
use crate::submission::indirect::emulated::{AT_ONCE, MOST_GROUPS, MOST_IN_A_LIST, TRIED_AGAIN};
use crate::submission::indirect::guard;
use crate::submission::indirect::unwritten::Hold;
use crate::submission::list::compute_tests::driver_calls::{note_the_calls_of_lists, noted, one_barrier_at_a_time};

const FEW: Meshes = Meshes { threads: 4, vertices: 4, primitives: 2, ..PLAIN };

#[test]
fn a_group_drawn_as_vertices_is_the_group_the_card_draws() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "a_group_drawn_as_vertices_is_the_group_the_card_draws");
    }
    install_the_card();
    for pixel in [Pixels::Bits, Pixels::Blended] {
        let mut canvas = Canvas::of(pixel);
        for (what, mesh, columns) in SHAPES {
            let programs = programs(mesh, pixel);
            let (native, emulated) = (programs.native(), programs.emulated());
            let mut covered = Vec::new();
            for many in [0, 1, 2, 7, 100] {
                for rejected in [0, 3] {
                    let constants = constants(many + rejected + 1, rejected, columns);
                    let draw = |pipeline| [groups(pipeline, constants, many)];
                    let what = format!("{what}, {pixel:?}, {many} groups, one in {rejected} rejected");
                    covered.push(same(&mut canvas, &what, &draw(native), &draw(emulated)));
                }
            }
            println!("{what}, {pixel:?}: the same pixels, covered {covered:?} of {}", SIDE * SIDE);
            assert!(covered[..2] == [0, 0] && covered[8] > 200, "{what}: {covered:?}");
        }
    }
}

#[test]
fn as_many_groups_as_a_draw_can_have_are_the_groups_the_card_draws() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "as_many_groups_as_a_draw_can_have_are_the_groups_the_card_draws");
    }
    install_the_card();
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(FEW, Pixels::Bits);
    let (native, emulated) = (programs.native(), programs.emulated());
    for many in [65_534, MOST_GROUPS] {
        let draw = |pipeline| [groups(pipeline, constants(many, 0, 2), many)];
        let covered = same(&mut canvas, &format!("{many} groups"), &draw(native), &draw(emulated));
        println!("{many} groups: the same pixels, {covered} covered");
        assert!(covered > 40_000);
    }
}

#[test]
fn the_titles_draws_keep_their_topology_between_groups() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "the_titles_draws_keep_their_topology_between_groups");
    }
    install_the_card();
    for pixel in [Pixels::Bits, Pixels::Blended] {
        let mut canvas = Canvas::of(pixel);
        let strip = strip(pixel).native();
        let programs = programs(PLAIN, pixel);
        let turns = |pipeline| {
            let of_strip = |salt| Draw { pipeline: strip, constants: constants(salt, 0, 0), what: What::Strip };
            let of_groups = |salt| groups(pipeline, constants(salt, 0, 8), 3);
            [of_strip(1), of_groups(2), of_strip(3), of_strip(4), of_groups(5), of_groups(6), of_strip(7)]
        };
        let covered = same(&mut canvas, &format!("in turns, {pixel:?}"), &turns(programs.native()), &turns(programs.emulated()));
        println!("groups and strips in turns, {pixel:?}: the same pixels, {covered} covered");
        assert!(covered > 5_000);
    }
}

struct Listed {
    what: &'static str,
    stride: u32,
    at: u32,
    x: &'static [u32],
    rest: u32,
    count: Option<u32>,
}

const LISTED: [Listed; 13] = [
    Listed { what: "one record", stride: 12, at: 0, x: &[7], rest: 1, count: None },
    Listed { what: "one record further on", stride: 16, at: 256, x: &[30], rest: 1, count: None },
    Listed { what: "one record of nothing", stride: 12, at: 4, x: &[0], rest: 1, count: None },
    Listed { what: "one record of a line only", stride: 12, at: 8, x: &[9], rest: 0, count: None },
    Listed { what: "one record and its count", stride: 12, at: 0, x: &[6], rest: 1, count: Some(1) },
    Listed { what: "one record that counts for none", stride: 12, at: 0, x: &[6], rest: 1, count: Some(0) },
    Listed { what: "several records", stride: 12, at: 0, x: &[3, 0, 8, 1, 20], rest: 1, count: None },
    Listed { what: "several wide records", stride: 32, at: 128, x: &[3, 0, 8, 1, 20], rest: 1, count: None },
    Listed { what: "several records of a line only", stride: 20, at: 64, x: &[3, 0, 8, 1, 20], rest: 0, count: None },
    Listed { what: "fewer than the most", stride: 12, at: 0, x: &[3, 5, 8, 1, 20], rest: 1, count: Some(3) },
    Listed { what: "more than the most", stride: 12, at: 0, x: &[3, 5], rest: 1, count: Some(9) },
    Listed { what: "none of several", stride: 12, at: 0, x: &[3, 5], rest: 1, count: Some(0) },
    Listed { what: "a hundred records", stride: 12, at: 0, x: &[1; 100], rest: 1, count: None },
];

fn upload(words: &[u32]) -> ID3D12Resource {
    let host = crate::host::made().expect("a device");
    let (buffer, data) = host.upload_buffer(Pool::Geometry, size_of_val(words) as u64).expect("a buffer");
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), data.cast::<u32>(), words.len()) };
    buffer
}

struct Records {
    records: ID3D12Resource,
    count: Option<ID3D12Resource>,
}

impl Listed {
    fn upload(&self) -> Records {
        let mut words = vec![0x1234_5678u32; (self.at / 4) as usize];
        for &x in self.x {
            words.extend([x, self.rest, self.rest]);
            words.extend((3..self.stride / 4).map(|n| 0x00ff_0000 + n));
        }
        words.extend([1, 1, 1]);
        Records { records: upload(&words), count: self.count.map(|count| upload(&[77, count, 77])) }
    }

    fn drawn<'a>(&self, pipeline: This, constants: [u32; 4], made: &'a Records) -> [Draw<'a>; 1] {
        let count = made.count.as_ref().map(|count| (count, 4));
        let (at, stride, most) = (self.at.into(), self.stride, self.x.len() as u32);
        [Draw { pipeline, constants, what: What::Records { records: &made.records, at, stride, most, count } }]
    }

    fn one_by_one(&self, pipeline: This, constants: [u32; 4]) -> Vec<Draw<'static>> {
        let drawn = self.count.unwrap_or(u32::MAX) as usize;
        self.x.iter().take(drawn).filter(|&&x| x <= MOST_GROUPS).map(|&x| groups(pipeline, constants, x)).collect()
    }
}

#[test]
fn indirect_records_draw_the_groups_of_their_first_word() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "indirect_records_draw_the_groups_of_their_first_word");
    }
    install_the_card();
    for pixel in [Pixels::Bits, Pixels::Blended] {
        let mut canvas = Canvas::of(pixel);
        let programs = programs(Meshes { counted: true, ..PLAIN }, pixel);
        let (native, emulated) = (programs.native(), programs.emulated());
        for list in &LISTED {
            let (constants, made) = (constants(list.stride + list.at, 4, 8), list.upload());
            let what = format!("{}, {pixel:?}", list.what);
            let ours = list.drawn(emulated, constants, &made);
            let covered = same(&mut canvas, &what, &list.one_by_one(native, constants), &ours);
            if list.rest == 1 {
                same(&mut canvas, &what, &list.drawn(native, constants, &made), &ours);
            }
            println!("{what}: the same pixels, {covered} covered");
            let none = list.count == Some(0) || list.x == [0];
            assert_eq!(covered == 0, none, "{what}");
        }
    }
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(FEW, Pixels::Bits);
    for (x, past) in [(&[MOST_GROUPS][..], 0), (&[70_000], 70_000), (&[u32::MAX, 300], u32::MAX)] {
        let list = Listed { what: "about the most groups", stride: 12, at: 0, x, rest: 1, count: None };
        let (constants, made) = (constants(9, 0, 2), list.upload());
        let native = list.one_by_one(programs.native(), constants);
        let covered = same(&mut canvas, list.what, &native, &list.drawn(programs.emulated(), constants, &made));
        println!("{x:?} groups: a record past {MOST_GROUPS} draws nothing, {covered} covered, the passes tell {:?}", told());
        assert_eq!((covered == 0, told()[0]), (x == [70_000], past));
        assert!([3, 8, 9, 1, 20].contains(&told()[1]));
    }
}

const OF_RECORDS: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_COPY | SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT | SYNC_COMPUTE_SHADING],
    access: [ACCESS_COPY_DEST | ACCESS_UNORDERED_ACCESS, ACCESS_INDIRECT_ARGUMENT | ACCESS_SHADER_RESOURCE],
};

const RECORDS_READ: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_EXECUTE_INDIRECT, SYNC_COPY | SYNC_COMPUTE_SHADING],
    access: [ACCESS_INDIRECT_ARGUMENT, ACCESS_COPY_DEST | ACCESS_UNORDERED_ACCESS],
};

const OF_VERTICES: GlobalBarrier = GlobalBarrier {
    sync: [SYNC_VERTEX_SHADING, SYNC_VERTEX_SHADING],
    access: [ACCESS_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE],
};

fn in_passes<'a>(canvas: &mut Canvas, what: &str, both: [This; 2], draws: impl Fn(This) -> Vec<Draw<'a>>, asked: [u64; 3]) {
    turned();
    let [native, emulated] = both.map(draws);
    let covered = same(canvas, what, &native, &emulated);
    let made = turned();
    println!("{what}: the same pixels, {covered} covered, {} draws, their records read in {} passes", made[0], made[1]);
    assert!(covered > 1_000 && made == asked, "{what}: {made:?} draws and passes, not {asked:?}");
}

#[test]
fn indirect_draws_share_the_passes_that_read_their_records() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "indirect_draws_share_the_passes_that_read_their_records");
    }
    install_the_card();
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(Meshes { counted: true, ..PLAIN }, Pixels::Bits);
    let both = [programs.native(), programs.emulated()];
    let [first, second, third] = [[7, 20], [30, 2], [1, 12]].map(|x| upload(&[x[0], 1, 1, 0, x[1], 1, 1, 0].repeat(8)));
    let [written, other] = &[(); 2].map(|_| crate::host::made().expect("a device").uav_buffer(Pool::Bind, 256).expect("a buffer"));
    let copied = |from: &ID3D12Resource, to: &ID3D12Resource, list: &HostList| {
        list.list.copy_buffer(to, 0, from, 0, 256);
        list.list7.global_barrier(OF_RECORDS);
    };
    let begun = |list: &HostList| {
        copied(&first, written, list);
        copied(&second, other, list);
    };
    let again = |list: &HostList| {
        list.list7.global_barrier(RECORDS_READ);
        copied(&third, written, list);
    };
    let computed = |list: &HostList| {
        list.list7.global_barrier(RECORDS_READ);
        copied_by_a_dispatch(list, &second, written);
        list.list7.global_barrier(OF_RECORDS);
    };
    let of_vertices = |list: &HostList| list.list7.global_barrier(OF_VERTICES);
    let of_records = |list: &HostList| list.list7.global_barrier(OF_RECORDS);
    let work = |what| Draw { pipeline: both[0], constants: [0; 4], what: What::Other(what) };
    let one = |pipeline, records, n: u32| {
        let what = What::Records { records, at: u64::from(n % 16) * 16, stride: 16, most: 1, count: None };
        Draw { pipeline, constants: constants(n + 1, 0, 8), what }
    };
    let from_both = |n| if n % 2 == 0 { written } else { other };
    let c = &mut canvas;
    let what = "one after the other";
    in_passes(c, what, both, |p| vec![work(&begun), one(p, written, 0), one(p, written, 1), one(p, written, 2)], [3, 1, 0]);
    let what = "from two buffers in turns";
    let of_two = |p| [work(&begun)].into_iter().chain((0..10).map(|n| one(p, from_both(n), n))).collect();
    in_passes(c, what, both, of_two, [10, 2, 1]);
    let what = "written again by a copy";
    let of_a_copy = |p| vec![work(&begun), one(p, written, 0), work(&again), one(p, written, 0), one(p, written, 1)];
    in_passes(c, what, both, of_a_copy, [3, 2, 0]);
    let what = "written again by a dispatch";
    let of_a_dispatch = |p| vec![work(&begun), one(p, written, 0), work(&computed), one(p, written, 0), one(p, other, 1)];
    in_passes(c, what, both, of_a_dispatch, [3, 3, 1]);
    let what = "a barrier for vertex programs between";
    in_passes(c, what, both, |p| vec![work(&begun), one(p, written, 0), work(&of_vertices), one(p, written, 1)], [2, 1, 0]);
    let what = "a barrier for records between";
    in_passes(c, what, both, |p| vec![work(&begun), one(p, written, 0), work(&of_records), one(p, written, 1)], [2, 2, 0]);
    let what = "more than a pass reads";
    let many = 2 * AT_ONCE + 9;
    let of_many = |p| [work(&begun)].into_iter().chain((0..many).map(|n| one(p, written, n))).collect();
    in_passes(c, what, both, of_many, [many.into(), 3, 0]);
}

const COUNTS_WAIT: &str = "COROQ_EMULATED_COUNTS_WAIT";
const CARD_AS: &str = "COROQ_VENDOR_AS";

#[test]
fn the_pass_that_reads_records_waits_for_the_draws_before_it_where_it_is_asked_to() {
    if !is_the_child() {
        let cards = [("0", ""), ("1", ""), ("all", ""), ("", ""), ("", "amd:731f"), ("0", "amd:731f"), ("", "nvidia:1b06")];
        for (waits, card) in cards {
            for joined in ["0", "1"] {
                let name = "the_pass_that_reads_records_waits_for_the_draws_before_it_where_it_is_asked_to";
                let switches = [(COUNTS_WAIT, waits), (CARD_AS, card), ("COROQ_QUEUE_LAYER_BARRIERS", joined)];
                both_ways_in_a_process_with(module_path!(), name, &switches);
            }
        }
        return;
    }
    install_the_card();
    note_the_calls_of_lists(device());
    let [asked, card] = [COUNTS_WAIT, CARD_AS].map(|switch| std::env::var(switch).expect("a value"));
    let value = if asked.is_empty() && card == "amd:731f" { "1" } else { asked.as_str() };
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(Meshes { counted: true, ..PLAIN }, Pixels::Bits);
    let both = [programs.native(), programs.emulated()];
    let [first, second] = [[7, 20], [30, 2]].map(|x| upload(&[x[0], 1, 1, 0, x[1], 1, 1, 0].repeat(8)));
    let of_records = |list: &HostList| list.list7.global_barrier(OF_RECORDS);
    let one = |pipeline, records, n: u32| {
        let what = What::Records { records, at: u64::from(n % 16) * 16, stride: 16, most: 1, count: None };
        Draw { pipeline, constants: constants(n + 1, 0, 8), what }
    };
    let ended = |pipeline| Draw { pipeline, constants: [0; 4], what: What::Other(&of_records) };
    let of_one = |p| (0..4).map(|n| one(p, &first, n)).collect::<Vec<_>>();
    let of_two = |p| (0..6).map(|n| one(p, if n % 2 == 0 { &first } else { &second }, n)).collect::<Vec<_>>();
    let of_many = |p| (0..2 * AT_ONCE + 9).map(|n| one(p, &first, n)).collect::<Vec<_>>();
    let of_two_runs = |p| [of_two(p), vec![ended(p)], of_two(p)].into_iter().flatten().collect::<Vec<_>>();
    let mut played = |what: &str, [native, emulated]: [Vec<Draw>; 2], behind_draws: &[bool]| {
        let native = canvas.drawn(&native);
        drop((waits::taken(), behind(), noted()));
        let emulated = canvas.drawn(&emulated);
        let covered = native.covered();
        assert!(covered > 1_000 && native.unlike(&emulated) == [0, 0], "{what}: {covered} covered");
        let waited: Vec<bool> = behind_draws.iter().map(|&behind| value == "all" || value == "1" && behind).collect();
        let of_a_pass = |&waits: &bool| waits.then_some(Wait::ClampBefore).into_iter().chain([Wait::ClampAfter]);
        assert_eq!(waits::taken(), waited.iter().flat_map(of_a_pass).collect::<Vec<_>>(), "{what}");
        assert_eq!(behind(), [behind_draws, &waited].map(|all| all.iter().filter(|&&one| one).count() as u64), "{what}");
        let calls = one_barrier_at_a_time(&noted()).into_iter().flatten().collect::<Vec<_>>();
        let GlobalBarrier { sync, access } = Wait::ClampBefore.as_barrier();
        let the_wait = format!("all {:x?}", [sync[0], sync[1], access[0], access[1]]);
        let mut before_each: Vec<_> = calls.split(|call| call.starts_with("dispatch")).collect();
        before_each.pop();
        let told: Vec<bool> = before_each.iter().map(|calls| calls.contains(&the_wait)).collect();
        assert_eq!(told, waited, "{what}: what the driver is told");
        println!("{what}, {COUNTS_WAIT}={asked} {card}: the same pixels, {covered} covered, passes that waited {waited:?}");
    };
    played("one after the other", both.map(of_one), &[false]);
    played("from two buffers in turns", both.map(of_two), &[false, true]);
    played("more than a pass reads", both.map(of_many), &[false, true, true]);
    played("two runs", both.map(of_two_runs), &[false, true, false, true]);
}

const COUNTS_ONCE: &str = "COROQ_EMULATED_COUNTS_ONCE";

#[test]
fn one_pass_at_the_start_reads_the_records_of_a_whole_run() {
    if !is_the_child() {
        for (once, waits) in [("1", "1"), ("1", "0"), ("0", "1")] {
            let name = "one_pass_at_the_start_reads_the_records_of_a_whole_run";
            both_ways_in_a_process_with(module_path!(), name, &[(COUNTS_ONCE, once), (COUNTS_WAIT, waits)]);
        }
        return;
    }
    install_the_card();
    note_the_calls_of_lists(device());
    let [once, waits] = [COUNTS_ONCE, COUNTS_WAIT].map(|switch| std::env::var(switch).expect("a value") == "1");
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(Meshes { counted: true, ..PLAIN }, Pixels::Bits);
    let both = [programs.native(), programs.emulated()];
    let heaps = [(); 2].map(|_| view_heap(64, true));
    let read: Vec<ID3D12Resource> =
        (0..=BUFFERS).map(|n| upload(&[n + 5, 1, 1, 0, 2 * n + 17, 1, 1, 0].repeat(8))).collect();
    let third = upload(&[1, 1, 1, 0, 12, 1, 1, 0].repeat(8));
    let [written, other] = &[(); 2].map(|_| crate::host::made().expect("a device").uav_buffer(Pool::Bind, 256).expect("a buffer"));
    let begun = |list: &HostList| {
        list.list.copy_buffer(written, 0, &read[1], 0, 256);
        list.list.copy_buffer(other, 0, &read[2], 0, 256);
        list.list7.global_barrier(OF_RECORDS);
    };
    let computed = |list: &HostList| {
        list.list7.global_barrier(RECORDS_READ);
        copied_by_a_dispatch(list, &third, other);
        list.list7.global_barrier(OF_RECORDS);
    };
    let of_records = |list: &HostList| list.list7.global_barrier(OF_RECORDS);
    let work = |what| Draw { pipeline: both[0], constants: [0; 4], what: What::Other(what) };
    let under = |heap| Draw { pipeline: both[0], constants: [0; 4], what: What::Heap(heap) };
    let one = |pipeline, records, n: u32| {
        let what = What::Records { records, at: u64::from(n % 16) * 16, stride: 16, most: 1, count: None };
        Draw { pipeline, constants: constants(n + 1, 0, 8), what }
    };
    let several = |p, buffers: u32, many: u32| (0..many).map(|n| one(p, &read[(n % buffers) as usize], n)).collect::<Vec<_>>();
    let mut played = |what: &str, heaps: &[This], [native, emulated]: [Vec<Draw>; 2], asked: [[u64; 4]; 2]| {
        let native = canvas.drawn_with(heaps, &native);
        let told = || [&JOINED, &ALONE].map(|n| n.swap(0, std::sync::atomic::Ordering::Relaxed));
        drop((turned(), behind(), noted(), told()));
        let emulated = canvas.drawn_with(heaps, &emulated);
        let covered = native.covered();
        assert!(covered > 1_000 && native.unlike(&emulated) == [0, 0], "{what}: {covered} covered");
        let ([draws, passes, of_another], [behind, waited]) = (turned(), behind());
        let [joined, alone] = told();
        println!(
            "{what}, {COUNTS_ONCE} {once}: the same pixels, {covered} covered, {draws} draws, {passes} passes, {behind} of them behind \
             draws, {joined} more buffers in a pass already begun, {alone} passes for one buffer alone"
        );
        assert_eq!([passes, of_another, behind, joined], asked[usize::from(once)], "{what}");
        assert_eq!(waited, if waits { behind } else { 0 }, "{what}");
        assert_eq!(alone, if once && heaps.is_empty() { passes } else { 0 }, "{what}");
        let dispatches = noted().iter().flatten().filter(|call| call.starts_with("dispatch")).count() as u64;
        assert_eq!(dispatches, passes + u64::from(what.ends_with("by a dispatch")), "{what}: what the driver is told");
    };
    let title = &heaps[..1];
    let from = |buffers, many| both.map(|p| several(p, buffers, many));
    played("one buffer", title, from(1, 5), [[1, 0, 0, 0], [1, 0, 0, 0]]);
    played("two buffers in turns", title, from(2, 10), [[2, 1, 1, 0], [1, 0, 0, 1]]);
    played("as many buffers as a pass reads", title, from(BUFFERS, 40), [[8, 7, 7, 0], [1, 0, 0, 7]]);
    played("one more buffer", title, from(BUFFERS + 1, 40), [[9, 8, 8, 0], [2, 1, 1, 7]]);
    played("the records of a street", title, from(2, 521), [[4, 1, 3, 0], [1, 0, 0, 1]]);
    played("more records than a pass reads", title, from(1, COUNTS + 9), [[5, 0, 4, 0], [2, 0, 1, 0]]);
    played("no view heap", &[], from(2, 10), [[2, 1, 1, 0], [2, 1, 1, 0]]);
    let of_two_heaps = |p| {
        let mut draws = several(p, 1, 2);
        draws.extend([under(heaps[1]), one(p, &read[0], 2), one(p, &read[1], 3), under(heaps[0]), one(p, &read[2], 4)]);
        draws
    };
    played("another view heap between", title, both.map(of_two_heaps), [[3, 2, 2, 0], [2, 1, 1, 1]]);
    let of_a_dispatch = |p| {
        let first = [work(&begun), one(p, written, 0), one(p, other, 1), work(&computed)];
        [first, [one(p, other, 1), one(p, written, 2), one(p, other, 3), one(p, written, 4)]].concat()
    };
    played("written again by a dispatch", title, both.map(of_a_dispatch), [[4, 2, 2, 0], [2, 0, 0, 2]]);
    let of_a_barrier = |p| vec![work(&begun), one(p, written, 0), work(&of_records), one(p, other, 1)];
    played("a barrier for records between", title, both.map(of_a_barrier), [[2, 0, 0, 0], [2, 0, 0, 0]]);
}

const WRITTEN_BY_NOTHING: [u32; 4] = [70_000, u32::MAX, 0xffff_0ce7, 1 << 24];

fn whatever_is_missing(mut of: impl FnMut(&str, bool)) {
    for (what, missing) in [("nothing is missing", false), ("a compute program is missing", true)] {
        let hold = missing.then(Hold::begun);
        assert_eq!(unwritten::doubted(), missing);
        turned();
        of(what, missing);
        drop(hold);
    }
}

fn one_after_the_other<'a>([native, emulated]: [This; 2], x: &[u32], records: &'a ID3D12Resource) -> [Vec<Draw<'a>>; 2] {
    let draw = |pipeline, n: usize, what| Draw { pipeline, constants: constants(n as u32 + 1, 0, 8), what };
    let one = |n: usize| What::Records { records, at: n as u64 * 12, stride: 12, most: 1, count: None };
    let sane = (0..x.len()).filter(|&n| x[n] <= MOST_GROUPS).map(|n| draw(native, n, What::Groups(x[n]))).collect();
    [sane, (0..x.len()).map(|n| draw(emulated, n, one(n))).collect()]
}

fn uploaded(x: &[u32]) -> ID3D12Resource {
    upload(&x.iter().flat_map(|&x| [x, 1, 1]).collect::<Vec<_>>())
}

#[test]
fn a_series_stays_whole_and_bounded_while_a_compute_program_is_missing_or_under_the_guard() {
    if !is_the_child() {
        for guarded in ["0", "1"] {
            let name = "a_series_stays_whole_and_bounded_while_a_compute_program_is_missing_or_under_the_guard";
            both_ways_in_a_process_with(module_path!(), name, &[("COROQ_INDIRECT_MESH_GUARD", guarded)]);
        }
        return;
    }
    install_the_card();
    let guarded = guard::mesh_decided();
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(Meshes { counted: true, ..PLAIN }, Pixels::Bits);
    let many = 2 * AT_ONCE as usize;
    let x: Vec<u32> = (0..many).map(|n| if n % 4 == 3 { WRITTEN_BY_NOTHING[n / 4 % 4] } else { [7, 20, 3][n % 4] }).collect();
    let records = uploaded(&x);
    let [sane, all] = one_after_the_other([programs.native(), programs.emulated()], &x, &records);
    let full = uploaded(&[MOST_GROUPS; 20]);
    let read = crate::host::made().expect("a device").read_back_buffer(Pool::Bind, 320).expect("a buffer to read");
    whatever_is_missing(|what, missing| {
        let covered = same(&mut canvas, what, &sane, &all);
        let [draws, passes, _] = turned();
        println!("{what}: the same pixels, {covered} covered, {draws} draws, their records read in {passes} passes");
        assert!(covered > 1_000 && [draws, passes] == [many as u64, 2], "{what}: {draws} draws, {passes} passes");

        let list = crate::host::made().expect("a device").new_list().expect("a list");
        let watched = if missing { list.watched_place("a program", "a phase").expect("a place") } else { 0 };
        let twice = guard::guard(&list, (10, 12, 20), (&full, 0), None, true, false, false, None);
        assert!(twice.is_none(), "{what}: the pass that turns the records into draws is the one that bounds them");
        let (draws, at, _) = draws_of(&list, (6, watched), (10, 12, 20), (&full, 0), None).expect("draws");
        list.list7.global_barrier(GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] });
        list.list.copy_buffer(&read, 0, &draws, at, 320);
        canvas.sent_and_done(&list);
        let drawn = words_of(&read, 0, 80).chunks(4).filter(|draw| **draw == [6, MOST_GROUPS, 0, 0]).count() as u32;
        println!("{what}, guarded {guarded}: {drawn} of 20 records of {MOST_GROUPS} groups are drawn by a list");
        assert_eq!(drawn, if missing || guarded { MOST_IN_A_LIST / MOST_GROUPS } else { 20 });
    });
}

#[test]
fn a_series_without_its_own_pass_draws_nothing_until_the_pass_is_made() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "a_series_without_its_own_pass_draws_nothing_until_the_pass_is_made");
    }
    install_the_card();
    let mut canvas = Canvas::of(Pixels::Bits);
    let programs = programs(Meshes { counted: true, ..PLAIN }, Pixels::Bits);
    let x: Vec<u32> = (0..AT_ONCE).map(|n| n % 9 + 1).collect();
    let records = uploaded(&x);
    let [sane, all] = one_after_the_other([programs.native(), programs.emulated()], &x, &records);
    REFUSED.store(true, std::sync::atomic::Ordering::Relaxed);
    whatever_is_missing(|what, _| {
        assert_eq!(canvas.drawn(&all).covered(), 0, "{what}: no record is turned into a draw");
        assert_eq!(turned(), [0; 3], "{what}");
    });
    REFUSED.store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(canvas.drawn(&all).covered(), 0, "not tried again before its time");
    crate::submission::frame::pass_for_test(TRIED_AGAIN);
    whatever_is_missing(|what, _| {
        let covered = same(&mut canvas, what, &sane, &all);
        println!("{what}, once the pass is made: the same pixels, {covered} covered");
        assert!(covered > 1_000 && turned() == [AT_ONCE.into(), 1, 0]);
    });
}

const MEASURES: [(&str, &str); 4] =
    [("COROQ_CARD_TIMES", "1"), ("COROQ_GPU_PROFILE", "1"), ("COROQ_GPU_PROFILE", "pass"), ("COROQ_GPU_PROFILE", "pixel")];

#[test]
fn a_measure_of_the_cards_time_leaves_a_series_whole() {
    if !is_the_child() {
        for measure in MEASURES {
            both_ways_in_a_process_with(module_path!(), "a_measure_of_the_cards_time_leaves_a_series_whole", &[measure]);
        }
        return;
    }
    install_the_card();
    assert!(crate::diag::card_time::measured());
    let mut canvas = Canvas::of(Pixels::Bits);
    let of_both = [false, true].map(|of_primitives| programs(Meshes { counted: true, of_primitives, ..PLAIN }, Pixels::Bits));
    let x: Vec<u32> = (0..40).map(|n| n % 9 + 1).collect();
    let records = uploaded(&x);
    let in_turns = |pipelines: [This; 2]| -> Vec<Draw> {
        let what = |n: usize| What::Records { records: &records, at: n as u64 * 12, stride: 12, most: 1, count: None };
        let one = |n: usize| Draw { pipeline: pipelines[n % 2], constants: constants(n as u32 + 1, 0, 8), what: what(n) };
        (0..x.len()).map(one).collect()
    };
    let [native, emulated] = [of_both.each_ref().map(Programs::native), of_both.each_ref().map(Programs::emulated)];
    turned();
    let covered = same(&mut canvas, "two programs in turns", &in_turns(native), &in_turns(emulated));
    let [draws, passes, _] = turned();
    println!("two programs in turns: the same pixels, {covered} covered, {draws} draws, their records read in {passes} passes");
    assert!(covered > 1_000 && [draws, passes] == [x.len() as u64, 1], "{draws} draws, {passes} passes");
}

#[test]
fn a_card_without_mesh_shaders_draws_the_same_pictures() {
    if !is_the_child() {
        let cards = if on_warp() { &["gtx1060", "gtx1080ti", "rx5700xt"][..] } else { &["rx5700xt"] };
        return the_same_pictures_on(cards, module_path!(), "a_card_without_mesh_shaders_draws_the_same_pictures");
    }
    install_the_card();
    let simulated = says_its_card();
    let made = |programs: &Programs, pixel| match (simulated, pixel) {
        (true, _) => programs.chosen(),
        (false, Pixels::Weights | Pixels::Sums) => programs.emulated(),
        (false, _) => programs.native(),
    };
    for pixel in [Pixels::Bits, Pixels::Blended, Pixels::Weights, Pixels::Unread, Pixels::Thrown, Pixels::Sums] {
        let mut canvas = Canvas::of(pixel);
        canvas.told(&format!("a strip, {pixel:?}"), &strips(made(&strip(pixel), pixel)));
        for (what, mesh, columns) in SHAPES {
            let pipeline = made(&programs(mesh, pixel), pixel);
            let draws = [7, 90].map(|many| groups(pipeline, constants(many, 3, columns), many));
            canvas.told(&format!("{what}, {pixel:?}"), &draws);
        }
        let pipeline = made(&programs(PLAIN, pixel), pixel);
        for list in LISTED.iter().filter(|list| list.rest == 1) {
            let records = list.upload();
            canvas.told(&format!("{}, {pixel:?}", list.what), &list.drawn(pipeline, constants(list.stride, 3, 8), &records));
        }
    }
}

struct Clock {
    stamps: ID3D12QueryHeap,
    read: ID3D12Resource,
}

impl Clock {
    fn new() -> Self {
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
        let mut stamps: Option<ID3D12QueryHeap> = None;
        unsafe { device().CreateQueryHeap(&desc, &mut stamps) }.expect("a clock");
        let read = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 16,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        Clock { stamps: stamps.expect("a clock"), read: resource(&read, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST) }
    }

    fn microseconds(&self, canvas: &mut Canvas, draws: &[Draw]) -> f64 {
        let list = crate::host::made().expect("a device").new_list().expect("a list");
        canvas.begun(&list);
        let raw: &ID3D12GraphicsCommandList = &list.list;
        unsafe { raw.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0) };
        recorded(&list, draws);
        unsafe {
            raw.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            raw.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.read, 0);
        }
        canvas.sent_and_done(&list);
        let words = words_of(&self.read, 0, 4);
        let ticks = |n: usize| u64::from(words[n]) | u64::from(words[n + 1]) << 32;
        ticks(2).saturating_sub(ticks(0)) as f64 * 1e6 / unsafe { canvas.queue.GetTimestampFrequency() }.expect("a clock") as f64
    }
}

fn middle(mut times: Vec<f64>) -> f64 {
    times.sort_unstable_by(f64::total_cmp);
    times[times.len() / 2]
}

#[test]
#[ignore = "a measure, on the card's own driver"]
fn what_a_group_costs_each_way() {
    if !is_the_child() {
        return both_ways_in_a_process(module_path!(), "what_a_group_costs_each_way");
    }
    install_the_card();
    for line in this_cards_lines() {
        println!("{line}");
    }
    let full = Meshes { threads: 128, vertices: 128, primitives: 128, ..PLAIN };
    let half = Meshes { counted: true, ..full };
    let clock = Clock::new();
    let record = upload(&[16, 1, 1]);
    let single = upload(&[1, 1, 1]);
    let records = upload(&[16, 1, 1].repeat(256));
    for (what, mesh, pixel) in [
        ("full groups", full, Pixels::Bits),
        ("groups of any count", half, Pixels::Bits),
        ("full groups, weights read", full, Pixels::Weights),
    ] {
        let mut canvas = Canvas::of(pixel);
        let programs = programs(mesh, pixel);
        let both = [programs.native(), programs.emulated()];
        let own = |pipeline, what| Draw { pipeline, constants: constants(5, 0, 8), what };
        let one = What::Records { records: &record, at: 0, stride: 12, most: 1, count: None };
        let least = What::Records { records: &single, at: 0, stride: 12, most: 1, count: None };
        let many = What::Records { records: &records, at: 0, stride: 12, most: 256, count: None };
        for (how, draws, of) in [
            ("1 draw of 4096 groups", 1, What::Groups(4096)),
            ("256 draws of 16 groups", 256, What::Groups(16)),
            ("4096 draws of 1 group", 4096, What::Groups(1)),
            ("256 indirect draws of 16 groups", 256, one),
            ("4096 indirect draws of 1 group", 4096, least),
            ("1 indirect draw, 256 records of 16 groups", 1, many),
        ] {
            let [native, emulated] = both.map(|pipeline| {
                let draws = vec![own(pipeline, of); draws];
                middle((0..15).map(|_| clock.microseconds(&mut canvas, &draws)).collect())
            });
            println!(
                "{what}, {how}: {:.1} ns a group natively, {:.1} as vertices, {:.2} times as long",
                native * 1000.0 / 4096.0,
                emulated * 1000.0 / 4096.0,
                emulated / native
            );
        }
    }
}
