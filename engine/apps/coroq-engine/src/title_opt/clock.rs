// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use super::check_title_code;

const MOVE: usize = 0x0222_6040;
const MOVE_LEN: usize = 0xe6;
const MOVE_BLAKE3: &str = "300868d8f615d4bdde3cd6e8ba182e08dc90dc9422a2878c1e4d1225a4dae3fb";

const STEP_MS: usize = MOVE + 0xb7;
const STEP_MS_CUT: [u8; 3] = [0x89, 0x51, 0x10];
const STEP_MS_CARRIED: [u8; 3] = [0x89, 0x41, 0x10];

const LAST_MOVE: usize = 0x0222_68f2;
const LAST_MOVE_CALL: [u8; 5] = [0xe8, 0x49, 0xf7, 0xff, 0xff];
const CLOCK_STEP: usize = 0xc;

const ASKED_RATE: usize = 0x03ea_f5d0;
const SCRIPTS_ASK: usize = 0x03e8_7e6e;
const SCRIPTS_ASK_CALL: [u8; 5] = [0xe8, 0x5d, 0x77, 0x02, 0x00];
const FASTEST_MODE: i32 = 60;

pub(super) fn carry_milliseconds(base: usize, info: &coroq_image::Image) {
    let done = check_title_code(base, info, MOVE, MOVE_LEN, MOVE_BLAKE3).and_then(|()| {
        unsafe { coroq_loader::patch(base + STEP_MS, &STEP_MS_CUT, &STEP_MS_CARRIED) }.map_err(|e| e.to_string())
    });
    match done {
        Ok(()) => tracing::info!("title clock: what a frame leaves of a millisecond goes to the next one (COROQ_CLOCK_CARRY=1)"),
        Err(e) => tracing::warn!("title clock: what a frame leaves of a millisecond stays lost: {e}"),
    }
}

struct Floor {
    seconds: f32,
    times: f32,
}

impl Floor {
    const fn new(seconds: f32, times: f32) -> Floor {
        Floor { seconds, times }
    }

    fn after(&self, step: f32) -> f32 {
        let shortest = if step > 0.0 { self.seconds.min(step) } else { self.seconds };
        shortest * self.times
    }
}

const FLOORS: [Floor; 5] = [
    Floor::new(1.0 / 30.0, 1.0),
    Floor::new(1.0 / 60.0, 1.0),
    Floor::new(1.0 / 100.0, 1.0),
    Floor::new(1.0 / 120.0, 1.0),
    Floor::new(1.0 / 120.0, 10.0),
];

struct Read {
    rva: usize,
    code: &'static [u8],
    floor: usize,
}

impl Read {
    const fn new(rva: usize, code: &'static [u8], floor: usize) -> Read {
        Read { rva, code, floor }
    }

    fn field(&self) -> std::ops::Range<usize> {
        let at = if self.code[0] == 0xc4 { 5 } else { 4 };
        at..at + 4
    }

    fn aimed_at(&self, base: usize, data: usize) -> Result<Vec<u8>, String> {
        let next = base + self.rva + self.code.len();
        let away = i32::try_from(data as i64 - next as i64).map_err(|_| format!("{data:#x} is too far from title+{:#x}", self.rva))?;
        let mut code = self.code.to_vec();
        code[self.field()].copy_from_slice(&away.to_le_bytes());
        Ok(code)
    }
}

const READS: [Read; 18] = [
    Read::new(0x0088_ea1b, &[0xc5, 0x3a, 0xc2, 0x05, 0x90, 0xcc, 0x8c, 0x05, 0x01], 0),
    Read::new(0x0088_ea24, &[0xc4, 0x62, 0x79, 0x18, 0x25, 0x87, 0xcc, 0x8c, 0x05], 0),
    Read::new(0x00b7_4df6, &[0xc4, 0xe2, 0x79, 0x18, 0x15, 0x11, 0x50, 0x5e, 0x05], 1),
    Read::new(0x00b7_4e03, &[0xc5, 0xfa, 0xc2, 0x05, 0x04, 0x50, 0x5e, 0x05, 0x01], 1),
    Read::new(0x0124_21e0, &[0xc5, 0xb2, 0xc2, 0x0d, 0x27, 0x7c, 0xf1, 0x04, 0x01], 1),
    Read::new(0x0124_21e9, &[0xc4, 0xe2, 0x79, 0x18, 0x15, 0x1e, 0x7c, 0xf1, 0x04], 1),
    Read::new(0x031e_5c7f, &[0xc5, 0xca, 0xc2, 0x0d, 0x88, 0x41, 0xf7, 0x02, 0x01], 1),
    Read::new(0x031e_5c88, &[0xc4, 0xe2, 0x79, 0x18, 0x15, 0x7f, 0x41, 0xf7, 0x02], 1),
    Read::new(0x031e_69c7, &[0xc5, 0x82, 0xc2, 0x0d, 0x40, 0x34, 0xf7, 0x02, 0x01], 1),
    Read::new(0x031e_69d0, &[0xc4, 0xe2, 0x79, 0x18, 0x15, 0x37, 0x34, 0xf7, 0x02], 1),
    Read::new(0x0199_03f9, &[0xc5, 0x72, 0x5f, 0x05, 0xf3, 0x9a, 0x7c, 0x04], 2),
    Read::new(0x0199_16ec, &[0xc5, 0xe2, 0x5f, 0x1d, 0x00, 0x88, 0x7c, 0x04], 2),
    Read::new(0x0083_3ba4, &[0xc4, 0xe2, 0x79, 0x18, 0x15, 0x3f, 0x60, 0x92, 0x05], 3),
    Read::new(0x0083_3bb9, &[0xc5, 0xfa, 0xc2, 0x05, 0x2a, 0x60, 0x92, 0x05, 0x01], 3),
    Read::new(0x00f0_a7ad, &[0xc5, 0x42, 0xc2, 0x05, 0x36, 0xf4, 0x24, 0x05, 0x01], 3),
    Read::new(0x00f0_a7b6, &[0xc4, 0x62, 0x79, 0x18, 0x25, 0x2d, 0xf4, 0x24, 0x05], 3),
    Read::new(0x009e_5daa, &[0xc5, 0xba, 0xc2, 0x05, 0x39, 0x3e, 0x77, 0x05, 0x01], 3),
    Read::new(0x009e_5db3, &[0xc4, 0xe2, 0x79, 0x18, 0x0d, 0x78, 0x44, 0x77, 0x05], 4),
];

static OWN_MOVE: AtomicUsize = AtomicUsize::new(0);
static FLOORS_AT: AtomicUsize = AtomicUsize::new(0);

const TOLD_EVERY: f64 = 60.0;

struct Minute {
    frames: u32,
    short: u32,
    real: f64,
    title: f64,
    least: f32,
    most: f32,
}

impl Minute {
    const fn new() -> Minute {
        Minute { frames: 0, short: 0, real: 0.0, title: 0.0, least: f32::INFINITY, most: 0.0 }
    }

    fn frame(&mut self, seconds: f32, step: f32) -> Option<Minute> {
        self.frames += 1;
        self.short += u32::from(seconds < 1.0 / 60.0);
        self.real += f64::from(seconds);
        self.title += f64::from(step);
        self.least = self.least.min(seconds);
        self.most = self.most.max(seconds);
        (self.real >= TOLD_EVERY).then(|| std::mem::replace(self, Minute::new()))
    }

    fn tell(&self) {
        tracing::info!(
            "title clock: {:.2} s of the title's time in {:.2} s, {} frames of {:.1} to {:.1} ms, {} of them shorter than a 60th of a second",
            self.title,
            self.real,
            self.frames,
            self.least * 1000.0,
            self.most * 1000.0,
            self.short
        );
    }
}

static TOLD: AtomicBool = AtomicBool::new(false);
static MINUTE: Mutex<Minute> = Mutex::new(Minute::new());

fn hold_floors(at: usize, step: f32) {
    for (n, floor) in FLOORS.iter().enumerate() {
        unsafe { AtomicU32::from_ptr((at as *mut u32).add(n)) }.store(floor.after(step).to_bits(), Relaxed);
    }
}

extern "win64" fn real_clock_moves(clock: *mut u8, seconds: f32, scale: f32, bounded: u32) {
    let own: extern "win64" fn(*mut u8, f32, f32, u32) = unsafe { std::mem::transmute(OWN_MOVE.load(Relaxed)) };
    own(clock, seconds, scale, bounded);
    let step = f32::from_bits(unsafe { AtomicU32::from_ptr(clock.add(CLOCK_STEP).cast()) }.load(Relaxed));
    coroq_hle::title_clock_moved(step);
    let floors = FLOORS_AT.load(Relaxed);
    if floors != 0 {
        hold_floors(floors, step);
    }
    if TOLD.load(Relaxed)
        && let Some(minute) = MINUTE.lock().unwrap_or_else(PoisonError::into_inner).frame(seconds, step)
    {
        minute.tell();
    }
}

fn hold_last_move(base: usize) -> Result<(), String> {
    OWN_MOVE.store(base + MOVE, Relaxed);
    unsafe { coroq_loader::call_site(base + LAST_MOVE, &LAST_MOVE_CALL, real_clock_moves as *const () as usize) }.map_err(|e| e.to_string())
}

fn place_floors(base: usize) -> Result<(), String> {
    let at = coroq_loader::near_data(base + MOVE, FLOORS.len() * size_of::<f32>()).map_err(|e| e.to_string())?;
    hold_floors(at, f32::MAX);
    let aimed = READS.iter().map(|read| read.aimed_at(base, at + read.floor * size_of::<f32>())).collect::<Result<Vec<_>, _>>()?;
    let edits: Vec<_> = READS.iter().zip(&aimed).map(|(read, new)| (base + read.rva, read.code, new.as_slice())).collect();
    unsafe { coroq_loader::patch_all(&edits) }.map_err(|e| e.to_string())?;
    FLOORS_AT.store(at, Relaxed);
    Ok(())
}

fn follow_short_frames(base: usize) {
    match place_floors(base) {
        Ok(()) => tracing::info!("title clock: the movements that never step by less than a 30th to a 120th of a second follow shorter frames (COROQ_STEP_FLOORS=1)"),
        Err(e) => tracing::warn!("title clock: the movements with a least step keep it in shorter frames: {e}"),
    }
}

pub(super) fn follow(base: usize, floors: bool, told: bool) {
    if let Err(e) = hold_last_move(base) {
        tracing::warn!("title clock: neither followed nor told: {e}");
        return;
    }
    TOLD.store(told, Relaxed);
    if floors {
        follow_short_frames(base);
    }
}

static OWN_RATE: AtomicUsize = AtomicUsize::new(0);

extern "win64" fn rate_for_scripts() -> i32 {
    static SAID: AtomicBool = AtomicBool::new(false);
    let own: extern "win64" fn() -> i32 = unsafe { std::mem::transmute(OWN_RATE.load(Relaxed)) };
    let asked = own();
    let told = asked.min(FASTEST_MODE);
    if !SAID.load(Relaxed) && !SAID.swap(true, Relaxed) {
        tracing::info!("title clock: a script asked for the frame rate: told {told}, the title runs for {asked}");
    }
    told
}

fn place_script_rate(base: usize) -> Result<(), String> {
    OWN_RATE.store(base + ASKED_RATE, Relaxed);
    unsafe { coroq_loader::call_site(base + SCRIPTS_ASK, &SCRIPTS_ASK_CALL, rate_for_scripts as *const () as usize) }.map_err(|e| e.to_string())
}

pub(super) fn tell_scripts_a_known_rate(base: usize) {
    match place_script_rate(base) {
        Ok(()) => tracing::info!("title clock: scripts are told {FASTEST_MODE} frames a second at most, the title's fastest mode (COROQ_SCRIPT_RATE=1)"),
        Err(e) => tracing::warn!("title clock: scripts are told the rate the title runs for: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

    use super::super::test_image::{RCX, RDX, RSI, Registers, TitleImage, retail_image};
    use super::*;

    const RATES: [f32; 9] = [10.0, 30.0, 40.0, 60.0, 75.0, 100.0, 120.0, 144.0, 240.0];
    const LEAVE_LEN: usize = 14;
    static ONE_IMAGE: Mutex<()> = Mutex::new(());

    fn decode(rva: usize, code: &[u8]) -> Instruction {
        let one = Decoder::with_ip(64, code, rva as u64, DecoderOptions::NONE).decode();
        assert!(!one.is_invalid() && one.len() == code.len(), "title+{rva:#x}");
        one
    }

    fn constant(read: &Read) -> usize {
        decode(read.rva, read.code).ip_rel_memory_address() as usize
    }

    fn vector(register: Register) -> usize {
        register as usize - Register::XMM0 as usize
    }

    #[test]
    fn one_byte_gives_the_step_the_milliseconds_the_total_took() {
        let [cut, carried] = [STEP_MS_CUT, STEP_MS_CARRIED].map(|code| decode(STEP_MS, &code));
        for one in [cut, carried] {
            assert_eq!((one.mnemonic(), one.op0_kind()), (Mnemonic::Mov, OpKind::Memory));
            assert_eq!((one.memory_base(), one.memory_displacement64()), (Register::RCX, 0x10));
        }
        assert_eq!((cut.op1_register(), carried.op1_register()), (Register::EDX, Register::EAX));
    }

    #[test]
    fn a_floor_is_the_titles_own_until_a_frame_is_shorter() {
        for floor in &FLOORS {
            let own = floor.seconds * floor.times;
            for step in [f32::MAX, 1.0, 1.0 / 15.0, floor.seconds, 0.0, -1.0, f32::NAN] {
                assert_eq!(floor.after(step).to_bits(), own.to_bits(), "{step}");
            }
            for step in [floor.seconds * 0.99, 1.0 / 144.0, 1.0 / 1000.0] {
                assert_eq!(floor.after(step), step.min(floor.seconds) * floor.times);
            }
        }
    }

    #[test]
    fn each_read_keeps_its_operation_and_changes_only_its_address() {
        let data = 0x0900_0000;
        for read in &READS {
            let new = read.aimed_at(0, data + read.floor * 4).unwrap();
            let (old, new) = (decode(read.rva, read.code), decode(read.rva, &new));
            assert_eq!(new.ip_rel_memory_address() as usize, data + read.floor * 4);
            assert_eq!((old.code(), old.op0_register(), old.op_count()), (new.code(), new.op0_register(), new.op_count()));
            assert_eq!(old.op1_register(), new.op1_register());
            assert!(matches!(old.mnemonic(), Mnemonic::Vcmpss | Mnemonic::Vbroadcastss | Mnemonic::Vmaxss), "{old:?}");
            if old.mnemonic() == Mnemonic::Vcmpss {
                assert_eq!((old.immediate8(), new.immediate8()), (1, 1), "less than");
            }
        }
        assert!(READS[0].aimed_at(0, 1 << 40).is_err());
    }

    fn runs() -> Vec<(usize, usize, Vec<&'static Read>)> {
        let mut runs: Vec<(usize, usize, Vec<&'static Read>)> = Vec::new();
        for read in &READS {
            match runs.last_mut() {
                Some(run) if run.1 == read.rva => {
                    run.1 += read.code.len();
                    run.2.push(read);
                }
                _ => runs.push((read.rva, read.rva + read.code.len(), vec![read])),
            }
        }
        runs
    }

    fn run(image: &TitleImage, (start, end): (usize, usize), with: &mut Registers) {
        let after = image.code(end, LEAVE_LEN);
        image.leave_at(end);
        unsafe { image.enter_at(start, with) };
        image.write(end, &after);
    }

    fn compare_with(image: &TitleImage, step: f32, floor_of: impl Fn(&Floor) -> f32) {
        for (start, end, reads) in runs() {
            let mut with = Registers { vector: [[step.to_bits(); 4]; 16], ..Registers::default() };
            run(image, (start, end), &mut with);
            for read in reads {
                let one = decode(read.rva, read.code);
                let got = with.vector[vector(one.op0_register())];
                let floor = floor_of(&FLOORS[read.floor]);
                let want = match one.mnemonic() {
                    Mnemonic::Vcmpss => if step < floor { u32::MAX } else { 0 },
                    Mnemonic::Vbroadcastss => floor.to_bits(),
                    _ => step.max(floor).to_bits(),
                };
                assert_eq!(got[0], want, "title+{:#x} in a frame of {step} s", read.rva);
            }
        }
    }

    fn last_move(image: &TitleImage, clock: &mut [u32; 8], seconds: f32) {
        let mut with = Registers::default();
        with.general[RCX] = clock.as_mut_ptr() as u64;
        with.general[9] = 1;
        with.vector[1][0] = seconds.to_bits();
        with.vector[2][0] = 1f32.to_bits();
        run(image, (LAST_MOVE, LAST_MOVE + LAST_MOVE_CALL.len()), &mut with);
    }

    extern "win64" fn plain_move(clock: *mut u8, seconds: f32, scale: f32, _: u32) {
        unsafe { clock.add(CLOCK_STEP).cast::<f32>().write(seconds * scale) };
    }

    #[test]
    fn every_movement_steps_by_the_frame_it_is_in() {
        let _one = ONE_IMAGE.lock().unwrap_or_else(|e| e.into_inner());
        let floors: Vec<_> = FLOORS.iter().map(|f| (f.seconds * f.times).to_le_bytes()).collect();
        let mut parts: Vec<(usize, &[u8])> = READS.iter().map(|r| (r.rva, r.code)).collect();
        parts.extend(READS.iter().map(|r| (constant(r), floors[r.floor].as_slice())));
        parts.extend([(MOVE, &[0xcc; 16][..]), (LAST_MOVE, &LAST_MOVE_CALL[..])]);
        let title = TitleImage::with_code(&parts);
        let ours = TitleImage::with_code(&parts);
        ours.jump_at(MOVE, plain_move as *const () as usize);
        hold_last_move(ours.base()).unwrap();
        last_move(&ours, &mut [0; 8], 1.0 / 240.0);
        assert_eq!(ours.code(READS[0].rva, READS[0].code.len()), READS[0].code, "no floor followed yet");
        place_floors(ours.base()).unwrap();
        compare_with(&ours, 1.0 / 240.0, |floor| floor.seconds * floor.times);
        let mut clock = [0u32; 8];
        for step in RATES.map(|rate| 1.0 / rate) {
            compare_with(&title, step, |floor| floor.seconds * floor.times);
            last_move(&ours, &mut clock, step);
            assert_eq!(clock[3], step.to_bits(), "the title's own clock moved");
            compare_with(&ours, step, |floor| floor.after(step));
        }
        assert!(place_floors(ours.base()).is_err() && hold_last_move(ours.base()).is_err(), "placed once");
        let mut other = parts.clone();
        other[7].1 = &[0x90; 9];
        let other = TitleImage::with_code(&other);
        assert!(place_floors(other.base()).is_err());
        for (n, read) in READS.iter().enumerate().filter(|(n, _)| *n != 7) {
            assert_eq!(other.code(read.rva, read.code.len()), read.code, "read {n} left alone");
        }
    }

    const SCRIPT_COMMAND: (usize, usize) = (SCRIPTS_ASK, 0x03e8_7e7c);

    fn told_to_a_script(image: &TitleImage) -> i64 {
        let mut result = i64::MIN;
        let call = [0, &raw mut result as u64, 0];
        let mut with = Registers::default();
        with.general[RSI] = call.as_ptr() as u64;
        run(image, SCRIPT_COMMAND, &mut with);
        result
    }

    #[test]
    fn scripts_hear_a_mode_of_the_title_and_never_a_faster_rate() {
        static ASKED: AtomicU32 = AtomicU32::new(0);
        extern "win64" fn asked() -> i32 {
            ASKED.load(Relaxed) as i32
        }
        let _one = ONE_IMAGE.lock().unwrap_or_else(|e| e.into_inner());
        let command = [&SCRIPTS_ASK_CALL[..], &[0x48, 0x8b, 0x4e, 0x08, 0x48, 0x98, 0x48, 0x89, 0x01]].concat();
        assert_eq!(command.len(), SCRIPT_COMMAND.1 - SCRIPT_COMMAND.0);
        let title = TitleImage::with_code(&[(SCRIPTS_ASK, &command), (ASKED_RATE, &[0xcc; 16])]);
        title.jump_at(ASKED_RATE, asked as *const () as usize);
        let tell = |rate: u32| {
            ASKED.store(rate, Relaxed);
            told_to_a_script(&title)
        };
        assert_eq!([30, 40, 60, 120, 1000].map(&tell), [30, 40, 60, 120, 1000]);
        place_script_rate(title.base()).unwrap();
        assert_eq!([0, 30, 40, 60, 61, 120, 1000].map(&tell), [0, 30, 40, 60, 60, 60, 60]);
        assert!(place_script_rate(title.base()).is_err(), "placed once");
    }

    #[test]
    fn a_minute_tells_how_far_the_titles_clock_went() {
        let mut minute = Minute::new();
        let mut told = (0..6_000).filter_map(|n| match n % 100 {
            0 => minute.frame(0.1, 1.0 / 15.0),
            _ => minute.frame(0.01, 0.01),
        });
        let first = told.next().unwrap();
        assert!((60.0..60.1).contains(&first.real) && first.frames > 5_400 && first.short == first.frames - first.frames.div_ceil(100));
        assert!((first.real - first.title - f64::from(first.frames.div_ceil(100)) * (0.1 - 1.0 / 15.0)).abs() < 1e-3);
        assert_eq!((first.least, first.most), (0.01, 0.1));
        assert!(told.next().is_none());
        assert!(minute.frames > 0 && minute.real < 60.0, "the next minute began");
    }

    const FRAMES: usize = 20_000;
    const BOUNDED: usize = 0x0745_3cc0;
    const LEAST_STEP: usize = 0x0684_9844;
    const LEAST_OF_ALL: usize = 0x0684_7660;

    fn unlimited(image: &TitleImage) {
        unsafe {
            ((image.base() + BOUNDED) as *mut u8).write(1);
            ((image.base() + LEAST_STEP) as *mut f32).write(1.0 / 1000.0);
            ((image.base() + LEAST_OF_ALL) as *mut f32).write(1.0 / 3000.0);
        }
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE"]
    fn the_titles_timers_lose_nothing_at_any_frame_rate() {
        let (file, info) = retail_image();
        let [title, ours] = [(); 2].map(|()| TitleImage::retail(&file, &info, &[(MOVE, MOVE + MOVE_LEN)]));
        unlimited(&title);
        unlimited(&ours);
        carry_milliseconds(ours.base(), &info);
        assert_eq!(ours.code(STEP_MS, 3), STEP_MS_CARRIED);
        for rate in RATES {
            let [lost, kept] = [&title, &ours].map(|image| {
                let moves: extern "win64" fn(*mut u32, f32, f32, u32) = unsafe { std::mem::transmute(image.base() + MOVE) };
                let mut clock = [0u32; 8];
                let mut real = 0f64;
                let mut steps = 0u64;
                for n in 0..FRAMES {
                    let seconds = (1.0 + 0.2 * ((n * 7919 % 1000) as f32 / 1000.0 - 0.5)) / rate;
                    real += f64::from(seconds.min(1.0 / 15.0));
                    moves(clock.as_mut_ptr(), seconds, 1.0, 1);
                    steps += u64::from(clock[4]);
                }
                assert!((f64::from(clock[0]) - real * 1000.0).abs() < 60.0, "{} ms of {:.0}", clock[0], real * 1000.0);
                f64::from(clock[0]) - steps as f64
            });
            assert_eq!(kept, 0.0, "at {rate} frames a second");
            let share = lost * f64::from(rate) / FRAMES as f64 / 10.0;
            println!("{rate} frames a second: the timers counted in the step lost {lost} ms, {share:.1} % of the time");
            assert!(lost > 0.3 * FRAMES as f64);
        }
    }

    const CLOCKS_END: (usize, usize) = (0x0222_68e0, 0x0222_68f7);
    const REAL_CLOCK: usize = 0x0ab7_3138;
    const GROUND_STEP: (usize, usize) = (0x00b7_4dee, 0x00b7_4e12);
    const ENTITY_STEP: (usize, usize) = (0x0083_3b9c, 0x0083_3bc8);

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE"]
    fn the_titles_movements_follow_its_real_clock() {
        let _one = ONE_IMAGE.lock().unwrap_or_else(|e| e.into_inner());
        let (file, info) = retail_image();
        let mut spans: Vec<_> = READS.iter().map(|r| (r.rva, r.rva + r.code.len())).collect();
        spans.extend([(MOVE, MOVE + MOVE_LEN), CLOCKS_END, GROUND_STEP, ENTITY_STEP]);
        let [title, ours] = [(); 2].map(|()| TitleImage::retail(&file, &info, &spans));
        for read in &READS {
            let own = unsafe { ((title.base() + constant(read)) as *const u32).read() };
            assert_eq!(own, FLOORS[read.floor].after(f32::MAX).to_bits(), "title+{:#x}", read.rva);
        }
        unlimited(&title);
        unlimited(&ours);
        hold_last_move(ours.base()).unwrap();
        place_floors(ours.base()).unwrap();
        for step in RATES.map(|rate| 1.0 / rate) {
            compare_with(&title, step, |floor| floor.seconds * floor.times);
            let mut with = Registers::default();
            with.vector[6][0] = 1f32.to_bits();
            with.vector[7][0] = step.to_bits();
            run(&ours, CLOCKS_END, &mut with);
            let real = unsafe { ((ours.base() + REAL_CLOCK + CLOCK_STEP) as *const f32).read() };
            assert_eq!(real, step.min(1.0 / 15.0), "the clock without slow motion");
            compare_with(&ours, step, |floor| floor.after(real));
            let entity = [step];
            let bounded = |image: &TitleImage, span: (usize, usize)| {
                let mut with = Registers::default();
                with.vector[0][0] = step.to_bits();
                with.general[RCX] = entity.as_ptr() as u64;
                with.general[RDX] = entity.as_ptr() as u64;
                run(image, span, &mut with);
                f32::from_bits(with.vector[0][0])
            };
            assert_eq!(bounded(&title, GROUND_STEP), step.clamp(1.0 / 60.0, 0.1));
            assert_eq!(bounded(&ours, GROUND_STEP), step.min(0.1));
            assert_eq!(bounded(&title, ENTITY_STEP), step.clamp(1.0 / 120.0, 1.0 / 30.0));
            assert_eq!(bounded(&ours, ENTITY_STEP), step.min(1.0 / 30.0));
        }
    }

    const ASKED_RATE_LEN: usize = 0x1d;
    const MICROSECONDS: usize = 0x098f_84ac;

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE"]
    fn the_titles_scripts_hear_its_three_modes_and_never_more() {
        let _one = ONE_IMAGE.lock().unwrap_or_else(|e| e.into_inner());
        let (file, info) = retail_image();
        let spans = [SCRIPT_COMMAND, (ASKED_RATE, ASKED_RATE + ASKED_RATE_LEN)];
        let [title, ours] = [(); 2].map(|()| TitleImage::retail(&file, &info, &spans));
        place_script_rate(ours.base()).unwrap();
        for (asked, told) in [(30, 30), (40, 40), (60, 60), (120, 60), (1000, 60)] {
            let heard = [&title, &ours].map(|image| {
                unsafe { ((image.base() + MICROSECONDS) as *mut u32).write((1e6 / asked as f32) as u32) };
                told_to_a_script(image)
            });
            assert_eq!(heard, [asked, told]);
        }
    }
}
