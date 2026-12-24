const FEATURE_NAMES: [&str; 14] = [
    "AVX2",
    "FMA",
    "BMI1",
    "BMI2",
    "F16C",
    "LZCNT",
    "MOVBE",
    "POPCNT",
    "SSE3",
    "SSSE3",
    "SSE4.1",
    "SSE4.2",
    "CMPXCHG16B",
    "LAHF/SAHF",
];
const FEATURE_COUNT: usize = FEATURE_NAMES.len();
const REQUIRED: u32 = (1 << FEATURE_COUNT) - 1;
const NAME_STRIDE: usize = 12;

const fn name_table() -> [u8; NAME_STRIDE * FEATURE_COUNT] {
    let mut table = [0u8; NAME_STRIDE * FEATURE_COUNT];
    let mut i = 0;
    while i < FEATURE_NAMES.len() {
        let name = FEATURE_NAMES[i].as_bytes();
        assert!(name.len() < NAME_STRIDE);
        let mut j = 0;
        while j < name.len() {
            table[i * NAME_STRIDE + j] = name[j];
            j += 1;
        }
        i += 1;
    }
    table
}

static NAME_TABLE: [u8; NAME_STRIDE * FEATURE_COUNT] = name_table();

static HEADER: [u8; 162] = *b"This processor lacks instructions that Indica needs (x86-64-v3, with AVX enabled in Windows). Run Indica on a PC whose processor has them.\r\nMissing or disabled: \0";
static FOOTER: [u8; 4] = *b".\r\n\0";
static TITLE: [u8; 33] = *b"Indica - Processor not supported\0";
static NO_MESSAGEBOX: [u8; 20] = *b"COROQ_NO_MESSAGEBOX\0";
static FROM_LAUNCHER: [u8; 15] = *b"COROQ_LAUNCHER\0";

const _: () = assert!(HEADER.len() + (NAME_STRIDE + 2) * FEATURE_COUNT + FOOTER.len() <= 1024);

core::arch::global_asm!(
    ".text",
    ".p2align 4",
    ".globl cq_cpu_guard_probe",
    "cq_cpu_guard_probe:",
    ".seh_proc cq_cpu_guard_probe",
    "push rbx",
    ".seh_pushreg rbx",
    ".seh_endprologue",
    "mov r8, rcx",
    "xor eax, eax",
    "mov dword ptr [r8], eax",
    "mov dword ptr [r8 + 4], eax",
    "mov dword ptr [r8 + 8], eax",
    "xor r11d, r11d",
    "cpuid",
    "mov r9d, eax",
    "test eax, eax",
    "jz .Lcq_cpu_guard_ext",
    "mov eax, 1",
    "xor ecx, ecx",
    "cpuid",
    "mov dword ptr [r8], ecx",
    "bt ecx, 27",
    "jnc .Lcq_cpu_guard_leaf7",
    "xor ecx, ecx",
    "xgetbv",
    "mov r11d, eax",
    ".Lcq_cpu_guard_leaf7:",
    "cmp r9d, 7",
    "jb .Lcq_cpu_guard_ext",
    "mov eax, 7",
    "xor ecx, ecx",
    "cpuid",
    "mov dword ptr [r8 + 4], ebx",
    ".Lcq_cpu_guard_ext:",
    "mov eax, 0x80000000",
    "xor ecx, ecx",
    "cpuid",
    "cmp eax, 0x80000001",
    "jb .Lcq_cpu_guard_probe_done",
    "mov eax, 0x80000001",
    "xor ecx, ecx",
    "cpuid",
    "mov dword ptr [r8 + 8], ecx",
    ".Lcq_cpu_guard_probe_done:",
    "mov eax, r11d",
    "pop rbx",
    "ret",
    ".seh_endproc",
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_have_from",
    "cq_cpu_guard_have_from:",
    "xor eax, eax",
    "bt dword ptr [rcx + 8], 0",
    "adc eax, eax",
    "bt dword ptr [rcx], 13",
    "adc eax, eax",
    "bt dword ptr [rcx], 20",
    "adc eax, eax",
    "bt dword ptr [rcx], 19",
    "adc eax, eax",
    "bt dword ptr [rcx], 9",
    "adc eax, eax",
    "bt dword ptr [rcx], 0",
    "adc eax, eax",
    "bt dword ptr [rcx], 23",
    "adc eax, eax",
    "bt dword ptr [rcx], 22",
    "adc eax, eax",
    "bt dword ptr [rcx + 8], 5",
    "adc eax, eax",
    "bt dword ptr [rcx], 29",
    "adc eax, eax",
    "bt dword ptr [rcx + 4], 8",
    "adc eax, eax",
    "bt dword ptr [rcx + 4], 3",
    "adc eax, eax",
    "bt dword ptr [rcx], 12",
    "adc eax, eax",
    "bt dword ptr [rcx + 4], 5",
    "adc eax, eax",
    "mov r9d, dword ptr [rcx]",
    "and r9d, 0x18000000",
    "cmp r9d, 0x18000000",
    "jne .Lcq_cpu_guard_no_avx",
    "and edx, 6",
    "cmp edx, 6",
    "je .Lcq_cpu_guard_have_done",
    ".Lcq_cpu_guard_no_avx:",
    "and eax, ~0x13",
    ".Lcq_cpu_guard_have_done:",
    "ret",
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_cat",
    "cq_cpu_guard_cat:",
    "mov rax, rcx",
    ".Lcq_cpu_guard_cat_loop:",
    "movzx r8d, byte ptr [rdx]",
    "mov byte ptr [rax], r8b",
    "test r8d, r8d",
    "jz .Lcq_cpu_guard_cat_done",
    "inc rdx",
    "inc rax",
    "jmp .Lcq_cpu_guard_cat_loop",
    ".Lcq_cpu_guard_cat_done:",
    "ret",
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_names",
    "cq_cpu_guard_names:",
    "mov rax, rcx",
    "mov r9, rdx",
    "mov r10, r8",
    ".Lcq_cpu_guard_names_loop:",
    "test r9, r9",
    "jz .Lcq_cpu_guard_names_done",
    "shr r9, 1",
    "jnc .Lcq_cpu_guard_names_next",
    "mov rdx, r10",
    ".Lcq_cpu_guard_names_copy:",
    "movzx r11d, byte ptr [rdx]",
    "test r11d, r11d",
    "jz .Lcq_cpu_guard_names_sep",
    "mov byte ptr [rax], r11b",
    "inc rdx",
    "inc rax",
    "jmp .Lcq_cpu_guard_names_copy",
    ".Lcq_cpu_guard_names_sep:",
    "test r9, r9",
    "jz .Lcq_cpu_guard_names_done",
    "mov word ptr [rax], 0x202C",
    "add rax, 2",
    ".Lcq_cpu_guard_names_next:",
    "add r10, {stride}",
    "jmp .Lcq_cpu_guard_names_loop",
    ".Lcq_cpu_guard_names_done:",
    "mov byte ptr [rax], 0",
    "ret",
    stride = const NAME_STRIDE,
);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> isize;
    fn WriteFile(file: isize, buf: *const u8, len: u32, written: *mut u32, overlapped: *mut u8) -> i32;
    fn GetEnvironmentVariableA(name: *const u8, buf: *mut u8, len: u32) -> u32;
    fn ExitProcess(code: u32) -> !;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxA(owner: isize, text: *const u8, caption: *const u8, kind: u32) -> i32;
}

core::arch::global_asm!(
    ".text",
    ".p2align 4",
    ".globl cq_cpu_guard_entry",
    "cq_cpu_guard_entry:",
    ".seh_proc cq_cpu_guard_entry",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "sub rsp, 0x460",
    ".seh_stackalloc 0x460",
    ".seh_endprologue",
    "lea rcx, [rsp + 48]",
    "call cq_cpu_guard_probe",
    "mov rdx, rax",
    "lea rcx, [rsp + 48]",
    "call cq_cpu_guard_have_from",
    "not rax",
    "mov r9, {required}",
    "and rax, r9",
    "jz .Lcq_cpu_guard_entry_ok",
    "mov rbx, rax",
    "lea rcx, [rsp + 96]",
    "lea rdx, [rip + {header}]",
    "call cq_cpu_guard_cat",
    "mov rcx, rax",
    "mov rdx, rbx",
    "lea r8, [rip + {names}]",
    "call cq_cpu_guard_names",
    "mov rcx, rax",
    "lea rdx, [rip + {footer}]",
    "call cq_cpu_guard_cat",
    "lea rsi, [rsp + 96]",
    "sub rax, rsi",
    "mov edi, eax",
    "mov ecx, 0xFFFFFFF4",
    "call {get_std_handle}",
    "test rax, rax",
    "jz .Lcq_cpu_guard_entry_box",
    "cmp rax, -1",
    "je .Lcq_cpu_guard_entry_box",
    "mov rcx, rax",
    "mov rdx, rsi",
    "mov r8d, edi",
    "lea r9, [rsp + 40]",
    "mov qword ptr [rsp + 32], 0",
    "call {write_file}",
    ".Lcq_cpu_guard_entry_box:",
    "lea rcx, [rip + {no_box}]",
    "xor edx, edx",
    "xor r8d, r8d",
    "call {get_env}",
    "test eax, eax",
    "jnz .Lcq_cpu_guard_entry_exit",
    "lea rcx, [rip + {from_launcher}]",
    "xor edx, edx",
    "xor r8d, r8d",
    "call {get_env}",
    "test eax, eax",
    "jnz .Lcq_cpu_guard_entry_exit",
    "xor ecx, ecx",
    "mov rdx, rsi",
    "lea r8, [rip + {title}]",
    "mov r9d, 0x10",
    "call {message_box}",
    ".Lcq_cpu_guard_entry_exit:",
    "mov ecx, {exit_code}",
    "call {exit_process}",
    "int3",
    ".Lcq_cpu_guard_entry_ok:",
    "xor eax, eax",
    "add rsp, 0x460",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "ret",
    ".seh_endproc",
    required = const REQUIRED,
    exit_code = const 0x4E4F_4350_u32,
    header = sym HEADER,
    footer = sym FOOTER,
    names = sym NAME_TABLE,
    no_box = sym NO_MESSAGEBOX,
    from_launcher = sym FROM_LAUNCHER,
    title = sym TITLE,
    get_std_handle = sym GetStdHandle,
    write_file = sym WriteFile,
    get_env = sym GetEnvironmentVariableA,
    message_box = sym MessageBoxA,
    exit_process = sym ExitProcess,
);

unsafe extern "C" {
    fn cq_cpu_guard_entry() -> i32;
}

#[used]
#[unsafe(link_section = ".CRT$XIAA")]
static CPU_GUARD: unsafe extern "C" fn() -> i32 = cq_cpu_guard_entry;

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "win64" {
        fn cq_cpu_guard_probe(regs: *mut u32) -> u32;
        fn cq_cpu_guard_have_from(regs: *const u32, xcr0: u32) -> u32;
        fn cq_cpu_guard_names(dst: *mut u8, missing: u64, table: *const u8) -> *mut u8;
    }

    fn missing(regs: [u32; 3], xcr0: u32) -> String {
        let have = unsafe { cq_cpu_guard_have_from(regs.as_ptr(), xcr0) };
        let mut buf = [0; 1024];
        unsafe { cq_cpu_guard_names(buf.as_mut_ptr(), u64::from(REQUIRED & !have), NAME_TABLE.as_ptr()) };
        std::ffi::CStr::from_bytes_until_nul(&buf)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn v3_reports_each_missing_feature_and_checks_os_state() {
        let all = [u32::MAX; 3];
        assert_eq!(missing(all, 6), "");
        assert_eq!(missing([0; 3], 0), FEATURE_NAMES.join(", "));
        let bits = [
            (1, 5),
            (0, 12),
            (1, 3),
            (1, 8),
            (0, 29),
            (2, 5),
            (0, 22),
            (0, 23),
            (0, 0),
            (0, 9),
            (0, 19),
            (0, 20),
            (0, 13),
            (2, 0),
        ];
        for (i, (word, bit)) in bits.into_iter().enumerate() {
            let mut regs = all;
            regs[word] &= !(1 << bit);
            assert_eq!(missing(regs, 6), FEATURE_NAMES[i]);
        }
        for state in [0, 2, 4] {
            assert_eq!(missing(all, state), "AVX2, FMA, F16C");
        }
        for bit in [27, 28] {
            let mut regs = all;
            regs[0] &= !(1 << bit);
            assert_eq!(missing(regs, 6), "AVX2, FMA, F16C");
        }
    }

    #[test]
    fn raw_probe_matches_this_host() {
        use core::arch::x86_64::{__cpuid, __cpuid_count, _xgetbv};
        let mut regs = [0; 3];
        let state = unsafe { cq_cpu_guard_probe(regs.as_mut_ptr()) };
        assert_eq!(
            regs,
            [__cpuid(1).ecx, __cpuid_count(7, 0).ebx, __cpuid(0x8000_0001).ecx]
        );
        assert_eq!(state, unsafe { _xgetbv(0) } as u32);
        assert_eq!(missing(regs, state), "");
    }
}
