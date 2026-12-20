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

const EXTRA: [(bool, &str, u8, u8); 28] = [
    (cfg!(target_feature = "avx512f"), "AVX512F", 1, 16),
    (cfg!(target_feature = "avx512dq"), "AVX512DQ", 1, 17),
    (cfg!(target_feature = "avx512ifma"), "AVX512IFMA", 1, 21),
    (cfg!(target_feature = "avx512cd"), "AVX512CD", 1, 28),
    (cfg!(target_feature = "avx512bw"), "AVX512BW", 1, 30),
    (cfg!(target_feature = "avx512vl"), "AVX512VL", 1, 31),
    (cfg!(target_feature = "avx512vbmi"), "AVX512VBMI", 3, 1),
    (cfg!(target_feature = "avx512vbmi2"), "AVX512VBMI2", 3, 6),
    (cfg!(target_feature = "avx512vnni"), "AVX512VNNI", 3, 11),
    (cfg!(target_feature = "avx512bitalg"), "AVX512BITALG", 3, 12),
    (cfg!(target_feature = "avx512vpopcntdq"), "AVX512VPOPCNTDQ", 3, 14),
    (cfg!(target_feature = "avx512vp2intersect"), "AVX512VP2INTERSECT", 4, 8),
    (cfg!(target_feature = "avx512bf16"), "AVX512BF16", 5, 5),
    (cfg!(target_feature = "avxvnni"), "AVX-VNNI", 5, 4),
    (cfg!(target_feature = "gfni"), "GFNI", 3, 8),
    (cfg!(target_feature = "vaes"), "VAES", 3, 9),
    (cfg!(target_feature = "vpclmulqdq"), "VPCLMULQDQ", 3, 10),
    (cfg!(target_feature = "aes"), "AES", 0, 25),
    (cfg!(target_feature = "pclmulqdq"), "PCLMULQDQ", 0, 1),
    (cfg!(target_feature = "rdrand"), "RDRAND", 0, 30),
    (cfg!(target_feature = "rdseed"), "RDSEED", 1, 18),
    (cfg!(target_feature = "adx"), "ADX", 1, 19),
    (cfg!(target_feature = "sha"), "SHA", 1, 29),
    (cfg!(target_feature = "sse4a"), "SSE4A", 2, 6),
    (cfg!(target_feature = "xsaveopt"), "XSAVEOPT", 6, 0),
    (cfg!(target_feature = "xsavec"), "XSAVEC", 6, 1),
    (cfg!(target_feature = "xsaves"), "XSAVES", 6, 3),
    (cfg!(target_feature = "avx512f"), "Windows AVX-512 state", 7, 0),
];
const EXTRA_COUNT: usize = EXTRA.len();
const EXTRA_STRIDE: usize = 24;

const fn extra_required() -> u64 {
    let mut mask = 0u64;
    let mut i = 0;
    while i < EXTRA_COUNT {
        if EXTRA[i].0 {
            mask |= 1 << i;
        }
        i += 1;
    }
    mask
}

const EXTRA_REQUIRED: u64 = extra_required();

const fn extra_bits() -> [u8; 2 * EXTRA_COUNT] {
    let mut bits = [0u8; 2 * EXTRA_COUNT];
    let mut i = 0;
    while i < EXTRA_COUNT {
        assert!(EXTRA[i].2 < 8 && EXTRA[i].3 < 32);
        bits[2 * i] = EXTRA[i].2;
        bits[2 * i + 1] = EXTRA[i].3;
        i += 1;
    }
    bits
}

const fn extra_names() -> [u8; EXTRA_STRIDE * EXTRA_COUNT] {
    let mut table = [0u8; EXTRA_STRIDE * EXTRA_COUNT];
    let mut i = 0;
    while i < EXTRA_COUNT {
        let name = EXTRA[i].1.as_bytes();
        assert!(name.len() < EXTRA_STRIDE);
        let mut j = 0;
        while j < name.len() {
            table[i * EXTRA_STRIDE + j] = name[j];
            j += 1;
        }
        i += 1;
    }
    table
}

const fn extra_message_bytes() -> usize {
    let mut total = 0;
    let mut i = 0;
    while i < EXTRA_COUNT {
        total += EXTRA[i].1.len() + 2;
        i += 1;
    }
    total
}

static EXTRA_BITS: [u8; 2 * EXTRA_COUNT] = extra_bits();
static EXTRA_NAMES: [u8; EXTRA_STRIDE * EXTRA_COUNT] = extra_names();
static EXTRA_HEADER: [u8; 150] =
    *b"This engine build is made for AMD Zen 5 processors and uses instructions this processor lacks. Start coroq-engine.exe instead.\r\nMissing or disabled: \0";
static HEADER: [u8; 160] = *b"This processor lacks instructions that Coroq needs (x86-64-v3, with AVX enabled in Windows). Run Coroq on a PC whose processor has them.\r\nMissing or disabled: \0";
static FOOTER: [u8; 4] = *b".\r\n\0";
static TITLE: [u8; 32] = *b"Coroq - Processor not supported\0";
static NO_MESSAGEBOX: [u8; 20] = *b"COROQ_NO_MESSAGEBOX\0";
static FORMER_NO_MESSAGEBOX: [u8; 20] = *b"COROQ_NO_MESSAGEBOX\0";
static OLD_NO_MESSAGEBOX: [u8; 23] = *b"KELVAROQ_NO_MESSAGEBOX\0";
static FROM_LAUNCHER: [u8; 15] = *b"COROQ_LAUNCHER\0";

const _: () = assert!(HEADER.len() + (NAME_STRIDE + 2) * FEATURE_COUNT + FOOTER.len() <= 1024);
const _: () = assert!(EXTRA_HEADER.len() + extra_message_bytes() + FOOTER.len() <= 1024);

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
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_probe_extra",
    "cq_cpu_guard_probe_extra:",
    ".seh_proc cq_cpu_guard_probe_extra",
    "push rbx",
    ".seh_pushreg rbx",
    ".seh_endprologue",
    "mov r8, rcx",
    "xor eax, eax",
    "mov dword ptr [r8 + 12], eax",
    "mov dword ptr [r8 + 16], eax",
    "mov dword ptr [r8 + 20], eax",
    "mov dword ptr [r8 + 24], eax",
    "mov dword ptr [r8 + 28], eax",
    "xor ecx, ecx",
    "cpuid",
    "mov r9d, eax",
    "cmp r9d, 7",
    "jb .Lcq_cpu_guard_extra_state",
    "mov eax, 7",
    "xor ecx, ecx",
    "cpuid",
    "mov dword ptr [r8 + 12], ecx",
    "mov dword ptr [r8 + 16], edx",
    "test eax, eax",
    "jz .Lcq_cpu_guard_extra_save",
    "mov eax, 7",
    "mov ecx, 1",
    "cpuid",
    "mov dword ptr [r8 + 20], eax",
    ".Lcq_cpu_guard_extra_save:",
    "cmp r9d, 0xD",
    "jb .Lcq_cpu_guard_extra_state",
    "mov eax, 0xD",
    "mov ecx, 1",
    "cpuid",
    "mov dword ptr [r8 + 24], eax",
    ".Lcq_cpu_guard_extra_state:",
    "bt dword ptr [r8], 27",
    "jnc .Lcq_cpu_guard_extra_done",
    "xor ecx, ecx",
    "xgetbv",
    "and eax, 0xE6",
    "cmp eax, 0xE6",
    "jne .Lcq_cpu_guard_extra_done",
    "mov dword ptr [r8 + 28], 1",
    ".Lcq_cpu_guard_extra_done:",
    "pop rbx",
    "ret",
    ".seh_endproc",
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_have_table",
    "cq_cpu_guard_have_table:",
    "xor eax, eax",
    "mov r9, r8",
    ".Lcq_cpu_guard_table_loop:",
    "test r9, r9",
    "jz .Lcq_cpu_guard_table_done",
    "dec r9",
    "movzx r10d, byte ptr [rdx + r9 * 2]",
    "movzx r11d, byte ptr [rdx + r9 * 2 + 1]",
    "mov r10d, dword ptr [rcx + r10 * 4]",
    "bt r10d, r11d",
    "adc rax, rax",
    "jmp .Lcq_cpu_guard_table_loop",
    ".Lcq_cpu_guard_table_done:",
    "ret",
    "",
    ".p2align 4",
    ".globl cq_cpu_guard_names_wide",
    "cq_cpu_guard_names_wide:",
    "mov rax, rcx",
    "mov r9, rdx",
    "mov r10, r8",
    ".Lcq_cpu_guard_wide_loop:",
    "test r9, r9",
    "jz .Lcq_cpu_guard_wide_done",
    "shr r9, 1",
    "jnc .Lcq_cpu_guard_wide_next",
    "mov rdx, r10",
    ".Lcq_cpu_guard_wide_copy:",
    "movzx r11d, byte ptr [rdx]",
    "test r11d, r11d",
    "jz .Lcq_cpu_guard_wide_sep",
    "mov byte ptr [rax], r11b",
    "inc rdx",
    "inc rax",
    "jmp .Lcq_cpu_guard_wide_copy",
    ".Lcq_cpu_guard_wide_sep:",
    "test r9, r9",
    "jz .Lcq_cpu_guard_wide_done",
    "mov word ptr [rax], 0x202C",
    "add rax, 2",
    ".Lcq_cpu_guard_wide_next:",
    "add r10, {wide_stride}",
    "jmp .Lcq_cpu_guard_wide_loop",
    ".Lcq_cpu_guard_wide_done:",
    "mov byte ptr [rax], 0",
    "ret",
    stride = const NAME_STRIDE,
    wide_stride = const EXTRA_STRIDE,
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
    ".Lcq_cpu_guard_entry_report:",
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
    "lea rcx, [rip + {former_no_box}]",
    "xor edx, edx",
    "xor r8d, r8d",
    "call {get_env}",
    "test eax, eax",
    "jnz .Lcq_cpu_guard_entry_exit",
    "lea rcx, [rip + {old_no_box}]",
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
    "lea rcx, [rsp + 48]",
    "call cq_cpu_guard_probe_extra",
    "lea rcx, [rsp + 48]",
    "lea rdx, [rip + {extra_bits}]",
    "mov r8d, {extra_count}",
    "call cq_cpu_guard_have_table",
    "not rax",
    "movabs r9, {extra_required}",
    "and rax, r9",
    "jz .Lcq_cpu_guard_entry_done",
    "mov rbx, rax",
    "lea rcx, [rsp + 96]",
    "lea rdx, [rip + {extra_header}]",
    "call cq_cpu_guard_cat",
    "mov rcx, rax",
    "mov rdx, rbx",
    "lea r8, [rip + {extra_names}]",
    "call cq_cpu_guard_names_wide",
    "jmp .Lcq_cpu_guard_entry_report",
    ".Lcq_cpu_guard_entry_done:",
    "xor eax, eax",
    "add rsp, 0x460",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "ret",
    ".seh_endproc",
    required = const REQUIRED,
    extra_required = const EXTRA_REQUIRED,
    extra_count = const EXTRA_COUNT,
    exit_code = const 0x4E4F_4350_u32,
    header = sym HEADER,
    extra_header = sym EXTRA_HEADER,
    extra_bits = sym EXTRA_BITS,
    extra_names = sym EXTRA_NAMES,
    footer = sym FOOTER,
    names = sym NAME_TABLE,
    no_box = sym NO_MESSAGEBOX,
    former_no_box = sym FORMER_NO_MESSAGEBOX,
    old_no_box = sym OLD_NO_MESSAGEBOX,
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
        fn cq_cpu_guard_probe_extra(regs: *mut u32);
        fn cq_cpu_guard_have_table(regs: *const u32, table: *const u8, count: u64) -> u64;
        fn cq_cpu_guard_names_wide(dst: *mut u8, missing: u64, table: *const u8) -> *mut u8;
    }

    fn missing_extra(regs: [u32; 8], required: u64) -> String {
        let have = unsafe { cq_cpu_guard_have_table(regs.as_ptr(), EXTRA_BITS.as_ptr(), EXTRA_COUNT as u64) };
        let mut buf = [0; 1024];
        unsafe { cq_cpu_guard_names_wide(buf.as_mut_ptr(), required & !have, EXTRA_NAMES.as_ptr()) };
        std::ffi::CStr::from_bytes_until_nul(&buf)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn wider_builds_report_each_missing_instruction_set() {
        let every = (1u64 << EXTRA_COUNT) - 1;
        assert_eq!(missing_extra([u32::MAX; 8], every), "");
        let names: Vec<&str> = EXTRA.iter().map(|e| e.1).collect();
        assert_eq!(missing_extra([0; 8], every), names.join(", "));
        for (i, &(_, name, word, bit)) in EXTRA.iter().enumerate() {
            let mut regs = [u32::MAX; 8];
            regs[usize::from(word)] &= !(1 << bit);
            assert_eq!(missing_extra(regs, every), name, "entry {i}");
            assert_eq!(missing_extra(regs, every & !(1 << i)), "", "entry {i} not required");
        }
        let enabled: Vec<&str> = EXTRA.iter().filter(|e| e.0).map(|e| e.1).collect();
        assert_eq!(missing_extra([0; 8], EXTRA_REQUIRED), enabled.join(", "));
    }

    #[test]
    fn raw_extra_probe_matches_this_host() {
        use core::arch::x86_64::{__cpuid, __cpuid_count, _xgetbv};
        let mut regs = [0u32; 8];
        unsafe {
            cq_cpu_guard_probe(regs.as_mut_ptr());
            cq_cpu_guard_probe_extra(regs.as_mut_ptr());
        }
        let leaf7 = __cpuid_count(7, 0);
        let max = __cpuid(0).eax;
        let sub1 = if leaf7.eax >= 1 { __cpuid_count(7, 1).eax } else { 0 };
        let save = if max >= 0xD { __cpuid_count(0xD, 1).eax } else { 0 };
        let zmm = u32::from(__cpuid(1).ecx >> 27 & 1 == 1 && unsafe { _xgetbv(0) } & 0xE6 == 0xE6);
        assert_eq!(regs[3..], [leaf7.ecx, leaf7.edx, sub1, save, zmm]);
        assert_eq!(missing_extra(regs, EXTRA_REQUIRED), "");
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
