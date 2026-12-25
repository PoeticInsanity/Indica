use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{MAX_ORDER, PAGE, State, finish, state, warm};

const GRAIN_ORDER: usize = 5;
const POLL: Duration = Duration::from_millis(20);
const TRIM_EVERY: Duration = Duration::from_millis(50);
const HELD_AFTER_GIVE_BACK: Duration = Duration::from_secs(5);
const TOUCH: usize = 4 << 10;
const STOCK_FIRST_SHIFT: u32 = 2;
const STOCK_LAST_SHIFT: u32 = 1;
const TRIM_AT_ONCE: u64 = 128 << 20;
const TAILS_AT_ONCE: u32 = (2 << 20) / PAGE as u32;
const LEAVING: Duration = Duration::from_millis(500);

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_PAGER_PREPARE").ok().as_deref());
        tracing::info!(
            on,
            "streamed memory: {} (COROQ_PAGER_PREPARE=0: the title's threads commit their blocks and give them back \
             themselves, as before)",
            if on {
                "a thread of ours commits the arena's blocks ahead of the hand-outs, the whole warm pool at load and \
                 a stock after it, so the title's threads take them committed; blocks given back stay committed and \
                 the same thread gives back what goes past the pool and a quarter, idle longest first"
            } else {
                "the title's threads commit their blocks at each hand-out"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

static MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MADE_NS: AtomicU64 = AtomicU64::new(0);
static TITLE_COMMITS: AtomicU64 = AtomicU64::new(0);
static SPLITS: AtomicU64 = AtomicU64::new(0);
static TRIMMED: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);
static WANTED: AtomicUsize = AtomicUsize::new(GRAIN_ORDER);
static HELD_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub(super) fn missed(order: usize) {
    if on() {
        TITLE_COMMITS.fetch_add(1, Relaxed);
        WANTED.fetch_max(order.min(MAX_ORDER), Relaxed);
    }
}

pub(super) fn split() {
    SPLITS.fetch_add(1, Relaxed);
}

pub(super) fn dropped() {
    hold_back();
}

fn hold_back() {
    HELD_UNTIL_MS.store(now_ms() + HELD_AFTER_GIVE_BACK.as_millis() as u64, Relaxed);
}

fn held_back() -> bool {
    crate::memory::commit::margin::pressed() || now_ms() < HELD_UNTIL_MS.load(Relaxed)
}

pub(super) fn start() {
    if !on() || !warm::on() {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        START.get_or_init(Instant::now);
        if let Err(why) = std::thread::Builder::new().name("coroq-pager-prepare".to_owned()).spawn(run) {
            tracing::warn!(
                %why,
                "streamed memory: the thread that commits blocks ahead could not start; the title's threads commit \
                 their own"
            );
        }
    });
}

fn order_for(cap: u64, wanted: usize) -> Option<usize> {
    let most = wanted.clamp(GRAIN_ORDER, MAX_ORDER);
    (0..=most).rev().find(|&k| (PAGE as u64) << k <= cap / 4)
}

fn ahead(cap: u64) -> u64 {
    cap.min(warm::CAP_NORMAL)
}

fn trim_limit(cap: u64) -> u64 {
    cap.max(ahead(cap) + ahead(cap) / 4)
}

fn trim_goal(limit: u64, have: u64, steps: bool) -> u64 {
    let goal = limit / 10 * 9;
    if steps && limit != 0 { goal.max(have.saturating_sub(TRIM_AT_ONCE)) } else { goal }
}

struct Stock {
    shift: u32,
    started: bool,
}

impl Stock {
    fn new() -> Stock {
        Stock { shift: STOCK_FIRST_SHIFT, started: false }
    }

    fn goal(&mut self, cap: u64, have: u64) -> u64 {
        if self.started && self.shift > STOCK_LAST_SHIFT && have <= (cap >> self.shift) / 2 {
            self.shift -= 1;
        }
        self.started = true;
        cap >> self.shift
    }
}

enum Step {
    Made,
    Full,
    Idle,
    Refused,
}

fn run() {
    let began = Instant::now();
    let mut loaded = false;
    let mut stock = Stock::new();
    let mut trimmed = Instant::now();
    loop {
        let cap = warm::cap();
        if trimmed.elapsed() >= TRIM_EVERY {
            trim(cap);
            trimmed = Instant::now();
        }
        let cap = ahead(cap);
        let order = order_for(cap, WANTED.load(Relaxed));
        if let Some(mut order) = order.filter(|_| !held_back()) {
            let goal = if loaded { stock.goal(cap, warm::BYTES.load(Relaxed)) } else { cap };
            loop {
                match prepare_one(order, goal) {
                    Step::Made => {}
                    Step::Full => {
                        if !loaded {
                            loaded = true;
                            tracing::info!(
                                prepared_mb = MADE[1].load(Relaxed) >> 20,
                                blocks = MADE[0].load(Relaxed),
                                block_kib = (PAGE << order) >> 10,
                                ms = began.elapsed().as_millis() as u64,
                                "streamed memory: the arena's blocks are committed ahead of the title's hand-outs, \
                                 off its threads (COROQ_PAGER_PREPARE)"
                            );
                        }
                        break;
                    }
                    Step::Idle if order > GRAIN_ORDER => order = GRAIN_ORDER,
                    Step::Idle | Step::Refused => break,
                }
                if trimmed.elapsed() >= TRIM_EVERY {
                    trim(warm::cap());
                    trimmed = Instant::now();
                }
            }
        }
        std::thread::sleep(POLL);
    }
}

fn prepare_one(order: usize, goal: u64) -> Step {
    let (base, arena_gen, page, _active) = {
        let mut g = state();
        let Some(st) = g.as_mut() else { return Step::Idle };
        if st.warm.bytes() >= goal {
            return Step::Full;
        }
        let Some(page) = st.buddy.take(order) else { return Step::Idle };
        (st.base, st.arena_gen, page, warm::Active::take())
    };
    let pages = 1u32 << order;
    let (at, len) = (base + page as usize * PAGE, pages as usize * PAGE);
    let started = Instant::now();
    let made = commit_ahead(at, len);
    if made {
        touch(at, len);
    }
    MADE_NS.fetch_add(started.elapsed().as_nanos() as u64, Relaxed);
    let mut g = state();
    let Some(st) = g.as_mut().filter(|st| st.arena_gen == arena_gen && st.base == base) else {
        drop(g);
        if made {
            State::decommit_at(base, page, pages);
        }
        return Step::Idle;
    };
    if !made {
        st.buddy.give(page, order);
        hold_back();
        return Step::Refused;
    }
    if !st.warm.push(page, order, pages) {
        st.pending.push(warm::Pending { page, order: Some(order), committed: pages });
    }
    warm::BYTES.store(st.warm.bytes(), Relaxed);
    MADE[0].fetch_add(1, Relaxed);
    MADE[1].fetch_add(len as u64, Relaxed);
    Step::Made
}

fn commit_ahead(at: usize, len: usize) -> bool {
    if crate::memory::unified::committed(at, len).is_null() {
        let n = REFUSED.fetch_add(1, Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                len = format_args!("{len:#x}"),
                refused = n,
                error = std::io::Error::last_os_error().to_string(),
                "streamed memory: the system refused a block committed ahead; the thread waits {} s and the title's \
                 threads commit their own meanwhile",
                HELD_AFTER_GIVE_BACK.as_secs()
            );
        }
        return false;
    }
    super::note_commit(at, len);
    true
}

fn touch(at: usize, len: usize) {
    use windows_sys::Win32::System::Memory::ResetWriteWatch;
    for offset in (0..len).step_by(TOUCH) {
        unsafe { ((at + offset) as *mut u8).write_volatile(0) };
    }
    unsafe { ResetWriteWatch(at as *const _, len) };
}

fn trim(cap: u64) {
    let limit = trim_limit(cap);
    let batch = {
        let mut g = state();
        let Some(st) = g.as_mut() else { return };
        if warm::keeps() {
            let most = warm::tails_most(cap, crate::memory::commit::compact::tails_back());
            TRIMMED.fetch_add(st.trim_tails(most, TAILS_AT_ONCE), Relaxed);
        }
        let left = st.let_go(LEAVING);
        let before = st.warm.bytes();
        if before > limit {
            st.warm.evict_over(trim_goal(limit, before, warm::keeps()), &mut st.pending);
            TRIMMED.fetch_add(before - st.warm.bytes(), Relaxed);
        } else if !left {
            return;
        }
        st.take_pending()
    };
    finish(batch);
}

pub(super) fn said() -> String {
    if !on() {
        return String::new();
    }
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    format!(
        "; committed ahead by our thread {:.1} MB in {} blocks ({:.1} ms), split for smaller hand-outs {}, hand-outs \
         the title's threads committed themselves {}, given back by our thread {:.1} MB, refused {} (since the start)",
        mb(MADE[1].load(Relaxed)),
        MADE[0].load(Relaxed),
        MADE_NS.load(Relaxed) as f64 / 1e6,
        SPLITS.load(Relaxed),
        TITLE_COMMITS.load(Relaxed),
        mb(TRIMMED.load(Relaxed)),
        REFUSED.load(Relaxed),
    )
}

#[cfg(test)]
mod prepare_tests {
    use super::*;

    #[test]
    fn blocks_follow_the_largest_hand_out_the_title_committed_within_a_quarter_of_the_pool() {
        let mib = |n: u64| n << 20;
        assert_eq!(order_for(mib(512), 0), Some(GRAIN_ORDER));
        assert_eq!(order_for(mib(512), 3), Some(GRAIN_ORDER));
        assert_eq!(order_for(mib(512), 8), Some(8));
        assert_eq!(order_for(mib(512), 12), Some(11));
        assert_eq!(order_for(mib(64), 9), Some(8));
        assert_eq!(order_for(mib(4), 5), Some(4));
        assert_eq!(order_for(0, 5), None);
        assert_eq!(order_for(mib(128), MAX_ORDER + 4), Some(9));
    }

    #[test]
    fn trimming_starts_past_the_pool_and_a_quarter_and_ends_at_nine_tenths() {
        assert_eq!(trim_limit(512 << 20), 640 << 20);
        assert_eq!(trim_goal(trim_limit(512 << 20), 641 << 20, true), 576 << 20);
        assert_eq!(trim_limit(0), 0);
        assert_eq!(trim_goal(0, 1 << 20, true), 0);
    }

    #[test]
    fn a_larger_pool_is_filled_by_what_the_title_gives_back_and_not_ahead() {
        let gib = 1u64 << 30;
        assert_eq!(ahead(2 * gib), 512 << 20);
        assert_eq!(ahead(128 << 20), 128 << 20);
        assert_eq!(trim_limit(576 << 20), 640 << 20);
        assert_eq!(trim_limit(2 * gib), 2 * gib);
    }

    #[test]
    fn a_pool_far_past_its_limit_goes_back_in_steps_and_at_once_when_nothing_may_stay() {
        let gib = 1u64 << 30;
        let limit = trim_limit(128 << 20);
        assert_eq!(trim_goal(limit, 2 * gib, true), 2 * gib - TRIM_AT_ONCE);
        assert_eq!(trim_goal(limit, 200 << 20, true), 144 << 20);
        assert_eq!(trim_goal(limit, 2 * gib, false), 144 << 20);
        assert_eq!(trim_goal(0, 2 * gib, true), 0);
    }

    #[test]
    fn the_stock_starts_at_a_quarter_and_doubles_once_after_a_burst() {
        let cap = 512u64 << 20;
        let mut stock = Stock::new();
        assert_eq!(stock.goal(cap, 0), cap / 4);
        assert_eq!(stock.goal(cap, cap / 4), cap / 4);
        assert_eq!(stock.goal(cap, cap / 8), cap / 2);
        assert_eq!(stock.goal(cap, 0), cap / 2);
    }

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert!(on_of(None));
        assert!(on_of(Some("1")));
        assert!(!on_of(Some("0")));
    }
}
