use coroq_loader::DetourError;

const STEP: usize = 0x50E_B9C6 - 0x50E_B7FB;
const EXIT: usize = 0x50E_B910 - 0x50E_B7FB;
const LEN: usize = STEP + 18;

const ORIGINAL: [u8; 72] = [
    0x41, 0x89, 0xc3, 0xc1, 0xe8, 0x07, 0x41, 0x80, 0xe3, 0x7f, 0xc4, 0xc1, 0x79, 0x6e, 0xc3, 0xc4,
    0xe2, 0x79, 0x78, 0xc0, 0x44, 0x21, 0xd0, 0x48, 0x8d, 0x1c, 0xc0, 0x48, 0xc1, 0xe3, 0x04, 0xc5,
    0xf9, 0x74, 0x0c, 0x1a, 0xc5, 0x79, 0xd7, 0xd9, 0x45, 0x85, 0xdb, 0x0f, 0x84, 0xa5, 0x01, 0x00,
    0x00, 0x48, 0x01, 0xd3, 0x45, 0x0f, 0xb7, 0xf3, 0xf3, 0x45, 0x0f, 0xbc, 0xde, 0x42, 0x39, 0x4c,
    0xdb, 0x10, 0x0f, 0x85, 0x83, 0x01, 0x00, 0x00,
];
const ORIGINAL_STEP: [u8; 18] = [
    0xc4, 0xc2, 0x08, 0xf3, 0xce, 0x0f, 0x85, 0x62, 0xfe, 0xff, 0xff, 0xff, 0xc0, 0xe9, 0x37, 0xfe,
    0xff, 0xff,
];
const EPILOGUE: [u8; 17] = [
    0x48, 0x83, 0xc4, 0x28, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f,
    0xc3,
];

#[rustfmt::skip]
const PROBE: [u8; ORIGINAL.len()] = [
    0x45, 0x8d, 0x6a, 0x01,
    0x89, 0xc3, 0x83, 0xe3, 0x7f,
    0xc5, 0xf9, 0x6e, 0xc3,
    0xc4, 0xe2, 0x79, 0x78, 0xc0,
    0xc1, 0xe8, 0x07,
    0xe9, 0xb3, 0x01, 0x00, 0x00,
    0x44, 0x21, 0xd0,
    0x48, 0x69, 0xd8, 0x90, 0x00, 0x00, 0x00,
    0x48, 0x01, 0xd3,
    0xc5, 0xf9, 0x74, 0x0b,
    0xc5, 0x79, 0xd7, 0xf1,
    0xf3, 0x45, 0x0f, 0xbc, 0xde,
    0x0f, 0x82, 0x91, 0x01, 0x00, 0x00,
    0x42, 0x39, 0x4c, 0xdb, 0x10,
    0x74, 0x07,
    0xc4, 0xc2, 0x08, 0xf3, 0xce,
    0xeb, 0xe7,
];

#[rustfmt::skip]
const NEXT: [u8; ORIGINAL_STEP.len()] = [
    0xff, 0xc0,
    0x41, 0xff, 0xcd,
    0x0f, 0x88, 0x3f, 0xff, 0xff, 0xff,
    0xe9, 0x3f, 0xfe, 0xff, 0xff,
    0x90, 0x90,
];

pub unsafe fn install(at: usize) -> Result<(), DetourError> {
    let old = unsafe { (at as *const [u8; LEN]).read() };
    if old[..ORIGINAL.len()] != ORIGINAL
        || old[STEP..] != ORIGINAL_STEP
        || old[EXIT..EXIT + EPILOGUE.len()] != EPILOGUE
    {
        return Err(DetourError::OtherCode(at));
    }
    let mut new = old;
    new[..PROBE.len()].copy_from_slice(&PROBE);
    new[STEP..].copy_from_slice(&NEXT);
    unsafe { coroq_loader::patch(at, &old, &new) }
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc,
        VirtualFree, VirtualProtect,
    };

    fn fixture() -> [u8; LEN] {
        let mut bytes = [0xcc; LEN];
        bytes[..ORIGINAL.len()].copy_from_slice(&ORIGINAL);
        bytes[STEP..].copy_from_slice(&ORIGINAL_STEP);
        bytes[EXIT..EXIT + EPILOGUE.len()].copy_from_slice(&EPILOGUE);
        bytes
    }

    #[test]
    fn rejects_either_changed_block_or_a_changed_exit_before_writing() {
        for offset in [0, EXIT, LEN - 1] {
            let mut bytes = fixture();
            bytes[offset] ^= 1;
            let before = bytes;
            let result = unsafe { install(bytes.as_mut_ptr() as usize) };
            assert!(matches!(result, Err(DetourError::OtherCode(_))));
            assert_eq!(bytes, before);
        }
    }

    #[test]
    fn native_probe_checks_collisions_wraps_and_terminates_on_a_full_miss() {
        if !is_x86_feature_detected!("avx2") || !is_x86_feature_detected!("bmi1") {
            return;
        }
        let mut code = fixture();
        let hit = [0xc1, 0xe0, 4, 0x44, 0x09, 0xd8, 0xc3];
        code[PROBE.len()..PROBE.len() + hit.len()].copy_from_slice(&hit);
        unsafe {
            let page = VirtualAlloc(
                std::ptr::null(),
                LEN,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            );
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), LEN);
            let mut old = 0;
            assert_ne!(VirtualProtect(page, LEN, PAGE_EXECUTE_READ, &mut old), 0);
            install(page as usize).unwrap();
            let miss = [0x83, 0xc8, 0xff, 0xc3];
            coroq_loader::patch(page as usize + EXIT, &EPILOGUE[..miss.len()], &miss).unwrap();
            let probe = |groups: &[[u8; 144]], hash: u32, key: u32| {
                let mut result = hash;
                std::arch::asm!(
                    "push rbx", "call r8", "pop rbx",
                    in("r8") page, in("rdx") groups.as_ptr(), in("ecx") key,
                    in("r10d") (groups.len() as u32).wrapping_sub(1),
                    inout("eax") result, out("r11") _, out("r13") _, out("r14") _,
                    out("xmm0") _, out("xmm1") _,
                );
                result
            };
            let mut groups = [[0x80; 144]; 4];
            let key = 0x1234_5678u32;
            let hash = (3 << 7) | 42;
            assert_eq!(probe(&[], hash, key), u32::MAX);
            assert_eq!(probe(&groups, hash, key), u32::MAX);
            groups[0][0] = 42;
            groups[0][16..20].copy_from_slice(&key.to_le_bytes());
            assert_eq!(probe(&groups[..1], hash, key), 0);
            assert_eq!(probe(&groups[..1], hash, key ^ (1 << 22)), u32::MAX);
            groups[0].fill(0x80);
            groups[3][0] = 42;
            groups[3][15] = 42;
            groups[3][136..140].copy_from_slice(&key.to_le_bytes());
            assert_eq!(probe(&groups, hash, key), 63);
            for group in &mut groups {
                group[..16].fill(42);
            }
            groups[3][136..140].fill(0);
            assert_eq!(probe(&groups, hash, key), u32::MAX);
            groups[2][16..20].copy_from_slice(&key.to_le_bytes());
            assert_eq!(probe(&groups, hash, key), 32);
            assert_ne!(VirtualFree(page, 0, MEM_RELEASE), 0);
        }
    }
}
