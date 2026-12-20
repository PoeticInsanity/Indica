use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::{OWNED_SENDS, Shadow};

const PENDING: u64 = u64::MAX;

pub(super) struct Direct {
    map: usize,
    marks: [AtomicU64; 2],
    lock: Mutex<()>,
}

impl Direct {
    pub(super) fn new(map: *mut u8) -> Direct {
        Direct { map: map as usize, marks: [AtomicU64::new(0), AtomicU64::new(0)], lock: Mutex::new(()) }
    }
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn queued(shadow: &Shadow) {
    if let Some(d) = &shadow.object_direct {
        d.marks[0].store(PENDING, Relaxed);
    }
}

pub(super) fn taken(shadow: &Shadow, number: u64) {
    if let Some(d) = &shadow.object_direct {
        d.marks[0].store(number, Relaxed);
    }
}

pub(super) fn written(shadow: &Arc<Shadow>) -> bool {
    let (Some(d), Some(object)) = (&shadow.object_direct, &shadow.uploaded) else { return false };
    let len = shadow.len as usize;
    let sends = OWNED_SENDS.lock().unwrap_or_else(|e| e.into_inner());
    let (finished, cut) = (crate::host::finished(), crate::memory::fed_heap::direct_cut());
    let may = !crate::memory::fed_heap::direct_post_cut()
        && crate::memory::fed_heap::direct_may_write(d.marks[0].load(Relaxed), d.marks[1].load(Relaxed), finished, cut);
    if !may {
        drop(sends);
        COUNTS[2].fetch_add(1, Relaxed);
        COUNTS[3].fetch_add(len as u64, Relaxed);
        return false;
    }
    d.marks[1].fetch_max(cut + 1, Relaxed);
    let writing = d.lock.lock().unwrap_or_else(|e| e.into_inner());
    drop(sends);
    let into = unsafe { std::slice::from_raw_parts_mut(d.map as *mut u8, len) };
    #[cfg(feature = "diagnostics")]
    {
        let mut beside = vec![0u8; len];
        if !crate::host::read_title(shadow.start as *const u8, &mut beside) {
            beside.fill(0);
        }
        into.copy_from_slice(&beside);
        crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, &beside);
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        if !crate::host::read_title(shadow.start as *const u8, into) {
            into.fill(0);
        }
        crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, into);
    }
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    drop(writing);
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add(len as u64, Relaxed);
    true
}

pub(crate) fn line(frames: f64) {
    let c: [u64; 4] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    let all = c[0] + c[2];
    if all == 0 {
        return;
    }
    tracing::debug!(
        "buffer objects written in place at their closes (COROQ_OBJECT_DIRECT) per frame: {:.1} ({:.2} MB); queued \
         instead, an upload pending or a submission in flight saw it {:.1} ({:.2} MB); {:.1} % in place",
        c[0] as f64 / frames,
        c[1] as f64 / 1e6 / frames,
        c[2] as f64 / frames,
        c[3] as f64 / 1e6 / frames,
        100.0 * c[0] as f64 / all as f64,
    );
}

#[cfg(test)]
mod tests {
    use super::{Direct, PENDING};
    use std::sync::atomic::Ordering::Relaxed;

    #[test]
    fn a_copy_follows_the_heaps_rule() {
        let mut map = [0u8; 16];
        let d = Direct::new(map.as_mut_ptr());
        let may = |finished, cut| {
            crate::memory::fed_heap::direct_may_write(d.marks[0].load(Relaxed), d.marks[1].load(Relaxed), finished, cut)
        };
        d.marks[0].store(PENDING, Relaxed);
        assert!(!may(100, 100));
        d.marks[0].store(5, Relaxed);
        assert!(!may(4, 5));
        assert!(may(5, 5));
        d.marks[1].fetch_max(5 + 1, Relaxed);
        assert!(may(5, 5), "the next submission is not cut yet");
        assert!(!may(5, 6), "the first to see it runs");
        assert!(may(6, 7));
    }
}
