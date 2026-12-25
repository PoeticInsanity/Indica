// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::*;

static POOL: AtomicUsize = AtomicUsize::new(0);
static ONE_WORLD_AT_A_TIME: Mutex<()> = Mutex::new(());

core::arch::global_asm!(
    r"
    .text
    .p2align 4
    .globl coroq_test_systems
    .globl coroq_test_system_alone
    .globl coroq_test_system_by_steps
    .globl coroq_test_system_that_may_leave
    .globl coroq_test_not_a_system
    .globl coroq_test_systems_end
coroq_test_systems:
coroq_test_system_alone:
    push rbx
    push rsi
    push rdi
    push r12
    sub rsp, 0x28
    mov rbx, [rcx + 8]
    mov esi, [rdx + 0x20]
    movzx eax, word ptr [rbx + 0x20]
    lea r8, [rbx + 0x18]
    lea r9, [rbx + 0x30]
    xor ecx, ecx
    cmp esi, eax
    cmovl r9, r8
    cmovge ecx, eax
    sub esi, ecx
    shl rsi, 5
    add rsi, [r9]
    movzx r12d, word ptr [rsi + 8]
    xor edi, edi
    jmp 3f
2:
    mov rax, [rsi]
    movzx ecx, word ptr [rax + rdi*2]
    mov rax, [rip + {pool}]
    mov rdx, [rax + 0x28]
    mov edx, [rdx + rcx*4]
    andn edx, edx, [rax + 0x30]
    jne 4f
    mov rdx, [rax]
    test rdx, rdx
    je 4f
    imul ecx, [rax + 8]
    add rcx, rdx
    call 20f
4:
    inc rdi
3:
    cmp rdi, r12
    jne 2b
    mov eax, r12d
    add rsp, 0x28
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
    int3

    .p2align 4
20:
    push rsi
    push rdi
    mov eax, 0x1fa0
    call 30f
    sub rsp, rax
    mov rsi, [rcx + 8]
    mov rdi, rcx
    and rsi, -16
    cmp byte ptr [rdi + 0x184], 1
    je 5f
    mov eax, [rsi + 0x9c]
    add [rdi + 0x180], eax
    mov rcx, rdi
    call 40f
5:
    add rsp, 0x1fa0
    pop rdi
    pop rsi
    ret
    int3

    .p2align 4
30:
    ret
    int3

    .p2align 4
40:
    mov rax, [rip + {pool}]
    mov rax, [rax]
    mov edx, [rax + 0x7c0]
    mov eax, [rcx + 0x4c0]
    inc dword ptr [rcx + 0x4c0]
    ret
    int3

    .p2align 4
coroq_test_system_by_steps:
    push rsi
    sub rsp, 0x20
    mov rsi, [rcx + 8]
    mov edx, [rdx + 0x20]
    mov rcx, rsi
    call 50f
    add rsp, 0x20
    pop rsi
    ret
    int3

    .p2align 4
50:
    push rbx
    push rsi
    push rdi
    push r12
    sub rsp, 0x38
    movzx edi, word ptr [rcx + 0x20]
    mov rbx, rcx
    mov esi, edx
    xor edx, edx
    add rcx, 0x30
    lea rax, [rbx + 0x18]
    cmp edi, esi
    cmovg rcx, rax
    cmovle edx, edi
    mov eax, esi
    mov r12, [rcx]
    sub eax, edx
    shl rax, 5
    movzx esi, word ptr [r12 + rax + 8]
    test esi, esi
    je 7f
    add r12, rax
    xor edi, edi
6:
    mov rax, [r12]
    lea rcx, [rsp + 0x28]
    movzx edx, word ptr [rax + rdi*2]
    call 60f
    inc rdi
    cmp rsi, rdi
    jne 6b
7:
    mov eax, esi
    add rsp, 0x38
    pop r12
    pop rdi
    pop rsi
    pop rbx
    ret
    int3

    .p2align 4
60:
    push r12
    mov rax, [rip + {pool}]
    and edx, 0x1ffff
    xor r12d, r12d
    mov r8, [rax + 0x28]
    mov r8d, [r8 + rdx*4]
    imul edx, [rax + 8]
    andn r8d, r8d, [rax + 0x30]
    add rdx, [rax]
    test r8d, r8d
    cmove r12, rdx
    mov [rcx], r12
    test r12, r12
    je 8f
    mov rdx, [r12 + 8]
    and rdx, -16
    mov edx, [rdx + 0x9c]
    add [r12 + 0x180], edx
8:
    pop r12
    ret
    int3

    .p2align 4
coroq_test_system_that_may_leave:
    cmp qword ptr [rcx + 8], 0
    jne coroq_test_system_alone
    ret
    int3

    .p2align 4
coroq_test_not_a_system:
    mov rax, [rcx + 8]
    mov edx, [rdx + 0x20]
    add rax, rdx
    ret
    int3
coroq_test_systems_end:
    ",
    pool = sym POOL,
);

unsafe extern "system" {
    fn coroq_test_system_alone(capture: usize, job: usize) -> usize;
    fn coroq_test_system_by_steps(capture: usize, job: usize) -> usize;
    fn coroq_test_system_that_may_leave(capture: usize, job: usize) -> usize;
    fn coroq_test_not_a_system(capture: usize, job: usize) -> usize;
    static coroq_test_systems: u8;
    static coroq_test_systems_end: u8;
}

type Body = unsafe extern "system" fn(usize, usize) -> usize;

const BODIES: [Body; 2] = [coroq_test_system_alone, coroq_test_system_by_steps];

fn made_up() -> Code<'static> {
    let at = (&raw const coroq_test_systems).addr();
    let len = (&raw const coroq_test_systems_end).addr() - at;
    Code { bytes: unsafe { std::slice::from_raw_parts(&raw const coroq_test_systems, len) }, at }
}

const THING: usize = 0x800;
const WANTED: u32 = 0x8000_0001;

struct World {
    capture: [usize; 2],
    job: [u32; 16],
    _system: Box<[usize; 8]>,
    pool: Box<[usize; 8]>,
    things: Vec<[u64; THING / 8]>,
    _owners: Vec<[u64; 64]>,
    states: Vec<u32>,
    _groups: [Vec<[usize; 4]>; 2],
    _indices: Vec<Vec<u16>>,
}

impl World {
    fn new(things: usize, groups: [&[&[u16]]; 2]) -> World {
        let owners: Vec<[u64; 64]> = (0..things).map(|k| [(k as u64 + 1) << 32; 64]).collect();
        let things: Vec<[u64; THING / 8]> = (0..things)
            .map(|k| {
                let mut thing = [0; THING / 8];
                thing[1] = owners[k].as_ptr().addr() as u64 & !15 | 5;
                thing
            })
            .collect();
        let states = vec![WANTED | 2; things.len()];
        let indices: Vec<Vec<u16>> = groups.iter().flat_map(|list| list.iter().map(|group| group.to_vec())).collect();
        let mut at = indices.iter();
        let lists = groups.map(|list| {
            list.iter()
                .map(|_| at.next().unwrap())
                .map(|group| [group.as_ptr().addr(), group.len(), 0, 0])
                .collect::<Vec<_>>()
        });
        let system = Box::new([0, 0, 0, lists[0].as_ptr().addr(), lists[0].len(), 0, lists[1].as_ptr().addr(), 0]);
        let pool = [things.as_ptr().addr(), THING, 0, 0, 0, states.as_ptr().addr(), WANTED as usize, 0];
        let capture = [0, system.as_ptr().addr()];
        World {
            capture,
            job: [0; 16],
            _system: system,
            pool: Box::new(pool),
            things,
            _owners: owners,
            states,
            _groups: lists,
            _indices: indices,
        }
    }

    fn group(&mut self, number: u32) -> (usize, usize) {
        self.job[GROUP_OF_A_JOB / 4] = number;
        (self.capture.as_ptr().addr(), self.job.as_ptr().addr())
    }

    fn thing(&self, k: usize) -> usize {
        self.things[k].as_ptr().addr()
    }

    fn owner(&self, k: usize) -> usize {
        self.things[k][1] as usize & !15
    }

    fn asked(&mut self, number: u32, of_a_thing: &[u32], of_what_it_names: &[(u32, Vec<u32>)]) -> Vec<usize> {
        let (capture, job) = self.group(number);
        let pool = self.pool.as_ptr().addr();
        let system = System {
            pool: (&raw const pool).addr(),
            of_a_thing: of_a_thing.to_vec(),
            of_what_it_names: of_what_it_names.to_vec(),
        };
        let lines = RefCell::new(Vec::new());
        unsafe { ask(&system, Group::of(capture, job), |at| lines.borrow_mut().push(at.addr())) };
        lines.into_inner()
    }

    fn enter(&self) -> MutexGuard<'static, ()> {
        let turn = ONE_WORLD_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        POOL.store(self.pool.as_ptr().addr(), Relaxed);
        turn
    }
}

#[test]
fn a_system_is_known_by_its_code() {
    let pool = POOL.as_ptr().addr();
    let read = |body: Body| code::read(made_up(), body as usize);
    let alone = System { pool, of_a_thing: vec![8, 0x184, 0x4c0], of_what_it_names: vec![(8, vec![0x9c])] };
    let by_steps = System { pool, of_a_thing: vec![8, 0x180], of_what_it_names: vec![(8, vec![0x9c])] };
    assert_eq!(BODIES.map(read), [Some(alone), Some(by_steps)]);
    assert_eq!(read(coroq_test_not_a_system), None);
    assert_eq!(read(coroq_test_system_that_may_leave), None, "its group may be missing");
    assert_eq!(code::read(made_up(), 0x1000), None, "a function outside the title's code");
}

#[test]
fn code_that_lacks_one_sign_is_not_a_system() {
    let code = made_up();
    let body = coroq_test_system_alone as Body as usize;
    let changed = |from: &[u8], to: &[u8]| {
        let mut bytes = code.bytes.to_vec();
        let at =
            bytes.windows(from.len()).position(|bytes| bytes == from).expect("this instruction is in the made-up code");
        bytes[at..at + to.len()].copy_from_slice(to);
        code::read(Code { bytes: &bytes, at: code.at }, body)
    };
    assert!(changed(&[0x48, 0xC1, 0xE6, 0x05], &[0x48, 0xC1, 0xE6, 0x05]).is_some());
    let signs: [(&str, &[u8], &[u8]); 7] = [
        ("the system", &[0x48, 0x8B, 0x59, 0x08], &[0x48, 0x8B, 0x59, 0x10]),
        ("the number of the group", &[0x8B, 0x72, 0x20], &[0x8B, 0x72, 0x24]),
        ("how many groups are in the first list", &[0x0F, 0xB7, 0x43, 0x20], &[0x0F, 0xB7, 0x43, 0x22]),
        ("the first list", &[0x4C, 0x8D, 0x43, 0x18], &[0x4C, 0x8D, 0x43, 0x10]),
        ("the second list", &[0x4C, 0x8D, 0x4B, 0x30], &[0x4C, 0x8D, 0x4B, 0x38]),
        ("the size of a group", &[0x48, 0xC1, 0xE6, 0x05], &[0x48, 0xC1, 0xE6, 0x04]),
        ("the states of the things", &[0xC4, 0xE2, 0x68, 0xF2, 0x50, 0x30], &[0xC4, 0xE2, 0x68, 0xF2, 0x50, 0x34]),
    ];
    for (sign, from, to) in signs {
        assert_eq!(changed(from, to), None, "{sign}");
    }
}

#[test]
fn the_lines_of_a_whole_group_are_asked_for() {
    let mut world = World::new(8, [&[&[1, 3], &[]], &[&[5, 2, 7]]]);
    world.states[3] = WANTED & 1;
    world.things[2][1] = 3;
    world.things[5][0x40 / 8] = 0x7000_0000;
    let outside = THING as u32 - 4;
    let mut wanted = |number: u32, of: &[usize], with_an_owner: &[usize], others: &[usize]| {
        let mut lines = world.asked(number, &[8, 0x4c0], &[(8, vec![0, 0x9c]), (0x40, vec![0x20]), (outside, vec![0])]);
        let state = |k: usize| world.states.as_ptr().addr() + 4 * k;
        let of_things = of.iter().flat_map(|k| [state(*k), world.thing(*k) + 8, world.thing(*k) + 0x4c0]);
        let of_owners = with_an_owner.iter().flat_map(|k| [world.owner(*k), world.owner(*k) + 0x9c]);
        let mut expected: Vec<usize> = of_things.chain(of_owners).chain(others.iter().copied()).collect();
        lines.sort_unstable();
        expected.sort_unstable();
        assert_eq!(lines, expected, "group {number}");
    };
    wanted(0, &[1, 3], &[1], &[]);
    wanted(1, &[], &[], &[]);
    wanted(2, &[5, 2, 7], &[5, 7], &[0x7000_0020]);
}

#[test]
fn nothing_is_asked_for_without_things_or_a_pool() {
    let mut world = World::new(4, [&[&[1, 3]], &[]]);
    assert_eq!(world.asked(0, &[8], &[]).len(), 4, "no line of an owner is known: the things are not read");
    world.pool[0] = 0;
    assert!(world.asked(0, &[8], &[(8, vec![0])]).is_empty());
    let (capture, job) = world.group(0);
    let no_pool = 0usize;
    let system =
        System { pool: (&raw const no_pool).addr(), of_a_thing: vec![8], of_what_it_names: vec![(8, vec![0])] };
    unsafe { ask(&system, Group::of(capture, job), |_| panic!("no pool")) };
}

#[test]
fn a_thing_is_asked_for_long_before_its_owner() {
    let all: Vec<u16> = (0..50).collect();
    let mut world = World::new(50, [&[&all], &[]]);
    let lines = world.asked(0, &[8], &[(8, vec![0x9c])]);
    let place = |at: usize| lines.iter().position(|line| *line == at).unwrap();
    for k in 0..50 {
        let (thing, owner) = (place(world.thing(k) + 8), place(world.owner(k) + 0x9c));
        assert!(thing < owner, "thing {k}");
        let others = lines[thing..owner].iter().filter(|line| (0..50).any(|k| **line == world.thing(k) + 8)).count();
        assert!(k >= 32 || others >= TOGETHER, "thing {k}: {others} others in between");
    }
    assert_eq!(lines.len(), 50 * 3);
}

#[test]
fn a_system_runs_once_and_does_the_same_whatever_was_asked() {
    for body in BODIES {
        let group: Vec<u16> = (0..40).rev().collect();
        let [mut alone, mut through] = [(); 2].map(|()| World::new(40, [&[&group], &[]]));
        for world in [&mut alone, &mut through] {
            world.states[7] = 0;
            world.things[9][0x184 / 8] = 1 << 32;
        }
        let entered = alone.entered(|capture, job| unsafe { body(capture, job) });
        let mut calls = 0;
        let ran = through.entered(|capture, job| {
            let system = code::read(made_up(), body as usize).unwrap();
            let group = unsafe { Group::of(capture, job) };
            unsafe { ask(&system, group, |at| _mm_prefetch::<_MM_HINT_T0>(at.cast())) };
            run(body as usize, capture, job, || {
                calls += 1;
                unsafe { body(capture, job) }
            })
        });
        assert_eq!((ran, calls), (entered, 1));
        assert_eq!(entered, 40);
        let without_owners =
            |world: &World| world.things.iter().map(|t| (t[0], t[0x180 / 8], t[0x4c0 / 8])).collect::<Vec<_>>();
        assert_eq!(without_owners(&alone), without_owners(&through));
        assert!(without_owners(&alone).iter().filter(|thing| thing.1 as u32 != 0).count() >= 38);
    }
}

impl World {
    fn entered(&mut self, run: impl FnOnce(usize, usize) -> usize) -> usize {
        let _turn = self.enter();
        let (capture, job) = self.group(0);
        run(capture, job)
    }
}

fn own_code() -> Range<usize> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    unsafe {
        let headers = base + word::<u32>(base + 0x3C) as usize;
        let start = base + word::<u32>(headers + 0x2C) as usize;
        start..start + word::<u32>(headers + 0x1C) as usize
    }
}

#[test]
fn a_function_is_read_once_and_another_is_left_alone() {
    start(own_code());
    let both = std::thread::scope(|scope| {
        let looks = || BODIES.map(|body| met(body as usize).map(|system| std::ptr::from_ref(system).addr()));
        let all: Vec<_> = (0..8).map(|_| scope.spawn(looks)).collect();
        all.into_iter().map(|one| one.join().unwrap()).collect::<Vec<_>>()
    });
    assert!(both.iter().all(|one| *one == both[0] && one.iter().all(Option::is_some)));
    let other = coroq_test_not_a_system as Body as usize;
    assert!(met(other).is_none() && met(other).is_none());
    assert_eq!(run(other, 0, 0, || 77), 77, "its arguments are not read");
    assert!(met(0x10).is_none());
}

#[test]
#[ignore = "reads every function of the title, on the PC that has its image"]
fn the_systems_of_the_title() {
    let Some((base, _turn)) = crate::hooks::title_image::mapped_without_running() else { return };
    let headers = base + unsafe { word::<u32>(base + 0x3C) } as usize;
    let at = |field: usize| unsafe { word::<u32>(headers + field) as usize };
    let code = Code {
        bytes: unsafe { std::slice::from_raw_parts((base + at(0x2C)) as *const u8, at(0x1C)) },
        at: base + at(0x2C),
    };
    let functions = (0..at(0xA4) / 12).map(|k| unsafe { word::<u32>(base + at(0xA0) + 12 * k) } as usize);
    let began = std::time::Instant::now();
    let mut known = 0;
    for function in functions {
        if let Some(system) = code::read(code, base + function) {
            known += 1;
            println!(
                "SYSTEM {function:x} {:x} {:x?} {:x?}",
                system.pool - base,
                system.of_a_thing,
                system.of_what_it_names
            );
        }
    }
    println!("{known} systems in {:?}", began.elapsed());
    assert_eq!(known, 852);
}

#[test]
#[ignore = "a measure of time, for a quiet PC"]
fn what_asking_in_advance_gives() {
    const THINGS: u16 = 60_000;
    let mut all: Vec<u16> = (0..THINGS).collect();
    let mut dice = 0x2545_F491_4F6C_DD1Du64;
    for k in (1..all.len()).rev() {
        dice = dice.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        all.swap(k, (dice >> 33) as usize % (k + 1));
    }
    let groups: Vec<&[u16]> = all.chunks(60).collect();
    let mut world = World::new(usize::from(THINGS), [&groups, &[]]);
    let _turn = world.enter();
    let body = BODIES[0];
    let system = code::read(made_up(), body as usize).unwrap();
    let mut each = |groups: std::ops::Range<u32>, in_advance: bool| {
        let (many, began) = (groups.len(), std::time::Instant::now());
        for number in groups {
            let (capture, job) = world.group(number);
            if in_advance {
                unsafe { ask(&system, Group::of(capture, job), |at| _mm_prefetch::<_MM_HINT_T0>(at.cast())) };
            }
            unsafe { body(capture, job) };
        }
        began.elapsed().as_nanos() as f64 / (many * 60) as f64
    };
    let middle = |mut times: Vec<f64>| {
        times.sort_unstable_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let turns = |each: &mut dyn FnMut(bool) -> f64| {
        let both: Vec<[f64; 2]> = (0..41).map(|_| [each(false), each(true)]).collect();
        [0, 1].map(|k| middle(both.iter().map(|one| one[k]).collect()))
    };
    let [far, far_ahead] = turns(&mut |ahead| each(0..1000, ahead));
    let [near, near_ahead] = turns(&mut |ahead| (0..200).map(|_| each(7..8, ahead)).sum::<f64>() / 200.0);
    println!("in memory: {far:.1} ns a thing, {far_ahead:.1} asked in advance; at hand: {near:.1}, {near_ahead:.1}");
}
