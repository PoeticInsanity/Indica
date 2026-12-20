use std::fmt::Write as _;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_POINTERS, EXCEPTION_RECORD};
use windows_sys::Win32::System::Memory::{MEM_IMAGE, MEMORY_BASIC_INFORMATION, VirtualQuery};
use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;

use super::{
    MAX_FRAMES,
    journal::SEH_LOG,
    unwind::{diagnostic_bytes, diagnostic_read, frames},
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> HANDLE;
    fn WriteFile(file: HANDLE, bytes: *const u8, len: u32, written: *mut u32, overlapped: *mut std::ffi::c_void)
    -> i32;
}
const STD_ERROR_HANDLE: u32 = -12_i32 as u32;

const STACK_WORDS: usize = 32;

static REPORTED: AtomicBool = AtomicBool::new(false);

pub(super) fn started() -> bool {
    REPORTED.load(Ordering::Acquire)
}

struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Line {
    const fn new() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
        }
    }

    fn finish(&mut self) -> &[u8] {
        self.bytes[self.len] = b'\n';
        &self.bytes[..=self.len]
    }
}

impl std::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.bytes.len() - 1 - self.len);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

fn write_all(handle: HANDLE, mut bytes: &[u8]) {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return;
    }
    while !bytes.is_empty() {
        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len().min(u32::MAX as usize) as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || written == 0 {
            return;
        }
        bytes = &bytes[(written as usize).min(bytes.len())..];
    }
}

fn image_base(address: usize) -> Option<usize> {
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let n = unsafe { VirtualQuery(address as *const _, &mut info, size_of_val(&info)) };
    (n != 0 && info.Type == MEM_IMAGE && !info.AllocationBase.is_null()).then_some(info.AllocationBase as usize)
}

fn image_name(base: usize, name: &mut [u16; 128]) -> Option<usize> {
    let word = |at: usize| diagnostic_bytes::<8>(at).map(usize::from_le_bytes);
    let peb: usize;
    unsafe {
        std::arch::asm!("mov {}, gs:[0x60]", out(reg) peb, options(nostack, readonly, preserves_flags));
    }
    let head = word(peb.wrapping_add(0x18))?.wrapping_add(0x10);
    let mut entry = word(head)?;
    for _ in 0..4096 {
        if entry == head {
            return None;
        }
        if word(entry.wrapping_add(0x30))? == base {
            let bytes = u16::from_le_bytes(diagnostic_bytes(entry.wrapping_add(0x58))?);
            let units = (usize::from(bytes) / 2).min(name.len());
            let buffer = word(entry.wrapping_add(0x60))?;
            let out = unsafe { std::slice::from_raw_parts_mut(name.as_mut_ptr().cast::<u8>(), units * 2) };
            return diagnostic_read(buffer, out).then_some(units);
        }
        entry = word(entry)?;
    }
    None
}

fn locate(out: &mut Line, address: usize) {
    let mut name = [0u16; 128];
    if let Some(base) = image_base(address)
        && let Some(units) = image_name(base, &mut name)
        && units > 0
    {
        for c in char::decode_utf16(name[..units].iter().copied()) {
            let _ = out.write_char(c.unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        let _ = write!(out, "+{:#x}", address.wrapping_sub(base));
    } else {
        let _ = write!(out, "{address:#x}");
    }
}

fn stack_word(rsp: usize, index: usize, low: usize, high: usize) -> Result<u64, &'static str> {
    let Some(at) = index
        .checked_mul(8)
        .and_then(|offset| rsp.checked_add(offset))
        .filter(|&at| at >= low && at.checked_add(8).is_some_and(|end| end <= high))
    else {
        return Err("off-stack");
    };
    diagnostic_bytes::<8>(at).map(u64::from_le_bytes).ok_or("unreadable")
}

fn write_core(handle: HANDLE, record: &EXCEPTION_RECORD, context: &CONTEXT, low: usize, high: usize) {
    let emit = |line: &mut Line| write_all(handle, line.finish());

    let mut line = Line::new();
    let _ = write!(
        line,
        "Coroq: unhandled exception {:#010x} at ",
        record.ExceptionCode as u32
    );
    locate(&mut line, record.ExceptionAddress as usize);
    let _ = write!(line, " (heap corruption)");
    emit(&mut line);

    let count = (record.NumberParameters as usize).min(record.ExceptionInformation.len());
    if count > 0 {
        let mut line = Line::new();
        let _ = write!(line, "  parameters:");
        for p in &record.ExceptionInformation[..count] {
            let _ = write!(line, " {p:#x}");
        }
        emit(&mut line);
    }

    let mut line = Line::new();
    let _ = write!(
        line,
        "  rax {:#x} rbx {:#x} rcx {:#x} rdx {:#x} rsi {:#x} rdi {:#x} rsp {:#x} rbp {:#x}",
        context.Rax, context.Rbx, context.Rcx, context.Rdx, context.Rsi, context.Rdi, context.Rsp, context.Rbp
    );
    emit(&mut line);
    let mut line = Line::new();
    let _ = write!(
        line,
        "  r8 {:#x} r9 {:#x} r10 {:#x} r11 {:#x} r12 {:#x} r13 {:#x} r14 {:#x} r15 {:#x}",
        context.R8, context.R9, context.R10, context.R11, context.R12, context.R13, context.R14, context.R15
    );
    emit(&mut line);

    let rsp = context.Rsp as usize;
    for row in (0..STACK_WORDS).step_by(4) {
        let mut line = Line::new();
        let _ = write!(line, "  stack rsp+{:#04x}:", row * 8);
        for i in row..row + 4 {
            match stack_word(rsp, i, low, high) {
                Ok(word) => {
                    let _ = write!(line, " {word:#018x}");
                }
                Err(why) => {
                    let _ = write!(line, " {why}");
                }
            }
        }
        emit(&mut line);
    }
}

fn write_frames(handle: HANDLE, frames: &[u64]) {
    for (index, &pc) in frames.iter().enumerate() {
        let mut line = Line::new();
        let _ = write!(line, "  #{index:<2} ");
        locate(&mut line, pc as usize);
        write_all(handle, line.finish());
    }
}

pub(super) unsafe fn report(info: *const EXCEPTION_POINTERS) {
    if REPORTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &*(*info).ContextRecord) };
    let stderr = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    let log = SEH_LOG.get().map_or(std::ptr::null_mut(), |file| file.as_raw_handle());
    let has_log = !log.is_null() && log != INVALID_HANDLE_VALUE;
    let (mut low, mut high) = (0, 0);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };

    let mut line = Line::new();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let _ = write!(line, "unix time {now}, process {}", std::process::id());
    write_all(log, line.finish());
    write_core(log, record, context, low, high);
    if !has_log {
        write_core(stderr, record, context, low, high);
    }

    let mut pcs = [0u64; MAX_FRAMES];
    let mut count = 0;
    for pc in frames(*context, low, high) {
        pcs[count] = pc;
        count += 1;
    }
    write_frames(log, &pcs[..count]);

    if has_log {
        write_core(stderr, record, context, low, high);
    }
    write_frames(stderr, &pcs[..count]);
}

#[cfg(test)]
mod tests {
    use super::super::{AlignedContext, HEAP_CORRUPTION, handler::first_pass, log_crashes_to, report_unhandled};
    use super::*;
    use std::sync::atomic::AtomicU8;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
    use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_CONTINUE_SEARCH};

    #[test]
    fn crash_report_lines_are_cut_short_and_keep_their_newline() {
        let mut line = Line::new();
        let _ = write!(line, "Coroq: {}", "x".repeat(300));
        let bytes = line.finish();
        assert_eq!(bytes.len(), 256);
        assert!(bytes.starts_with(b"Coroq: xxx"));
        assert_eq!(bytes.last(), Some(&b'\n'));
        let mut line = Line::new();
        locate(&mut line, 0x10);
        assert_eq!(line.finish(), b"0x10\n");
    }

    #[test]
    fn crash_report_stack_words_stay_inside_the_stack() {
        let words = [0x11_u64, 0x22, 0x33, 0x44, 0x55];
        let base = words.as_ptr() as usize;
        let (low, high) = (base, base + 32);
        assert_eq!(stack_word(base, 0, low, high), Ok(0x11));
        assert_eq!(stack_word(base, 3, low, high), Ok(0x44));
        assert_eq!(stack_word(base, 4, low, high), Err("off-stack"));
        assert_eq!(stack_word(base - 8, 0, low, high), Err("off-stack"));
        assert_eq!(stack_word(usize::MAX - 7, 1, 0, usize::MAX), Err("off-stack"));
        assert_eq!(stack_word(8, usize::MAX, 0, usize::MAX), Err("off-stack"));
        assert_eq!(stack_word(0x10, 0, 0, 0x1000), Err("unreadable"));
    }

    static HELD: AtomicU8 = AtomicU8::new(0);

    fn child_with_heap_locked(log: std::path::PathBuf) {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
        };
        use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapLock};
        use windows_sys::Win32::System::Threading::Sleep;

        unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
        log_crashes_to(log);
        std::thread::spawn(|| {
            let held = unsafe { HeapLock(GetProcessHeap()) } != 0;
            HELD.store(if held { 1 } else { 2 }, Ordering::Release);
            unsafe { Sleep(u32::MAX) };
        });
        let held = loop {
            match HELD.load(Ordering::Acquire) {
                0 => std::hint::spin_loop(),
                state => break state == 1,
            }
        };
        if !held {
            std::process::exit(97);
        }
    }

    fn end_process(code: u32) -> ! {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        unsafe { TerminateProcess(GetCurrentProcess(), code) };
        unreachable!("the process was ended");
    }

    fn raise_heap_corruption(log: std::path::PathBuf) -> ! {
        use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

        unsafe extern "system" fn end(info: *mut EXCEPTION_POINTERS) -> i32 {
            let code = unsafe { (*(*info).ExceptionRecord).ExceptionCode };
            if code == HEAP_CORRUPTION {
                end_process(code as u32);
            }
            EXCEPTION_CONTINUE_SEARCH
        }

        unsafe {
            AddVectoredExceptionHandler(1, Some(first_pass));
            AddVectoredExceptionHandler(0, Some(end));
        }
        child_with_heap_locked(log);
        unsafe { RaiseException(HEAP_CORRUPTION as u32, 1, 0, std::ptr::null()) };
        unreachable!("heap corruption continued");
    }

    const PASSED_ON: u32 = 0x2A;

    fn fault_after_heap_corruption(log: std::path::PathBuf) -> ! {
        use windows_sys::Win32::System::Diagnostics::Debug::{EXCEPTION_RECORD, RtlCaptureContext};

        child_with_heap_locked(log);
        let mut context = AlignedContext(unsafe { std::mem::zeroed() });
        unsafe { RtlCaptureContext(&mut context.0) };
        let mut record: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        record.ExceptionCode = HEAP_CORRUPTION;
        record.ExceptionAddress = context.0.Rip as *mut _;
        let mut info = EXCEPTION_POINTERS {
            ExceptionRecord: &mut record,
            ContextRecord: &mut context.0,
        };
        unsafe { first_pass(&mut info) };

        unsafe {
            let record = &mut *info.ExceptionRecord;
            record.ExceptionCode = EXCEPTION_ACCESS_VIOLATION;
            record.NumberParameters = 2;
            record.ExceptionInformation[0] = 0;
            record.ExceptionInformation[1] = 0x10;
        }
        if unsafe { first_pass(&mut info) } != EXCEPTION_CONTINUE_SEARCH {
            end_process(98);
        }
        if unsafe { report_unhandled(&info) } {
            end_process(99);
        }
        end_process(PASSED_ON);
    }

    fn run_child(var: &str) -> (bool, Option<i32>, String, String) {
        use std::io::Read as _;

        let exe = std::env::current_exe().unwrap();
        let log = exe.with_file_name(format!("{}-{}.log", var.to_ascii_lowercase(), std::process::id()));
        let _ = std::fs::remove_file(&log);
        let mut child = std::process::Command::new(&exe)
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
                "--test-threads=1",
            ])
            .env(var, &log)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let drain = |mut pipe: Box<dyn std::io::Read + Send>| {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                bytes
            })
        };
        let stdout = drain(Box::new(child.stdout.take().unwrap()));
        let stderr = drain(Box::new(child.stderr.take().unwrap()));
        let started = Instant::now();
        let ended = loop {
            if child.try_wait().unwrap().is_some() {
                break true;
            }
            if started.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                break false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let status = child.wait().unwrap();
        let _ = stdout.join();
        let stderr = String::from_utf8_lossy(&stderr.join().unwrap()).into_owned();
        let file = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        (ended, status.code(), stderr, file)
    }

    #[test]
    fn heap_corruption_crash_is_reported_without_the_heap() {
        const CHILD: &str = "COROQ_TEST_HEAP_CORRUPTION_LOG";
        if let Some(log) = std::env::var_os(CHILD) {
            raise_heap_corruption(log.into());
        }
        let (ended, code, stderr, file) = run_child(CHILD);
        assert!(ended, "the report waited on the locked heap:\n{stderr}");
        assert_eq!(code, Some(HEAP_CORRUPTION), "{stderr}");

        let exe = std::env::current_exe().unwrap();
        let binary = exe.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        for report in [&stderr, &file] {
            let lower = report.to_ascii_lowercase();
            assert_eq!(
                lower.matches("coroq: unhandled exception 0xc0000374 at ").count(),
                1,
                "{report}"
            );
            assert!(
                lower
                    .lines()
                    .any(|line| line.trim_start().starts_with('#') && line.contains(&format!(" {binary}+0x"))),
                "no frame in {binary}:\n{report}"
            );
            assert!(lower.contains("\n  stack rsp+0x00: 0x"), "{report}");
        }
        assert!(file.starts_with("unix time "), "{file}");
        let core = file.find("\n  stack rsp+0xe0:").expect("the last stack line");
        let frame = file.find("\n  #0 ").expect("the first frame");
        assert!(core < frame, "{file}");
    }

    #[test]
    fn exceptions_after_heap_corruption_are_not_described_with_the_heap() {
        const CHILD: &str = "COROQ_TEST_HEAP_CORRUPTION_THEN_FAULT_LOG";
        if let Some(log) = std::env::var_os(CHILD) {
            fault_after_heap_corruption(log.into());
        }
        let (ended, code, stderr, file) = run_child(CHILD);
        assert!(ended, "a report waited on the locked heap:\n{stderr}");
        assert_eq!(code, Some(PASSED_ON as i32), "{stderr}");
        for report in [&stderr, &file] {
            let lower = report.to_ascii_lowercase();
            assert_eq!(
                lower.matches("coroq: unhandled exception 0xc0000374 at ").count(),
                1,
                "{report}"
            );
            assert!(!lower.contains("0xc0000005"), "{report}");
        }
    }
}
