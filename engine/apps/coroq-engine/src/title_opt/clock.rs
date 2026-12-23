// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::check_title_code;

const MOVE: usize = 0x0222_6040;
const MOVE_LEN: usize = 0xe6;
const MOVE_BLAKE3: &str = "300868d8f615d4bdde3cd6e8ba182e08dc90dc9422a2878c1e4d1225a4dae3fb";

const STEP_MS: usize = MOVE + 0xb7;
const STEP_MS_CUT: [u8; 3] = [0x89, 0x51, 0x10];
const STEP_MS_CARRIED: [u8; 3] = [0x89, 0x41, 0x10];

pub(super) fn carry_milliseconds(base: usize, info: &coroq_image::Image) {
    let done = check_title_code(base, info, MOVE, MOVE_LEN, MOVE_BLAKE3).and_then(|()| {
        unsafe { coroq_loader::patch(base + STEP_MS, &STEP_MS_CUT, &STEP_MS_CARRIED) }.map_err(|e| e.to_string())
    });
    match done {
        Ok(()) => tracing::info!("title clock: what a frame leaves of a millisecond goes to the next one (COROQ_CLOCK_CARRY=1)"),
        Err(e) => tracing::warn!("title clock: what a frame leaves of a millisecond stays lost: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind, Register};

    use super::super::test_image::{TitleImage, retail_image};
    use super::*;

    const RATES: [f32; 9] = [10.0, 30.0, 40.0, 60.0, 75.0, 100.0, 120.0, 144.0, 240.0];

    fn decode(rva: usize, code: &[u8]) -> Instruction {
        let one = Decoder::with_ip(64, code, rva as u64, DecoderOptions::NONE).decode();
        assert!(!one.is_invalid() && one.len() == code.len(), "title+{rva:#x}");
        one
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
}
