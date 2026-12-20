const KNOWN_BUILD: &str = "b99f876b74d4a77f";

const PASS_ON: usize = 0x00da_b0ee;
const PASS_ON_OLD: [u8; 6] = [0x49, 0x8b, 0x07, 0xff, 0x50, 0x28];
const PASS_ON_STUB: [u8; 17] = [
    0x49, 0x8b, 0x07, 0x48, 0x85, 0xc0, 0x74, 0x03, 0xff, 0x60, 0x28, 0x48, 0x83, 0x04, 0x24, 0x2c,
    0xc3,
];

const ASK: usize = 0x00da_b157;
const ASK_OLD: [u8; 5] = [0xba, 0x90, 0x82, 0x45, 0x1d];
const ASK_STUB: [u8; 18] = [
    0x48, 0x83, 0x3f, 0x00, 0x74, 0x06, 0xba, 0x90, 0x82, 0x45, 0x1d, 0xc3, 0x48, 0x83, 0x04, 0x24,
    0x3a, 0xc3,
];

fn guard_enabled(raw: Option<&str>) -> bool {
    !raw.is_some_and(|v| v.trim() == "0")
}

pub unsafe fn install(blake3_hex: &str, base: usize) {
    if !guard_enabled(std::env::var("COROQ_CHILD_GUARD").ok().as_deref()) {
        return;
    }
    if !blake3_hex.to_ascii_lowercase().starts_with(KNOWN_BUILD) {
        return;
    }
    let first = unsafe { coroq_loader::call_stub(base + PASS_ON, &PASS_ON_OLD, &PASS_ON_STUB) };
    let second = unsafe { coroq_loader::call_stub(base + ASK, &ASK_OLD, &ASK_STUB) };
    match (first, second) {
        (Ok(()), Ok(())) => tracing::info!(
            "child guard: a child entity with no vtable is skipped (COROQ_CHILD_GUARD=0 turns it off)"
        ),
        (a, b) => tracing::warn!(pass_on = ?a, ask = ?b, "child guard: not fully installed"),
    }
}

#[cfg(test)]
mod tests {
    use super::{ASK_OLD, ASK_STUB, PASS_ON_OLD, PASS_ON_STUB, guard_enabled};

    #[test]
    fn child_guard_defaults_on_and_disables_only_on_zero() {
        assert!(guard_enabled(None));
        assert!(guard_enabled(Some("")));
        assert!(guard_enabled(Some("1")));
        assert!(!guard_enabled(Some("0")));
        assert!(!guard_enabled(Some(" 0 ")));
    }

    #[test]
    fn site_expectations_exceed_call_instruction_length() {
        assert!(PASS_ON_OLD.len() >= 5);
        assert!(ASK_OLD.len() >= 5);
        assert_eq!(PASS_ON_STUB.last(), Some(&0xc3));
        assert_eq!(ASK_STUB.last(), Some(&0xc3));
    }
}
