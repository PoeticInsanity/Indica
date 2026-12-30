use super::{CATEGORIES, PAGE, Title};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) mod live;

pub const WORDS: [&str; 3] = ["game", "reduced", "auto"];
pub const ENV: &str = "COROQ_TEXTURE_BUDGET";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Game,
    Reduced,
    Auto,
}

impl Mode {
    pub fn parse(value: &str) -> Self {
        match WORDS
            .iter()
            .position(|word| value.trim().eq_ignore_ascii_case(word))
        {
            Some(1) => Self::Reduced,
            Some(2) => Self::Auto,
            _ => Self::Game,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Game => WORDS[0],
            Self::Reduced => WORDS[1],
            Self::Auto => WORDS[2],
        }
    }

    fn target(self, dedicated: u64, process: u64, automatic: bool, third: bool) -> u64 {
        if self == Self::Game || (self == Self::Auto && !recommended(dedicated)) {
            return 0;
        }
        let available = dedicated.min(process);
        if self == Self::Auto && automatic && !third && available != 0 {
            pages(available.saturating_sub(2560 << 20).max(2500 << 20))
        } else if self == Self::Auto && third && half_on() {
            pages(half_target(dedicated, process, half_floor_on()))
        } else {
            pages(available / 3)
        }
    }
}

const HALF_MOST: u64 = 3600 << 20;

const HALF_FLOOR_MOST: u64 = 1536 << 20;

fn half_target(dedicated: u64, process: u64, floored: bool) -> u64 {
    let available = dedicated.min(process);
    let floor = if floored && process != 0 { (dedicated / 4).min(HALF_FLOOR_MOST) } else { 0 };
    (available / 2).max(floor).min(HALF_MOST)
}

fn half_floor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_STREAM_HALF_FLOOR").ok().as_deref());
        tracing::info!(
            on,
            "texture streaming: the small card's automatic target {} (COROQ_STREAM_HALF_FLOOR)",
            if on {
                "is at least a quarter of the card, at most 1536 MB, when the process budget is low at the start"
            } else {
                "follows the process budget alone"
            }
        );
        on
    })
}

const CATEGORY_FLOOR: u64 = 16 << 20;

const SMALL_CATEGORY: u64 = 64 << 20;

fn half_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_STREAM_HALF").ok().as_deref());
        tracing::info!(
            on,
            "texture streaming: the small card's automatic target {} (COROQ_STREAM_HALF)",
            if on {
                "is half the card under 10 GiB, at most 3600 MB, so the categories stay scaled below a Series S pool"
            } else {
                "is a third of the card under 10 GiB, as before"
            }
        );
        on
    })
}

fn category_floor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_STREAM_CATEGORY_FLOOR").ok().as_deref());
        tracing::info!(
            on,
            floor_mb = CATEGORY_FLOOR >> 20,
            "texture streaming: lowered category budgets {} (COROQ_STREAM_CATEGORY_FLOOR)",
            if on {
                "keep the small categories whole and the others at least the floor, the rest of the target shared by \
                 the larger ones in their ratio"
            } else {
                "all scale in the target's ratio to the pool, as before"
            }
        );
        on
    })
}

fn small_categories_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = switch_on(std::env::var("COROQ_STREAM_SMALL_CATEGORIES").ok().as_deref());
        tracing::info!(
            on,
            small_mb = SMALL_CATEGORY >> 20,
            "texture streaming: lowered category budgets {} (COROQ_STREAM_SMALL_CATEGORIES)",
            if on {
                "keep every category of 64 MiB or less whole and lower the larger ones in the pool's ratio, further \
                 only where the kept ones would pass the lowered pool"
            } else {
                "follow COROQ_STREAM_CATEGORY_FLOOR"
            }
        );
        on
    })
}

fn switch_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

static SETTING: OnceLock<Mode> = OnceLock::new();
static APPLIED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn chosen_word() -> Option<&'static str> {
    SETTING.get().map(|mode| mode.word())
}

pub(crate) fn applied_mib() -> u64 {
    APPLIED.load(Relaxed) >> 20
}

pub fn set_startup(mode: Mode) {
    let _ = SETTING.set(mode);
}

pub fn forced() -> Option<Mode> {
    std::env::var_os(ENV).map(|s| Mode::parse(&s.to_string_lossy()))
}

pub(super) fn chosen_reduced() -> bool {
    forced().or(SETTING.get().copied()) == Some(Mode::Reduced)
}

fn recommended(bytes: u64) -> bool {
    (1..crate::memory::card_budget::CAP_UNDER).contains(&bytes)
}

fn pages(bytes: u64) -> u64 {
    bytes / PAGE as u64 * PAGE as u64
}

fn scaled(category: u64, target: u64, pool: u64) -> u64 {
    if target >= pool {
        return category;
    }
    pages((u128::from(category) * u128::from(target) / u128::from(pool)) as u64)
}

pub(super) fn scale_all(categories: &[u64; CATEGORIES], target: u64, pool: u64) -> [u64; CATEGORIES] {
    if target >= pool {
        return *categories;
    }
    if small_categories_on() {
        return keep_small(categories, target, pool);
    }
    if !category_floor_on() {
        return categories.map(|c| scaled(c, target, pool));
    }
    scale_with_floor(categories, target, pool)
}

fn keep_small(categories: &[u64; CATEGORIES], target: u64, pool: u64) -> [u64; CATEGORIES] {
    let ratio = |c: u64, to: u64, from: u64| (u128::from(c) * u128::from(to) / u128::from(from)) as u64;
    let sum = |small: bool| {
        categories
            .iter()
            .filter(|&&c| (c <= SMALL_CATEGORY) == small)
            .fold(0u64, |s, &c| s.saturating_add(c))
    };
    let (kept, large) = (sum(true), sum(false));
    if pool == 0 || target >= pool {
        return *categories;
    }
    if kept > target {
        return categories.map(|c| pages(ratio(c, target, pool)));
    }
    let (to, from) = if ratio(large, target, pool) <= target - kept {
        (target, pool)
    } else {
        (target - kept, large)
    };
    categories.map(|c| if c <= SMALL_CATEGORY { c } else { pages(ratio(c, to, from)) })
}

fn scale_with_floor(categories: &[u64; CATEGORIES], target: u64, pool: u64) -> [u64; CATEGORIES] {
    let protected: u64 = categories.iter().filter(|&&c| c <= CATEGORY_FLOOR).sum();
    let remaining = u128::from(target.saturating_sub(protected));
    let base = u128::from(pool.saturating_sub(protected).max(1));
    categories.map(|c| {
        if c <= CATEGORY_FLOOR {
            c
        } else {
            pages((u128::from(c) * remaining / base) as u64).max(CATEGORY_FLOOR)
        }
    })
}

fn third_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| third_asked(std::env::var("COROQ_STREAM_THIRD").ok().as_deref()))
}

fn third_asked(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn card_size(dedicated: u64, limit: u64, third: bool) -> u64 {
    if third && limit != 0 && dedicated != 0 { dedicated.min(limit) } else { dedicated }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Parts {
    mode: Mode,
    rule: u64,
    launch: u64,
    cap: u64,
}

impl Parts {
    fn at_the_start(&self) -> u64 {
        lower(lower(self.launch, self.rule), self.cap)
    }
}

fn parts(
    mode: Option<Mode>,
    automatic: bool,
    third: bool,
    dedicated: u64,
    process: u64,
    asked: u64,
) -> Parts {
    let mode = mode.unwrap_or(if automatic { Mode::Auto } else { Mode::Game });
    let rule = mode.target(dedicated, process, automatic, third);
    if asked != 0 && (third || (automatic && recommended(dedicated))) {
        Parts {
            mode,
            rule,
            launch: asked,
            cap: 0,
        }
    } else {
        Parts {
            mode,
            rule,
            launch: 0,
            cap: asked,
        }
    }
}

fn lower(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, x) | (x, 0) => x,
        (a, b) => a.min(b),
    }
}

fn effective(target: u64, pool: u64) -> u64 {
    if target > 0 && target < pool {
        target
    } else {
        pool
    }
}

fn live_split(p: Parts, pool: u64, live: bool) -> (u64, Option<u64>) {
    let all = lower(p.launch, p.rule);
    if !live || p.rule == 0 {
        return (all, None);
    }
    let start = effective(p.launch, pool);
    let held = effective(all, pool);
    if held >= start {
        (all, None)
    } else {
        (p.launch, Some(held))
    }
}

fn held_fit(held: u64, start: u64, pool: u64) -> u64 {
    let start = effective(start, pool);
    if start == 0 {
        return 0;
    }
    ((u128::from(held) * u128::from(pool) / u128::from(start)) as u64).min(pool) & !0xFFFF
}

fn refill(start: &[u64; CATEGORIES], fit: u64, pool: u64) -> u64 {
    let under: u64 = scale_all(start, fit, pool).iter().sum();
    start.iter().sum::<u64>().saturating_sub(under)
}

fn parts_now(process: impl FnOnce() -> u64, asked: u64) -> (Parts, u64, u64) {
    let automatic = std::env::var("COROQ_SMALL_CARD_STREAM")
        .ok()
        .is_none_or(|s| s.trim() != "0");
    let third = third_on();
    let choice = forced().or(SETTING.get().copied());
    let (dedicated, process) = if !automatic && choice.unwrap_or_default() == Mode::Game {
        (0, 0)
    } else {
        let limit = crate::memory::card_budget::requested();
        (card_size(crate::memory::ballast::effective_size(), limit, third), process())
    };
    (parts(choice, automatic, third, dedicated, process, asked), dedicated, process)
}

pub(super) fn target_at_the_start(process: u64, asked: u64) -> u64 {
    parts_now(|| process, asked).0.at_the_start()
}

#[cfg(test)]
pub(super) fn target_on_a_card(dedicated: u64, process: u64) -> u64 {
    parts(None, true, true, dedicated, process, 0).at_the_start()
}

pub(super) fn apply(title: &Title, asked: u64) {
    let third = third_on();
    let choice = forced().or(SETTING.get().copied());
    let system = || crate::memory::card_budget::figures().map_or(0, |f| f.system);
    let (p, dedicated, process) = parts_now(system, asked);
    let mode = p.mode;
    super::lower_budget(p.cap);
    let pool_now = unsafe { (title.budget as *const u64).read_volatile() };
    let live = live::on() && choice.is_none();
    let (target, held) = live_split(p, pool_now, live);
    let (pool, before, after) = unsafe {
        apply_categories(
            title.budget as *const u64,
            title.categories as *mut u64,
            target,
        )
    };
    let applied = held.map_or(target, |h| lower(target, h));
    APPLIED.store(if applied > 0 && applied < pool { applied } else { 0 }, Relaxed);
    if let Some(fit) = held.map(|h| held_fit(h, target, pool)) {
        live::hold(fit, refill(&after, fit, pool));
    }
    tracing::info!(
        mode = mode.word(),
        third,
        live,
        pool,
        target,
        held = held.unwrap_or(0),
        dedicated,
        process,
        ?before,
        ?after,
        "texture streaming budgets (bytes; COROQ_STREAM_THIRD: a share of the card under 10 GiB (half, at most \
         3600 MB, with COROQ_STREAM_HALF; a third without), the launch's target on the categories alone, on unless \
         0; COROQ_STREAM_THIRD_LIVE: the small card's target held until the card's use stays past the system's \
         budget, on unless 0)"
    );
}

unsafe fn apply_categories(
    reserve: *const u64,
    categories: *mut u64,
    target: u64,
) -> (u64, [u64; CATEGORIES], [u64; CATEGORIES]) {
    let pool = unsafe { reserve.read_volatile() };
    let before = std::array::from_fn(|i| unsafe { categories.add(i).read_volatile() });
    let mut after = before;
    if target > 0 && target < pool {
        after = scale_all(&before, target, pool);
        for (i, &value) in after.iter().enumerate() {
            unsafe { categories.add(i).write_volatile(value) };
        }
    }
    (pool, before, after)
}

#[cfg(test)]
mod small_tests;

#[cfg(test)]
mod floor_tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn small_categories_are_kept_and_the_rest_share_the_remaining_target() {
        let categories = [3984, 1992, 16, 8, 0, 0, 0, 0, 0, 0].map(|mb| mb * MIB);
        let target = 3600 * MIB;
        let scaled = scale_with_floor(&categories, target, 6000 * MIB);
        let remaining = target - 24 * MIB;
        assert_eq!(scaled[0], pages(remaining * 3984 / 5976));
        assert_eq!(scaled[1], pages(remaining * 1992 / 5976));
        assert_eq!(scaled[2..], [16 * MIB, 8 * MIB, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_target_below_the_protected_sum_cannot_erase_categories() {
        let categories = [1029, 17, 16, 8, 1, 0, 0, 0, 0, 0].map(|mb| mb * MIB);
        let scaled = scale_with_floor(&categories, 20 * MIB, 3977 * MIB);
        assert_eq!(scaled, [16, 16, 16, 8, 1, 0, 0, 0, 0, 0].map(|mb| mb * MIB));
    }

    #[test]
    fn a_low_process_budget_is_floored_at_a_quarter_of_the_card() {
        assert_eq!(half_target(8 << 30, 1 << 30, true), 1536 * MIB);
        assert_eq!(half_target(4 << 30, 1 << 30, true), 1 << 30);
        assert_eq!(half_target(6 << 30, 2 << 30, true), 1536 * MIB);
        assert_eq!(half_target(8 << 30, 1 << 30, false), 512 * MIB);
        assert_eq!(half_target(8 << 30, 0, true), 0);
        assert_eq!(half_target(8 << 30, 8 << 30, true), 3600 * MIB);
    }

    #[test]
    fn half_of_a_small_card_is_capped_under_the_console_pool() {
        assert_eq!(pages(((7200 * MIB) / 2).min(HALF_MOST)), 3600 * MIB);
        assert_eq!(pages(((6629 * MIB) / 2).min(HALF_MOST)), 3314 * MIB + MIB / 2);
        assert_eq!(pages(((6000 * MIB) / 2).min(HALF_MOST)), 3000 * MIB);
    }
}
