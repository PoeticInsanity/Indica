use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::submission::barriers::{Wait, coalesce::tally};

const SWITCH: &str = "COROQ_INDIRECT_CLAMP_GROUP";

pub(crate) fn opens() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    on() && TURNS.on()
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(std::env::var(SWITCH).ok().as_deref().map(str::trim), Some("1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "indirect clamps: {} (COROQ_INDIRECT_CLAMP_GROUP: off by default, 1 on)",
            if on {
                "the clamps of executions in parts up to the next barrier, copy or other work run together in a list \
                 placed before them, behind one barrier"
            } else {
                "each runs just before its execution, behind a barrier of its own"
            }
        );
        on
    })
}

struct Prelude {
    list: *const HostList,
    clamps: u32,
}

unsafe impl Send for Prelude {}

#[derive(Default)]
pub(crate) struct Slot {
    open: AtomicBool,
    prelude: Mutex<Option<Prelude>>,
}

impl Slot {
    #[inline]
    pub(crate) fn stop(&self) {
        if self.open.load(Relaxed) {
            self.open.store(false, Relaxed);
        }
    }

    pub(crate) fn forget(&self) {
        self.open.store(false, Relaxed);
        self.held().take();
    }

    fn held(&self) -> MutexGuard<'_, Option<Prelude>> {
        self.prelude.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn slot(list: &HostList) -> &Slot {
    &list.list.notes().group
}

pub(crate) fn stop(list: &HostList) {
    slot(list).stop();
}

pub(crate) fn accepting(list: &HostList) -> bool {
    slot(list).open.load(Relaxed)
}

pub(crate) fn opened(list: &HostList, prelude: *const HostList) {
    let slot = slot(list);
    *slot.held() = Some(Prelude { list: prelude, clamps: 0 });
    slot.open.store(true, Relaxed);
    tally::add(tally::CLAMP_PRELUDES, 1);
}

pub(crate) fn prelude(list: &HostList) -> Option<&HostList> {
    let slot = slot(list);
    if !slot.open.load(Relaxed) {
        return None;
    }
    slot.held().as_ref().map(|p| unsafe { &*p.list })
}

pub(crate) fn clamped(list: &HostList) {
    if let Some(prelude) = slot(list).held().as_mut() {
        if prelude.clamps > 0 {
            tally::add(tally::CLAMP_WAITS_SAVED, 1);
        }
        prelude.clamps += 1;
    }
}

pub(crate) fn close(list: &HostList) {
    let slot = slot(list);
    slot.open.store(false, Relaxed);
    let Some(prelude) = slot.held().take() else {
        return;
    };
    let before = unsafe { &*prelude.list };
    if prelude.clamps > 0 {
        crate::submission::barriers::wait(before, Wait::ClampAfter);
    }
    before.close();
}
