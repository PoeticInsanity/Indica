// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_image::ImportRef;
use windows_sys::Win32::System::Threading::{IsProcessorFeaturePresent, PF_FASTFAIL_AVAILABLE};

type Asks = unsafe extern "system" fn(u32) -> i32;

pub(crate) fn named(symbol: &ImportRef) -> Option<usize> {
    let asks = matches!(symbol, ImportRef::Name { name, .. } if name == "IsProcessorFeaturePresent");
    (asks && coroq_loader::ends_are_named()).then_some(asked as Asks as usize)
}

#[unsafe(naked)]
unsafe extern "system" fn asked(feature: u32) -> i32 {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {answered}", answered = sym answered)
}

unsafe extern "system" fn answered(feature: u32, from: usize) -> i32 {
    if feature == PF_FASTFAIL_AVAILABLE {
        coroq_loader::a_check_failed(from);
    }
    unsafe { IsProcessorFeaturePresent(feature) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HleResolver;
    use coroq_loader::{ImportResolver, Resolution};
    use std::process::Command;

    const CHILD: &str = "COROQ_TEST_A_CHECK_FAILS";
    const SPOILT_STACK: u32 = 2;
    const FAST_FAIL: u32 = 0xC000_0409;

    fn as_the_title_finds_it() -> Asks {
        let symbol = ImportRef::Name { hint: 0, name: "IsProcessorFeaturePresent".into() };
        let found = HleResolver::default().resolve("api-ms-win-core-processthreads-l1-1-1.dll", &symbol);
        let Resolution::Found { address, .. } = found else { panic!("not found") };
        unsafe { std::mem::transmute::<usize, Asks>(address) }
    }

    #[inline(never)]
    extern "system" fn a_check(asks: Asks) {
        if unsafe { asks(PF_FASTFAIL_AVAILABLE) } != 0 {
            unsafe { std::arch::asm!("int 0x29", in("ecx") SPOILT_STACK, options(noreturn, nostack)) }
        }
    }

    type Check = extern "system" fn(Asks);

    #[inline(never)]
    extern "system" fn finds_it_whole(asks: Asks) {
        a_check(asks);
        std::hint::black_box(asks);
    }

    const NOWHERE: usize = 0x4141_4141_4141_4141;

    unsafe extern "system" {
        fn coroq_test_calls_the_spoilt(asks: Asks, check: Check, back_to: usize) -> !;
        fn coroq_test_finds_it_spoilt();
    }

    std::arch::global_asm!(
        r#"
.text
.p2align 4
.globl coroq_test_calls_the_spoilt
coroq_test_calls_the_spoilt:
.seh_proc coroq_test_calls_the_spoilt
    push rbp
    .seh_pushreg rbp
    sub rsp, 0x30
    .seh_stackalloc 0x30
    lea rbp, [rsp + 0x20]
    .seh_setframe rbp, 0x20
    .seh_endprologue
    call coroq_test_finds_it_spoilt
    ud2
.seh_endproc

.p2align 4
.globl coroq_test_finds_it_spoilt
coroq_test_finds_it_spoilt:
.seh_proc coroq_test_finds_it_spoilt
    push rbp
    .seh_pushreg rbp
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    movabs rax, {nowhere}
    mov qword ptr [rsp + 0x20], rax
    test r8, r8
    jz 2f
    mov qword ptr [rsp + 0x28], r8
2:
    call rdx
    ud2
.seh_endproc
"#,
        nowhere = const NOWHERE,
    );

    #[test]
    fn a_check_of_the_titles_own_is_named_and_ends_the_game_as_before() {
        if let Ok(spoilt) = std::env::var(CHILD) {
            use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode};

            unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
            coroq_base::logging::init_session().unwrap();
            coroq_loader::report::install();
            let asks = as_the_title_finds_it();
            for feature in [6, 10, 12, 60] {
                assert_eq!(unsafe { asks(feature) }, unsafe { IsProcessorFeaturePresent(feature) }, "{feature}");
            }
            match spoilt.as_str() {
                "nothing" => finds_it_whole(asks),
                "the frame above" => unsafe { coroq_test_calls_the_spoilt(asks, a_check, 0) },
                _ => unsafe { coroq_test_calls_the_spoilt(asks, a_check, NOWHERE) },
            }
            unreachable!("the check let it go on");
        }
        let program = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let place_of = |function: usize| {
            let place = coroq_loader::locate(function);
            usize::from_str_radix(place.rsplit_once("+0x").unwrap().1, 16).unwrap()
        };
        let whole = place_of(finds_it_whole as Check as usize);
        let torn = place_of(coroq_test_finds_it_spoilt as unsafe extern "system" fn() as usize);
        let ends = [
            ("nothing", "1", Some(whole)),
            ("the frame above", "1", Some(torn)),
            ("the way back too", "1", Some(torn)),
            ("nothing", "0", None),
        ];
        for (at, (spoilt, switch, named)) in ends.into_iter().enumerate() {
            let logs = std::env::temp_dir().join(format!("coroq-own-check-{}-{at}", std::process::id()));
            std::fs::create_dir_all(&logs).unwrap();
            let run = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--nocapture", "--test-threads=1"])
                .envs([(CHILD, spoilt), ("COROQ_END_NAMED", switch), ("COROQ_CRASH_PARACHUTE_MB", "0")])
                .env("COROQ_LOG_DIR", &logs)
                .output()
                .unwrap();
            let files = || std::fs::read_dir(&logs).unwrap().flatten().map(|entry| entry.path());
            let read = |kind: &str| -> Vec<String> {
                let named = files().filter(|path| path.extension().is_some_and(|extension| extension == kind));
                named.map(|path| std::fs::read_to_string(path).unwrap()).collect()
            };
            let (log, reports) = (read("log").concat(), read("txt"));
            std::fs::remove_dir_all(&logs).unwrap();
            let said = String::from_utf8_lossy(&run.stderr);
            assert_eq!(run.status.code(), Some(FAST_FAIL as i32), "{spoilt}: it ends as it would have\n{said}\n{log}");
            assert_eq!(reports.len(), usize::from(named.is_some()), "{spoilt}\n{said}\n{log}");
            let says = log.contains(" ends the process at once, a check of its own having failed, on thread ");
            assert_eq!(says, named.is_some(), "{spoilt}\n{log}");
            if let (Some(start), [report]) = (named, &reports[..]) {
                let summary = format!("\nsummary: The game ended itself at {program}+0x");
                let place = report.split_once(&summary).unwrap_or_else(|| panic!("{spoilt}\n{report}")).1;
                let (place, why) = place.split_once(':').unwrap();
                let place = usize::from_str_radix(place, 16).unwrap();
                assert!((start..start + 0x40).contains(&place), "{spoilt}: {place:#x}, not {start:#x}\n{report}");
                assert!(why.starts_with(" a check of its own failed."), "{report}");
                assert!(report.contains("\ncode: 0xC0000409\n"), "{report}");
                assert!(report.contains("\nbacktrace:\n"), "{spoilt}\n{report}");
                assert_eq!(report.contains("the stack is damaged: "), start == torn, "{spoilt}\n{report}");
            }
        }
    }
}
