use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

use super::{OWNED_SENDS, Shadow};

const PENDING: u64 = u64::MAX;

pub(super) struct Direct {
    map: usize,
    marks: [AtomicU64; 2],
    reading: AtomicU64,
    lock: Mutex<()>,
}

impl Direct {
    pub(super) fn new(map: *mut u8) -> Direct {
        Direct {
            map: map as usize,
            marks: [AtomicU64::new(0), AtomicU64::new(0)],
            reading: AtomicU64::new(0),
            lock: Mutex::new(()),
        }
    }

    fn may(&self, finished: u64, cut: u64) -> bool {
        self.reading.load(Relaxed) == 0
            && crate::memory::fed_heap::direct_may_write(self.marks[0].load(Relaxed), self.marks[1].load(Relaxed), finished, cut)
    }
}

static COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn reading(shadow: &Shadow) {
    if let Some(d) = &shadow.object_direct {
        d.reading.fetch_add(1, Relaxed);
    }
}

pub(super) fn read(shadow: &Shadow) {
    if let Some(d) = &shadow.object_direct {
        d.reading.fetch_sub(1, Relaxed);
    }
}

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

fn may_write(d: &Direct, bytes: u64) -> Option<MutexGuard<'_, ()>> {
    let sends = OWNED_SENDS.lock().unwrap_or_else(|e| e.into_inner());
    let (finished, cut) = (crate::host::finished(), crate::memory::fed_heap::direct_cut());
    if crate::memory::fed_heap::direct_post_cut() || !d.may(finished, cut) {
        drop(sends);
        COUNTS[2].fetch_add(1, Relaxed);
        COUNTS[3].fetch_add(bytes, Relaxed);
        return None;
    }
    d.marks[1].fetch_max(cut + 1, Relaxed);
    let writing = d.lock.lock().unwrap_or_else(|e| e.into_inner());
    drop(sends);
    Some(writing)
}

fn wrote(writing: MutexGuard<'_, ()>, bytes: u64) {
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    drop(writing);
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add(bytes, Relaxed);
}

pub(super) fn written(shadow: &Arc<Shadow>) -> Option<bool> {
    let (d, object) = (shadow.object_direct.as_ref()?, shadow.uploaded.as_ref()?);
    let writing = may_write(d, shadow.len)?;
    let len = shadow.len as usize;
    let into = unsafe { std::slice::from_raw_parts_mut(d.map as *mut u8, len) };
    let mut all_read = true;
    #[cfg(feature = "diagnostics")]
    {
        let mut beside = vec![0u8; len];
        if !crate::host::read_title(shadow.start as *const u8, &mut beside) {
            beside.fill(0);
            all_read = false;
        }
        into.copy_from_slice(&beside);
        crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, &beside);
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        if !crate::host::read_title(shadow.start as *const u8, into) {
            into.fill(0);
            all_read = false;
        }
        crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, into);
    }
    wrote(writing, shadow.len);
    Some(all_read)
}

pub(super) fn pieces_written(shadow: &Arc<Shadow>, pieces: &[(usize, usize)], bytes: u64) -> Option<bool> {
    let (d, object) = (shadow.object_direct.as_ref()?, shadow.uploaded.as_ref()?);
    let writing = may_write(d, bytes)?;
    let start = shadow.start as usize;
    let all_read = pieces.iter().all(|&(from, to)| {
        let into = unsafe { std::slice::from_raw_parts_mut((d.map + (from - start)) as *mut u8, to - from) };
        crate::host::read_title(from as *const u8, into)
    });
    wrote(writing, bytes);
    if all_read {
        crate::memory::buffer_objects::sent_pieces(object, bytes);
    }
    Some(all_read)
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
        let may = |finished, cut| d.may(finished, cut);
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

    #[test]
    fn a_copy_is_not_written_in_place_while_an_older_upload_is_still_to_land() {
        let mut map = [0u8; 16];
        let d = Direct::new(map.as_mut_ptr());
        d.marks[0].store(PENDING, Relaxed);
        d.reading.fetch_add(1, Relaxed);
        d.marks[0].store(5, Relaxed);
        assert!(!d.may(5, 5), "the second upload's bytes are being read");
        d.reading.fetch_sub(1, Relaxed);
        d.marks[0].store(PENDING, Relaxed);
        assert!(!d.may(5, 5), "the second upload waits for a submission");
        d.marks[0].store(6, Relaxed);
        assert!(!d.may(5, 6), "the submission that carries it runs");
        assert!(d.may(6, 6));
    }
}
