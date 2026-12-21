use std::cell::Cell;
use std::sync::{LazyLock, Mutex, MutexGuard, TryLockError};

static ENABLED: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("COROQ_FG_GRAPHICS_TURN")
        .ok()
        .is_none_or(|v| v.trim() != "0")
});

static OWN_QUEUE_APART: LazyLock<bool> = LazyLock::new(|| {
    let on = apart_by(std::env::var("COROQ_PRESENT_QUEUE_APART").ok().as_deref());
    tracing::info!(
        target: "coroq_gpu::host",
        on,
        "present queue: frame generation's pictures sent and presented on the swap chain's own queue leave the graphics \
         queue's turn to the title's submissions (COROQ_PRESENT_QUEUE_APART=0: they hold it through the Present)"
    );
    on
});

fn apart_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

static GRAPHICS: Mutex<()> = Mutex::new(());
thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

pub(in crate::host) fn inside() -> bool {
    INSIDE.get()
}

#[must_use]
pub(crate) struct Turn {
    guard: Option<MutexGuard<'static, ()>>,
}

impl Turn {
    pub(crate) fn begin() -> Self {
        let acquire = *ENABLED && !inside() && !super::INSIDE.get();
        if acquire {
            super::super::issue::unlined_call();
        }
        Self::take(&GRAPHICS, acquire)
    }

    pub(crate) fn for_own_queue() -> Self {
        if *OWN_QUEUE_APART { Self { guard: None } } else { Self::begin() }
    }

    fn take(lock: &'static Mutex<()>, enabled: bool) -> Self {
        let guard = enabled.then(|| taken(lock));
        if guard.is_some() {
            INSIDE.set(true);
        }
        Self { guard }
    }

    pub(crate) fn held(&self) -> bool {
        self.guard.is_some()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.held() {
            INSIDE.set(false);
        }
    }
}

fn taken(lock: &'static Mutex<()>) -> MutexGuard<'static, ()> {
    match lock.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let _waited = crate::diag::hitch::timed(crate::diag::hitch::Activity::GraphicsTurnWaits);
            lock.lock().unwrap_or_else(|e| e.into_inner())
        }
    }
}

pub(crate) fn call<R>(call: impl FnOnce() -> R) -> R {
    let _turn = Turn::begin();
    super::serial(call)
}

#[cfg(test)]
mod tests {
    #[test]
    fn own_queue_pictures_leave_the_turn_unless_zero() {
        assert!(super::apart_by(None));
        assert!(super::apart_by(Some("1")));
        assert!(!super::apart_by(Some(" 0 ")));
    }
}
