use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const DEFAULT_MIN_KB: u64 = 1024;

pub(crate) fn cutoff() -> Option<u64> {
    static CUTOFF: OnceLock<Option<u64>> = OnceLock::new();
    *CUTOFF.get_or_init(|| {
        let var = |k: &str| std::env::var(k).ok();
        let cutoff = cutoff_from(
            var("COROQ_WC_NO_BACK").as_deref(),
            var("COROQ_WC_NO_BACK_MIN_BYTES").as_deref(),
            var("COROQ_WC_NO_BACK_MIN_KB").as_deref(),
        );
        match cutoff {
            Some(min) => tracing::info!(
                min_kb = min / 1024,
                "write-combined buffers: what shaders write in a big one's card copy stays on the card (COROQ_WC_NO_BACK=0 copies it back)"
            ),
            None => tracing::info!("write-combined buffers: what shaders write is copied back, every size (COROQ_WC_NO_BACK=0)"),
        }
        cutoff
    })
}

fn cutoff_from(switch: Option<&str>, min_bytes: Option<&str>, min_kb: Option<&str>) -> Option<u64> {
    if switch.is_some_and(|v| v.trim() == "0") {
        return None;
    }
    let number = |v: Option<&str>| v.and_then(|v| v.trim().parse::<u64>().ok());
    Some(number(min_bytes).unwrap_or_else(|| number(min_kb).unwrap_or(DEFAULT_MIN_KB) * 1024))
}

pub(crate) fn leaves(on_card: bool, start: u64, len: u64) -> bool {
    on_card && leaves_by(cutoff(), len) && crate::memory::regions::in_wc_heap(start as usize, len as usize)
}

fn leaves_by(cutoff: Option<u64>, len: u64) -> bool {
    cutoff.is_some_and(|min| len >= min)
}

static LEFT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn left(len: u64) {
    LEFT[0].fetch_add(len, Relaxed);
    if LEFT[1].fetch_add(1, Relaxed) == 0 {
        tracing::info!("write-combined title memory: shader writes into a big buffer stay on the card (COROQ_WC_NO_BACK)");
    }
}

#[allow(dead_code)]
pub(crate) fn counts() -> [u64; 2] {
    [LEFT[0].load(Relaxed), LEFT[1].load(Relaxed)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_by_default_with_a_1_mib_cutoff() {
        assert_eq!(cutoff_from(None, None, None), Some(1 << 20));
        assert_eq!(cutoff_from(Some("1"), None, None), Some(1 << 20));
        assert_eq!(cutoff_from(Some(" 0 "), None, Some("64")), None);
        assert_eq!(cutoff_from(None, None, Some("64")), Some(64 << 10));
        assert_eq!(cutoff_from(None, Some("256"), Some("64")), Some(256));
        assert_eq!(cutoff_from(None, Some("x"), None), Some(1 << 20));
    }

    #[test]
    fn only_buffers_of_the_cutoff_or_more_are_left() {
        assert!(leaves_by(Some(1 << 20), 1 << 20));
        assert!(leaves_by(Some(1 << 20), 200 << 20));
        assert!(!leaves_by(Some(1 << 20), (1 << 20) - 1));
        assert!(!leaves_by(Some(1 << 20), 256));
        assert!(!leaves_by(None, 200 << 20));
    }

    #[test]
    fn not_on_the_card_or_outside_the_heap_is_copied_back() {
        assert!(!leaves(false, 0x1_0000_0000, 64 << 20));
        assert!(!leaves(true, 0x1000, 64 << 20));
    }
}
