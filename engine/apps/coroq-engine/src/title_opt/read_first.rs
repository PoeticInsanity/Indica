// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::check_title_code;

struct Rewrite {
    what: &'static str,
    rva: usize,
    len: usize,
    blake3: &'static str,
    parts: [(usize, &'static [u8], &'static [u8]); 2],
}

const MARK_BIT: Rewrite = Rewrite {
    what: "streaming bit",
    rva: 0x04d9_edf0,
    len: 96,
    blake3: "c3c8c94dc718b100c53d7b577a05f3e390fde2e24e20468b07f0943c6ea1158c",
    parts: [
        (12, &[0x74, 0x3c], &[0x74, 0x3e]),
        (
            44,
            &[
                0x41, 0xb9, 0x01, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x14, 0x92, 0xc4, 0x42, 0x39,
                0xf7, 0xc1, 0x48, 0xc1, 0xe2, 0x05, 0x48, 0x8b, 0x4c, 0x11, 0x58, 0xf0, 0x44,
                0x09, 0x04, 0x81, 0xc3, 0x48, 0x8b, 0x81, 0x78, 0x76, 0x00, 0x00, 0xf0, 0x81,
                0x88, 0x48, 0x49, 0x10, 0x00, 0x00, 0x40, 0x00, 0x00, 0xc3, 0xcc, 0xcc, 0xcc,
            ],
            &[
                0x45, 0x31, 0xc9, 0x45, 0x0f, 0xab, 0xc1, 0x48, 0x8d, 0x14, 0x92, 0x48, 0xc1,
                0xe2, 0x05, 0x48, 0x8b, 0x4c, 0x11, 0x58, 0x44, 0x85, 0x0c, 0x81, 0x75, 0x05,
                0xf0, 0x44, 0x09, 0x0c, 0x81, 0xc3, 0x48, 0x8b, 0x81, 0x78, 0x76, 0x00, 0x00,
                0xf0, 0x81, 0x88, 0x48, 0x49, 0x10, 0x00, 0x00, 0x40, 0x00, 0x00, 0xc3, 0xcc,
            ],
        ),
    ],
};

const UPDATE_LOOP: Rewrite = Rewrite {
    what: "update loop",
    rva: 0x04ee_a9a0,
    len: 205,
    blake3: "45f47cb8dab55d69db4cbedb32a0707c35425df3fa9306bf026103bbe8940e01",
    parts: [
        (
            0x63,
            &[
                0x89, 0xc0, 0x48, 0xc1, 0xe0, 0x05, 0xf6, 0x44, 0x03, 0x0c, 0x01, 0x74, 0x59,
                0x48, 0x8b, 0x14, 0x03, 0x48, 0x8b, 0x4a, 0x28, 0x48, 0x01, 0xd8,
            ],
            &[
                0x48, 0xc1, 0xe0, 0x05, 0x48, 0x01, 0xd8, 0x0f, 0x18, 0x48, 0x40, 0xf6, 0x40,
                0x0c, 0x01, 0x74, 0x55, 0x48, 0x8b, 0x10, 0x48, 0x8b, 0x4a, 0x28,
            ],
        ),
        (0xc9, &[0x31, 0xd2, 0xeb, 0xa7], &[0x31, 0xd2, 0xeb, 0xaa]),
    ],
};

fn rewrite(base: usize, info: &coroq_image::Image, with: &Rewrite) -> bool {
    let done = check_title_code(base, info, with.rva, with.len, with.blake3).and_then(|()| {
        let parts = with.parts.map(|(at, old, new)| (base + with.rva + at, old, new));
        unsafe { coroq_loader::patch_all(&parts) }.map_err(|e| e.to_string())
    });
    if let Err(e) = &done {
        tracing::warn!("title_opt: {} kept as the title wrote it: {e}", with.what);
    }
    done.is_ok()
}

pub(super) fn install(base: usize, info: &coroq_image::Image) {
    if rewrite(base, info, &MARK_BIT) {
        tracing::info!("title_opt: a streaming bit already set is read and left alone (COROQ_READ_BIT_FIRST=1)");
    }
    if rewrite(base, info, &UPDATE_LOOP) {
        tracing::info!("title_opt: the update loop fetches its next records ahead (COROQ_READ_BIT_FIRST=1)");
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_image::TitleImage;
    use super::*;
    use iced_x86::{Decoder, DecoderOptions, Instruction, Mnemonic, OpKind};

    const TESTED_BLAKE3: &str = "2ea18b165e1d1921a34b7fd931c0680dc414112391c9bd02697800708082ed39";
    const ENTRY: [u8; 44] = [
        0x81, 0xe2, 0xff, 0xff, 0xff, 0x0f, 0x81, 0xfa, 0xff, 0xff, 0xff, 0x0f, 0x74, 0x3c, 0x89,
        0xd0, 0x48, 0x69, 0xc0, 0xcd, 0x49, 0x49, 0x10, 0x49, 0x89, 0xc0, 0x48, 0xc1, 0xe8, 0x2a,
        0x49, 0xc1, 0xe8, 0x25, 0x45, 0x69, 0xc8, 0xf7, 0x01, 0x00, 0x00, 0x44, 0x29, 0xca,
    ];
    const LOOP_BEFORE: [u8; 0x63] = [
        0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0xb8, 0x01,
        0x00, 0x00, 0x00, 0x8b, 0x3d, 0xdc, 0x3a, 0x8c, 0x02, 0x48, 0x8b, 0x1d, 0xa9, 0x37, 0x8c,
        0x02, 0xf0, 0x0f, 0xc1, 0x01, 0x3b, 0x41, 0x04, 0x0f, 0x83, 0x8f, 0x00, 0x00, 0x00, 0x48,
        0x89, 0xce, 0x4c, 0x8d, 0x35, 0xfa, 0xe8, 0x18, 0xfb, 0x4c, 0x8d, 0x3d, 0x03, 0x45, 0x1a,
        0xfb, 0x4c, 0x8d, 0x25, 0x8c, 0x00, 0x00, 0x00, 0xeb, 0x1d, 0x66, 0x2e, 0x0f, 0x1f, 0x84,
        0x00, 0x00, 0x00, 0x00, 0x00, 0xe8, 0xdb, 0xe8, 0x18, 0xfb, 0xb8, 0x01, 0x00, 0x00, 0x00,
        0xf0, 0x0f, 0xc1, 0x06, 0x3b, 0x46, 0x04, 0x73, 0x58,
    ];
    const LOOP_AFTER: [u8; 0x4e] = [
        0x41, 0x89, 0xf8, 0x4c, 0x8b, 0x48, 0x10, 0x48, 0x8b, 0x01, 0x49, 0xc1, 0xe9, 0x08, 0x48,
        0x8b, 0x40, 0x10, 0x4c, 0x39, 0xf0, 0x74, 0xbe, 0x4c, 0x39, 0xf8, 0x74, 0x19, 0x4c, 0x39,
        0xe0, 0x75, 0x1b, 0xe8, 0x2f, 0x00, 0x00, 0x00, 0xeb, 0xb2, 0x66, 0x66, 0x66, 0x66, 0x2e,
        0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe8, 0x8b, 0x44, 0x1a, 0xfb, 0xeb, 0x9e,
        0xff, 0xd0, 0xeb, 0x9a, 0x48, 0x83, 0xc4, 0x28, 0x5b, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5e,
        0x41, 0x5f, 0xc3,
    ];

    fn as_the_title_wrote_it(of: &Rewrite) -> Vec<u8> {
        let [(_, first, _), (_, second, _)] = of.parts;
        if of.rva == MARK_BIT.rva {
            return [&ENTRY, second].concat();
        }
        [&LOOP_BEFORE, first, &LOOP_AFTER, second].concat()
    }

    fn rewritten(of: &Rewrite) -> Vec<u8> {
        let mut code = as_the_title_wrote_it(of);
        for (at, old, new) in of.parts {
            assert_eq!(&code[at..at + old.len()], old);
            code[at..at + new.len()].copy_from_slice(new);
        }
        code
    }

    fn hash(code: &[u8]) -> String {
        blake3::hash(code).to_hex().to_string()
    }

    fn decode(of: &Rewrite, code: &[u8]) -> Vec<Instruction> {
        let mut decoder = Decoder::with_ip(64, code, of.rva as u64, DecoderOptions::NONE);
        let mut all = Vec::new();
        while decoder.can_decode() {
            let next = decoder.decode();
            assert!(!next.is_invalid(), "invalid code at {:#x}", next.ip());
            all.push(next);
        }
        all
    }

    fn target(code: &[Instruction], branch: &Instruction) -> Instruction {
        *code.iter().find(|i| i.ip() == branch.near_branch_target()).expect("a branch to an instruction")
    }

    #[test]
    fn the_bytes_compared_are_the_ones_recorded() {
        for of in [&MARK_BIT, &UPDATE_LOOP] {
            let code = as_the_title_wrote_it(of);
            assert_eq!((code.len(), hash(&code).as_str()), (of.len, of.blake3), "{}", of.what);
        }
        assert_eq!(hash(&rewritten(&MARK_BIT)), TESTED_BLAKE3);
    }

    #[test]
    fn the_bit_is_written_only_after_a_test_found_it_clear() {
        let (old, new) = (decode(&MARK_BIT, &as_the_title_wrote_it(&MARK_BIT)), decode(&MARK_BIT, &rewritten(&MARK_BIT)));
        for code in [&old, &new] {
            let whole = target(code, code.iter().find(|i| i.mnemonic() == Mnemonic::Je).unwrap());
            assert_eq!((whole.mnemonic(), whole.memory_displacement64()), (Mnemonic::Mov, 0x7678));
            assert_eq!(code.iter().filter(|i| i.mnemonic() == Mnemonic::Ret).count(), 2);
        }
        let test = new.iter().position(|i| i.mnemonic() == Mnemonic::Test && i.op0_kind() == OpKind::Memory).unwrap();
        assert_eq!(new[test + 1].mnemonic(), Mnemonic::Jne);
        assert!(new[test + 2].has_lock_prefix() && new[test + 2].mnemonic() == Mnemonic::Or);
        assert_eq!(target(&new, &new[test + 1]).mnemonic(), Mnemonic::Ret);
    }

    #[test]
    fn the_update_loop_keeps_both_ways_into_its_record() {
        let (old, new) = (decode(&UPDATE_LOOP, &as_the_title_wrote_it(&UPDATE_LOOP)), decode(&UPDATE_LOOP, &rewritten(&UPDATE_LOOP)));
        let record = UPDATE_LOOP.rva as u64 + 0x63..UPDATE_LOOP.rva as u64 + 0x63 + 24;
        let absent = UPDATE_LOOP.rva as u64 + 0xc9;
        let outside = |code: &[Instruction]| {
            code.iter().filter(|i| !record.contains(&i.ip())).map(|i| (i.ip(), i.len())).collect::<Vec<_>>()
        };
        assert_eq!(outside(&old), outside(&new));
        for code in [&old, &new] {
            let into: Vec<_> = code
                .iter()
                .filter(|i| record.contains(&i.near_branch_target()) && i.near_branch_target() != record.start)
                .collect();
            assert_eq!(into.len(), 1);
            assert_eq!(into[0].ip(), absent + 2);
            let back = target(code, into[0]);
            assert_eq!((back.mnemonic(), back.memory_displacement64()), (Mnemonic::Mov, 0x28));
            assert!(code.iter().any(|i| i.mnemonic() == Mnemonic::Je && i.near_branch_target() == absent));
        }
        assert!(new.iter().any(|i| i.mnemonic() == Mnemonic::Prefetcht0 && i.memory_displacement64() == 0x40));
    }

    const SLOTS: usize = 503;
    const SLOT: usize = 0xa0;
    const WHOLE: u32 = 0x0fff_ffff;

    struct Marker {
        image: TitleImage,
        bits: TitleImage,
        state: Vec<u64>,
    }

    impl Marker {
        fn new(code: &[u8]) -> Marker {
            let image = TitleImage::with_code(&[(MARK_BIT.rva, code)]);
            let bits = TitleImage::plain(0x10_5000);
            let mut state = vec![0u64; (SLOTS * SLOT + 0x60) / 8];
            for slot in 0..SLOTS {
                state[(slot * SLOT + 0x58) / 8] = bits.base() as u64;
            }
            Marker { image, bits, state }
        }

        fn mark(&self, index: u32) {
            let mark: unsafe extern "win64" fn(*const u64, u32) =
                unsafe { std::mem::transmute(self.image.base() + MARK_BIT.rva) };
            unsafe { mark(self.state.as_ptr(), index) };
        }
    }

    const EDGES: [u32; 12] =
        [0, 1, 31, 32, 502, 503, 503 * 32, 0x00ab_cdef, WHOLE - 1, WHOLE, u32::MAX, 0x1234_5678];

    #[test]
    fn the_same_bits_end_up_set() {
        let (old, new) = (Marker::new(&as_the_title_wrote_it(&MARK_BIT)), Marker::new(&rewritten(&MARK_BIT)));
        for (n, index) in EDGES.into_iter().chain((0..4000).map(|i: u32| i.wrapping_mul(65_537))).enumerate() {
            old.mark(index);
            new.mark(index);
            if n % 97 == 0 || n < EDGES.len() {
                assert!(old.bits.bytes() == new.bits.bytes(), "after {index:#x}");
            }
            new.mark(index);
        }
        assert!(old.bits.bytes() == new.bits.bytes());
        assert!(old.bits.bytes().iter().any(|&b| b != 0));
    }

    #[test]
    fn a_bit_already_set_is_never_written() {
        let new = Marker::new(&rewritten(&MARK_BIT));
        new.bits.fill(0xff);
        new.bits.make_read_only();
        for index in EDGES.into_iter().filter(|&i| i & WHOLE != WHOLE) {
            new.mark(index);
        }
    }

    #[test]
    fn many_threads_leave_every_bit_set() {
        let new = Marker::new(&rewritten(&MARK_BIT));
        let marks = (new.image.base() + MARK_BIT.rva, new.state.as_ptr() as usize);
        std::thread::scope(|scope| {
            for thread in 0..8u32 {
                scope.spawn(move || {
                    let mark: unsafe extern "win64" fn(usize, u32) = unsafe { std::mem::transmute(marks.0) };
                    for index in (0..503 * 64).filter(|i| i % 4 == thread % 4) {
                        unsafe { mark(marks.1, index) };
                    }
                });
            }
        });
        let set: u32 = new.bits.bytes().iter().map(|b| b.count_ones()).sum();
        assert_eq!(set, 64);
    }

    #[test]
    fn both_go_in_once_and_one_other_byte_keeps_them_out() {
        let codes = [&MARK_BIT, &UPDATE_LOOP].map(|of| (of.rva, as_the_title_wrote_it(of)));
        let parts = [(codes[0].0, codes[0].1.as_slice()), (codes[1].0, codes[1].1.as_slice())];
        let image = TitleImage::with_code(&parts);
        for of in [&MARK_BIT, &UPDATE_LOOP] {
            assert!(rewrite(image.base(), image.info(), of));
            assert_eq!(image.code(of.rva, of.len), rewritten(of));
            assert!(!rewrite(image.base(), image.info(), of));
            assert_eq!(image.code(of.rva, of.len), rewritten(of));
        }
        for of in [&MARK_BIT, &UPDATE_LOOP] {
            let mut other = as_the_title_wrote_it(of);
            other[of.len / 2] ^= 1;
            let image = TitleImage::with_code(&[(of.rva, &other)]);
            assert!(!rewrite(image.base(), image.info(), of));
            assert_eq!(image.code(of.rva, of.len), other);
        }
    }
}
