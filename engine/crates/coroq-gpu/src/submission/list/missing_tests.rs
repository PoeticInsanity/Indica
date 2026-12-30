// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use coroq_shader::{HwStage, UsedResource};
use coroq_shader::emit::sites::SLOT_RTAS;
use coroq_shader::emit::{HostShader, UserData};
use coroq_shader::emit::emulated::samples::{Meshes, Pixels};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::s;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;
use crate::host::HostList;
use crate::memory::host_pools::Pool;
use crate::pipeline::Shader;
use crate::pipeline::host::emulated::tests::{Asked, Geometry, Programs};
use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL};
use crate::submission::draw::drops::Why;
use crate::submission::draw::title_for_test::{CHILD, is_the_child};
use crate::submission::indirect::{guard, unwritten};
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource;

const SWITCH: &str = "COROQ_INDIRECT_MISSING_GUARD";
const WORDS: usize = 5;
const RECORD: u64 = WORDS as u64 * 4;
const BYTES: u64 = 64 << 10;
const MOST: u64 = 64;

const DRAW: u32 = 0;
const INDEXED: u32 = 1;
const DISPATCH: u32 = 2;
const MESH: u32 = 10;

type Record = [u32; WORDS];

const LEFT: Record = [0xffff_0ce7, 0xffff_0ce8, 0xffff_0ce9, 0xffff_0cea, 0xffff_0ceb];
const CALLS: [(u32, u32, Record); 8] = [
    (DISPATCH, 12, LEFT),
    (DISPATCH, 12, [3, 2, 1, 0, 0]),
    (DRAW, 16, LEFT),
    (DRAW, 16, [36, 2, 7, 1, 0]),
    (INDEXED, 20, LEFT),
    (INDEXED, 20, [360, 1, 12, 9, 4]),
    (MESH, 12, LEFT),
    (MESH, 12, [129, 1, 1, 0, 0]),
];

const AS_VERTICES: [[u32; 4]; 2] = [[6, 0, 0, 0], [6, 129, 0, 0]];

pub(super) const EVERYTHING: GlobalBarrier = GlobalBarrier { sync: [SYNC_ALL; 2], access: [ACCESS_COMMON; 2] };

struct Seen {
    back: ID3D12Resource,
    calls: u64,
}

thread_local! {
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
}

pub(crate) fn read_instead(list: &HostList, records: &ID3D12Resource, at: u64) -> bool {
    SEEN.with_borrow_mut(|seen| {
        let Some(seen) = seen else { return false };
        let (from, to, place) = (records.clone(), seen.back.clone(), seen.calls * RECORD);
        assert!(seen.calls < MOST);
        seen.calls += 1;
        list.list7.global_barrier(EVERYTHING);
        list.list.call(move |l| unsafe { l.CopyBufferRegion(&to, place, &from, at, RECORD) });
        list.list7.global_barrier(EVERYTHING);
        true
    })
}

pub(crate) fn program(number: u64) -> Arc<Shader> {
    program_with(number, Vec::new())
}

pub(super) fn program_with(number: u64, user_data: Vec<UserData>) -> Arc<Shader> {
    program_of(number, "[numthreads(1, 1, 1)] void main() {}", user_data)
}

pub(crate) fn program_of(number: u64, source: &str, user_data: Vec<UserData>) -> Arc<Shader> {
    program_that_uses(number, source, user_data, Vec::new())
}

pub(crate) fn program_that_uses(number: u64, source: &str, user_data: Vec<UserData>, used: Vec<UsedResource>) -> Arc<Shader> {
    program_that_reads(number, source, (user_data, Vec::new()), used, Vec::new())
}

pub(crate) fn program_that_reads_blocks(number: u64, used: Vec<UsedResource>, reads: Vec<(u8, u32, u32, u32)>) -> Arc<Shader> {
    program_that_reads(number, "[numthreads(1, 1, 1)] void main() {}", (Vec::new(), Vec::new()), used, reads)
}

pub(crate) fn program_that_walks(number: u64) -> Arc<Shader> {
    program_that_reads(number, "[numthreads(1, 1, 1)] void main() {}", (Vec::new(), vec![SLOT_RTAS]), Vec::new(), Vec::new())
}

fn program_that_reads(
    number: u64,
    source: &str,
    (user_data, root_srvs): (Vec<UserData>, Vec<u8>),
    used: Vec<UsedResource>,
    constant_reads: Vec<(u8, u32, u32, u32)>,
) -> Arc<Shader> {
    let host = HostShader {
        stage: HwStage::Cs,
        dxil: crate::host::compile(source, s!("main"), s!("cs_5_1")).expect("a program"),
        user_data,
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs,
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads,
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
    };
    Shader::of_host_for_test("compute", number, host, used, true)
}

pub(super) fn title_buffer() -> u64 {
    let at = unsafe { VirtualAlloc(std::ptr::null(), BYTES as usize, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as u64;
    assert_ne!(at, 0);
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut out: This = std::ptr::null();
    let made = resource::create_at_address(
        std::ptr::null(),
        at,
        (&raw const desc).cast(),
        0,
        std::ptr::null(),
        &resource::PAGEABLE_IIDS[0],
        &mut out,
    );
    assert!(made == S_OK && !out.is_null());
    at
}

struct Title {
    allocator: This,
    reads: This,
    resets: This,
    groups: This,
    at: u64,
    drawn: (ID3D12Resource, *mut u8),
}

impl Title {
    fn new() -> Title {
        let mut allocator: This = std::ptr::null();
        assert_eq!(create_allocator(std::ptr::null(), 0, &ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let quads = Meshes { threads: 4, vertices: 4, primitives: 2, ..Meshes::default() };
        let title = Title {
            allocator,
            reads: Shader::pipeline_for_test(vec![program(1)], None).expect("a pipeline"),
            resets: Shader::refused_pipeline_for_test(vec![program(2)]),
            groups: Programs::of(Asked { geometry: Geometry::Groups(quads), pixel: Pixels::Bits }).emulated(),
            at: title_buffer(),
            drawn: crate::host::host().expect("the host").shared_buffer(Pool::Bind, BYTES).expect("records"),
        };
        for (k, (_, _, record)) in CALLS.iter().enumerate() {
            for start in [title.at as *mut u8, title.drawn.1] {
                unsafe { start.add(k * RECORD as usize).cast::<Record>().write(*record) };
            }
        }
        title
    }

    fn calls(&self, host: &HostList, state: &mut crate::submission::draw::State) {
        state.set_pipeline(self.reads);
        for (k, &(kind, stride, _)) in CALLS.iter().enumerate() {
            let offset = k as u64 * RECORD;
            if kind == DISPATCH {
                assert!(state.execute_indirect(host, (kind, stride, 1), self.at + offset, None, self.at));
                continue;
            }
            let records = &self.drawn.0;
            let watched = unwritten::doubted().then(|| host.watched_place(&format!("kind {kind}"), "a phase").unwrap_or(0));
            let bounded = if guard::skipped(kind, false, watched) {
                None
            } else {
                guard::guard(host, (kind, stride, 1), (records, offset), None, false, false, false, watched)
            };
            assert_eq!(bounded.is_some(), watched.is_some(), "kind {kind}");
            let (records, at) = bounded.unwrap_or_else(|| (records.clone(), offset));
            assert!(read_instead(host, &records, at));
        }
        state.set_pipeline(self.groups);
        for (k, (kind, stride, _)) in CALLS.iter().enumerate().filter(|(_, call)| call.0 == MESH) {
            assert!(state.execute_indirect(host, (*kind, *stride, 1), self.at + k as u64 * RECORD, None, self.at));
        }
    }

    fn list(&self) -> This {
        let mut list: This = std::ptr::null();
        let made = create_list(std::ptr::null(), 0, 0, self.allocator, std::ptr::null(), &LIST_IIDS[0], &mut list);
        assert!(made == S_OK && !list.is_null());
        list
    }

    fn left_out(&self) -> [Why; 5] {
        let nowhere = 16 * RECORD;
        let list = self.list();
        let why = with_recording(list, |host, state| {
            [
                (std::ptr::null(), DRAW, self.at),
                (self.resets, DISPATCH, self.at),
                (self.reads, MESH, self.at),
                (self.reads, DISPATCH, nowhere),
                (self.reads, DRAW, nowhere),
            ]
            .map(|(pipeline, kind, at)| {
                state.set_pipeline(pipeline);
                assert!(!state.left_out_on_purpose(), "kind {kind}");
                assert!(!state.execute_indirect(host, (kind, RECORD as u32, 1), at, None, at), "kind {kind}");
                state.count_dropped()
            })
        })
        .expect("a list that records");
        assert_eq!(close(list), S_OK);
        why
    }

    fn seen(&self, reset: bool) -> Vec<Record> {
        let host = crate::host::host().expect("the host");
        let back = host.read_back_buffer(Pool::Bind, MOST * RECORD).expect("a buffer to read");
        SEEN.set(Some(Seen { back: back.clone(), calls: 0 }));
        let list = self.list();
        with_recording(list, |host, state| {
            if reset {
                state.set_pipeline(self.resets);
                state.dispatch(host, 1, 1, 1, false);
            }
            self.calls(host, state);
        })
        .expect("a list that records");
        assert_eq!(close(list), S_OK);
        let (taken, order) = detach(&[list]);
        host.execute_late(taken, order, GRAPHICS, [0; 2]);
        let sent = crate::host::started();
        let since = Instant::now();
        while crate::host::finished() < sent {
            assert!(since.elapsed() < Duration::from_secs(20), "not landed");
            std::thread::sleep(Duration::from_millis(2));
        }
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
        let calls = SEEN.take().expect("the calls seen").calls as usize;
        let mut from = std::ptr::null_mut();
        unsafe {
            back.Map(0, None, Some(&mut from)).expect("mapped");
            let seen = std::slice::from_raw_parts(from.cast::<Record>(), calls).to_vec();
            back.Unmap(0, None);
            seen
        }
    }
}

fn numbers(kind: u32, record: Record) -> Record {
    let count = match kind {
        DISPATCH | MESH => 3,
        DRAW => 4,
        _ => WORDS,
    };
    std::array::from_fn(|k| if k < count { record[k] } else { 0 })
}

#[test]
fn the_calls_after_a_reset_that_went_without_its_program_run_empty_or_as_made() {
    if !is_the_child() {
        let own = format!("{}::{}", module_path!().split_once("::").expect("a module").1, "the_calls_after_a_reset_that_went_without_its_program_run_empty_or_as_made");
        for guarded in ["0", "1"] {
            let output = std::process::Command::new(std::env::current_exe().expect("the tests' program"))
                .args(["--exact", &own, "--nocapture", "--test-threads=1"])
                .envs([(CHILD, "1"), ("COROQ_D3D12_WARP", "1"), ("COROQ_COMPILE_COMMIT_GUARD", "0"), (SWITCH, guarded)])
                .output()
                .expect("a process of its own");
            let said = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && said.contains("1 passed"),
                "{SWITCH}={guarded}\n{said}\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    }
    crate::host::install_warp();
    let title = Title::new();
    let as_made: Vec<Record> = CALLS.iter().map(|&(kind, _, record)| numbers(kind, record)).collect();
    let seen = |reset| -> Vec<Record> {
        let all = title.seen(reset);
        let as_vertices: Vec<&[u32]> = all[CALLS.len()..].iter().map(|draw| &draw[..4]).collect();
        assert_eq!(as_vertices, AS_VERTICES, "mesh records drawn as vertices are bounded, whatever is missing");
        all.iter().zip(CALLS).map(|(&seen, (kind, ..))| numbers(kind, seen)).collect()
    };
    assert_eq!(seen(false), as_made, "nothing is missing: every call reads its numbers as they are");
    assert!(!unwritten::doubted());

    let guarded = std::env::var(SWITCH).as_deref() != Ok("0");
    let groups = format!("{} in no phase", crate::pipeline::host_pipeline(title.groups).expect("a pipeline").name);
    let readers = ["[compute 0000000000000001] in no phase", &groups, "kind 0 in a phase", "kind 1 in a phase", "kind 10 in a phase"];
    let bounded_if_guarded = |lists: u64, reset: bool| {
        let after = seen(reset);
        assert_eq!(unwritten::doubted(), guarded);
        for ((&(kind, _, record), seen), made) in CALLS.iter().zip(after).zip(&as_made) {
            if guarded && record == LEFT {
                assert_eq!(seen[..2], [0; 2], "list {lists}, kind {kind}: a number nothing wrote runs empty");
            } else {
                assert_eq!(seen, *made, "list {lists}, kind {kind}: a number that makes sense, or any unguarded, stays");
            }
        }
        let expected: Vec<(String, u64)> = readers.iter().filter(|_| guarded).map(|&of| (of.to_owned(), lists)).collect();
        assert_eq!(unwritten::empties(), expected, "list {lists}");
    };
    unwritten::refused("a program refused before its first dispatch");
    bounded_if_guarded(1, false);
    unwritten::made_again();
    assert!(!unwritten::doubted(), "no dispatch went without it");
    assert_eq!(seen(false), as_made);

    bounded_if_guarded(2, true);
    crate::submission::frame::pass_for_test(unwritten::KEPT / 2);
    bounded_if_guarded(3, false);
    crate::submission::frame::pass_for_test(unwritten::KEPT / 2 + 1);
    assert!(!unwritten::doubted(), "the frames kept have passed");
    assert_eq!(seen(false), as_made, "every call reads its numbers as they are again");

    assert_eq!(title.left_out(), [Why::NoPipeline, Why::NoPipeline, Why::OtherKind, Why::Numbers, Why::OtherKind]);
}
