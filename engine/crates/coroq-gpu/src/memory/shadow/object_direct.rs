use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

use super::{OWNED_SENDS, Shadow, taken_direct};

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

#[derive(Clone, Copy)]
enum How {
    InPlace,
    NotSentYet,
    StillRead,
    OtherTurn,
}

const HOWS: usize = How::OtherTurn as usize + 1;

struct Counts([[AtomicU64; 2]; HOWS]);

static OBJECTS: Counts = Counts::new();
static TAKEN: Counts = Counts::new();

impl Counts {
    const fn new() -> Counts {
        Counts([const { [const { AtomicU64::new(0) }; 2] }; HOWS])
    }

    fn add(&self, how: How, bytes: u64) {
        let [closes, all] = &self.0[how as usize];
        closes.fetch_add(1, Relaxed);
        all.fetch_add(bytes, Relaxed);
    }

    fn since(&self) -> [[u64; 2]; HOWS] {
        std::array::from_fn(|how| std::array::from_fn(|i| self.0[how][i].swap(0, Relaxed)))
    }
}

fn in_place(shadow: &Shadow, bytes: u64) -> Option<(&Direct, &'static Counts)> {
    let d = shadow.object_direct.as_deref()?;
    if shadow.uploaded.is_some() {
        return Some((d, &OBJECTS));
    }
    if !taken_direct::this_turn() {
        TAKEN.add(How::OtherTurn, bytes);
        return None;
    }
    Some((d, &TAKEN))
}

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

fn may_write<'a>(d: &'a Direct, counts: &Counts, bytes: u64) -> Option<MutexGuard<'a, ()>> {
    let sends = OWNED_SENDS.lock().unwrap_or_else(|e| e.into_inner());
    let finished = crate::host::finished();
    let cut = crate::memory::fed_heap::direct_cut_if_sent();
    let Some(cut) = cut.filter(|&cut| d.may(finished, cut)) else {
        drop(sends);
        counts.add(if cut.is_some() { How::StillRead } else { How::NotSentYet }, bytes);
        return None;
    };
    d.marks[1].fetch_max(cut + 1, Relaxed);
    let writing = d.lock.lock().unwrap_or_else(|e| e.into_inner());
    drop(sends);
    Some(writing)
}

fn wrote(writing: MutexGuard<'_, ()>, counts: &Counts, bytes: u64) {
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    drop(writing);
    counts.add(How::InPlace, bytes);
}

pub(super) fn written(shadow: &Arc<Shadow>) -> Option<bool> {
    let (d, counts) = in_place(shadow, shadow.len)?;
    let writing = may_write(d, counts, shadow.len)?;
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
        if let Some(object) = &shadow.uploaded {
            crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, &beside);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        if !crate::host::read_title(shadow.start as *const u8, into) {
            into.fill(0);
            all_read = false;
        }
        if let Some(object) = &shadow.uploaded {
            crate::memory::buffer_objects::sent(object, crate::memory::buffer_objects::Sent::Close, into);
        }
    }
    wrote(writing, counts, shadow.len);
    Some(all_read)
}

pub(super) fn pieces_written(shadow: &Arc<Shadow>, pieces: &[(usize, usize)], bytes: u64) -> Option<bool> {
    let (d, counts) = in_place(shadow, bytes)?;
    let writing = may_write(d, counts, bytes)?;
    let start = shadow.start as usize;
    let all_read = pieces.iter().all(|&(from, to)| {
        let into = unsafe { std::slice::from_raw_parts_mut((d.map + (from - start)) as *mut u8, to - from) };
        crate::host::read_title(from as *const u8, into)
    });
    wrote(writing, counts, bytes);
    if all_read && let Some(object) = &shadow.uploaded {
        crate::memory::buffer_objects::sent_pieces(object, bytes);
    }
    Some(all_read)
}

fn words(frames: f64, since: [[u64; 2]; HOWS]) -> Option<String> {
    let all: u64 = since.iter().map(|[closes, _]| closes).sum();
    let in_place = since[How::InPlace as usize][0];
    let of = |how: How| {
        let [closes, bytes] = since[how as usize].map(|n| n as f64 / frames);
        format!("{closes:.1} ({:.2} MB)", bytes / 1e6)
    };
    (all > 0).then(|| {
        format!(
            "once, in place {}; twice, by upload memory and the copy queue: a submission cut and not sent yet {}, an \
             upload pending or a submission in flight saw it {}, the other turn {}; {:.1} % in place",
            of(How::InPlace),
            of(How::NotSentYet),
            of(How::StillRead),
            of(How::OtherTurn),
            100.0 * in_place as f64 / all as f64,
        )
    })
}

pub(crate) fn line(frames: f64, members: impl FnOnce() -> [usize; 2]) {
    if let Some(words) = words(frames, OBJECTS.since()) {
        tracing::debug!("buffer objects written at their closes (COROQ_OBJECT_DIRECT) per frame: {words}");
    }
    if let Some(words) = words(frames, TAKEN.since()) {
        let [in_card, all] = members();
        tracing::info!(
            "taken buffers, the rings the title rewrites, written at their closes (COROQ_TAKEN_DIRECT) per frame: \
             {words}; {in_card} of {all} members in card memory the processor reaches"
        );
    }
}

#[cfg(test)]
pub(super) fn taken_for_test() -> [u64; HOWS] {
    TAKEN.since().map(|[closes, _]| closes)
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
