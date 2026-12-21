// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::hooks::PatchedLoad;

fn asked(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn place(
    tests: &[PatchedLoad],
    current: impl Fn(&PatchedLoad) -> bool,
    mut patch: impl FnMut(usize, &[u8], &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(test) = tests.iter().find(|t| !current(t)) {
        return Err(format!("title+{:#x} is not the code the table names", test.rva));
    }
    for (done, test) in tests.iter().enumerate() {
        if let Err(e) = patch(test.rva, test.old, test.new) {
            for back in &tests[..done] {
                let _ = patch(back.rva, back.new, back.old);
            }
            return Err(format!("the test at title+{:#x} was not turned: {e}", test.rva));
        }
    }
    Ok(())
}

pub(super) fn install(base: usize, tests: &[PatchedLoad]) {
    if !asked(std::env::var("COROQ_UPSCALER_MASKS").ok().as_deref()) {
        tracing::info!("upscaler: the title makes no reactive or transparency mask (COROQ_UPSCALER_MASKS=0)");
        return;
    }
    let placed = place(
        tests,
        |t| unsafe { std::slice::from_raw_parts((base + t.rva) as *const u8, t.old.len()) } == t.old,
        |rva, old, new| unsafe { coroq_loader::patch(base + rva, old, new) }.map_err(|e| e.to_string()),
    );
    match placed {
        Ok(()) => tracing::info!(
            "upscaler: the title makes its reactive and transparency masks and gives them with each frame \
             (COROQ_UPSCALER_MASKS=0: none, as the title is built)"
        ),
        Err(why) => tracing::warn!("upscaler: the title's reactive and transparency masks left off: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    fn table() -> [PatchedLoad; 3] {
        coroq_game::hooks::find_build_hooks(BUILD).and_then(|h| h.upscaler_mode).expect("the upscaler's table").mask_tests
    }

    #[test]
    fn upscaler_masks_are_turned_off_only_explicitly() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("auto"), Some("2")] {
            assert!(asked(on), "{on:?}");
        }
        for off in ["0", " OFF ", "False", "no"] {
            assert!(!asked(Some(off)), "{off}");
        }
    }

    #[test]
    fn each_test_reads_the_same_byte_and_only_its_constant_moves() {
        for test in table() {
            assert_eq!((test.old.len(), test.new.len()), (7, 7));
            assert_eq!(test.old[2..6], 0x98u32.to_le_bytes());
            assert_eq!(test.old[..6], test.new[..6]);
            assert_eq!((test.old[6], test.new[6]), (1, 0));
        }
    }

    fn run(changed: Option<usize>, refused: Option<usize>) -> (Result<(), String>, Vec<Vec<u8>>) {
        let tests = table();
        let code = RefCell::new(tests.map(|t| t.old.to_vec()).to_vec());
        if let Some(i) = changed {
            code.borrow_mut()[i][6] = 2;
        }
        let at = |rva: usize| tests.iter().position(|t| t.rva == rva).unwrap();
        let mut writes = 0;
        let placed = place(
            &tests,
            |t| code.borrow()[at(t.rva)] == t.old,
            |rva, old, new| {
                let mut code = code.borrow_mut();
                assert_eq!(code[at(rva)], old);
                writes += 1;
                if refused == Some(writes - 1) {
                    return Err("refused".into());
                }
                code[at(rva)] = new.to_vec();
                Ok(())
            },
        );
        (placed, code.into_inner())
    }

    #[test]
    fn the_three_tests_are_turned_together_or_not_at_all() {
        let old = table().map(|t| t.old.to_vec()).to_vec();
        let new = table().map(|t| t.new.to_vec()).to_vec();
        assert_eq!(run(None, None), (Ok(()), new));
        for i in 0..3 {
            let (placed, code) = run(None, Some(i));
            assert!(placed.is_err());
            assert_eq!(code, old, "write {i} refused");
            let (placed, code) = run(Some(i), None);
            assert!(placed.is_err());
            assert_eq!(code.iter().zip(&old).filter(|(a, b)| a != b).count(), 1, "code {i} changed");
        }
    }
}
