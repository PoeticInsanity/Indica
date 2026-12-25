mod door;
#[cfg(test)]
mod imitation;
pub(super) mod opening;
mod place;
mod policy;
mod seat;
mod systems;
mod worker_events;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use coroq_game::hooks::{JobStep, JobWaits};
use coroq_hle::diag::frame_chain;
use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressSingle};

static EVENT_WAIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_SYSDEP_WAKE: AtomicUsize = AtomicUsize::new(0);
static SYSDEP_FUTEX_READY: AtomicBool = AtomicBool::new(false);
static TITLE: AtomicUsize = AtomicUsize::new(0);
static LOOP_PIECE: AtomicUsize = AtomicUsize::new(0);
const SYSDEP_WAIT_TIMEOUT_MS: u32 = 50;
const ROOM_FROM: usize = 16;

fn job_futex_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("COROQ_JOB_FUTEX").ok().as_deref().map(str::trim),
            Some("0" | "false" | "off" | "no")
        )
    })
}

struct WakeCounters {
    published: AtomicU64,
    extras: AtomicU64,
    failed: AtomicU64,
    signals: AtomicU64,
}

fn note_wake_counts(stats: policy::WakeStats, signals: u64) {
    static COUNTERS: WakeCounters = WakeCounters {
        published: AtomicU64::new(0),
        extras: AtomicU64::new(0),
        failed: AtomicU64::new(0),
        signals: AtomicU64::new(0),
    };
    use Ordering::Relaxed;
    let c = &COUNTERS;
    if stats.published != 0 {
        c.published.fetch_add(stats.published as u64, Relaxed);
    }
    if stats.extra != 0 {
        c.extras.fetch_add(stats.extra.into(), Relaxed);
    }
    if stats.failed != 0 {
        c.failed.fetch_add(stats.failed.into(), Relaxed);
    }
    if signals != 0 {
        let total = c.signals.fetch_add(signals, Relaxed) + signals;
        if (total - signals) / 4096 != total / 4096 {
            tracing::info!(
                signals = total,
                published = c.published.load(Relaxed),
                extras = c.extras.load(Relaxed),
                failed_cas = c.failed.load(Relaxed),
                "SysDependency exact wakes on pool 0"
            );
        }
    }
}

extern "system" fn sysdep_wake_workers(pool: usize, count: i32) {
    if !job_futex_enabled() || !SYSDEP_FUTEX_READY.load(Ordering::Acquire) || pool == 0 {
        let orig: extern "system" fn(usize, i32) =
            unsafe { std::mem::transmute(ORIG_SYSDEP_WAKE.load(Ordering::Acquire)) };
        orig(pool, count);
        return;
    }
    unsafe { wake_workers(pool, count) };
}

unsafe fn wake_workers(pool: usize, count: i32) -> u64 {
    unsafe {
        let n = ((pool + 0x14) as *const u32).read() as usize;
        if n == 0 {
            return 0;
        }
        let slots = (pool as *const usize).read();
        if slots == 0 {
            return 0;
        }
        let slot = |i: usize| slots + i * 0x40;
        let word = |i| &*((slot(i) + 0x10) as *const AtomicU32);
        let mut signals = 0;
        if policy::exact_wake_enabled() && n <= 64 {
            use policy::QueueWake;
            let queue = policy::queue_wake();
            let main = queue != QueueWake::Off && ((pool + 0x10) as *const u32).read_unaligned() == 0;
            if let Some(stats) = policy::wake_exact_first(
                n,
                count,
                door::of(pool).map_or(0, door::Door::standing),
                if main { queue } else { QueueWake::Off },
                false,
                word,
                |i| signals += u64::from(worker_events::notify_claim(slot(i), word(i))),
                |limit| policy::published_prefix(pool, limit),
            ) {
                if main && stats.sleepers > 0 {
                    note_wake_counts(stats, signals);
                }
                return signals;
            }
        }
        fallback_wake(n, count, worker_events::active(), word, |i| {
            signals += u64::from(worker_events::notify_claim(slot(i), word(i)));
        });
        signals
    }
}

fn fallback_wake<'a>(
    n: usize,
    ask: i32,
    event: bool,
    word: impl Fn(usize) -> &'a AtomicU32,
    mut notify: impl FnMut(usize),
) {
    let mut need = i64::from(ask).min(n as i64);
    std::sync::atomic::fence(Ordering::SeqCst);
    for i in 0..n {
        need -= i64::from(word(i).load(if event { Ordering::SeqCst } else { Ordering::Acquire }));
    }
    for i in 0..n {
        if need <= 0 {
            break;
        }
        let a = word(i);
        if a.load(if event { Ordering::SeqCst } else { Ordering::Relaxed }) == 0
            && a.compare_exchange(0, 1, Ordering::SeqCst, Ordering::Relaxed).is_ok()
        {
            notify(i);
            need -= 1;
        }
    }
}

extern "system" fn sysdep_worker_wait(slot: usize) {
    seat::settle(slot);
    place::settle(slot);
    if !job_futex_enabled() {
        unsafe {
            let ev = ((slot + 0x18) as *const usize).read();
            let wait_fn: extern "system" fn(usize) = std::mem::transmute(EVENT_WAIT.load(Ordering::Relaxed));
            wait_fn(ev);
        }
        return;
    }
    unsafe { wait_for_a_job(slot, policy::sysdep_spin_iters(), door::rule()) }
}

unsafe fn wait_for_a_job(slot: usize, spins: u32, door: Option<door::Rule>) {
    unsafe {
        let awake = &*((slot + 0x10) as *const AtomicU32);
        for _ in 0..spins {
            if awake.load(Ordering::Acquire) != 0 {
                return;
            }
            std::hint::spin_loop();
        }
        let parked = frame_chain::mark();
        if door.is_some_and(|rule| door::wait(slot, rule, awake)) || worker_events::park_if_registered(slot, awake) {
            frame_chain::parked(parked, slot as u64);
            return;
        }
        if policy::linked_recheck_enabled() && policy::linked_job_waiting(slot) {
            awake.store(1, Ordering::SeqCst);
            policy::note_linked_recheck_hit();
            return;
        }
        let zero: u32 = 0;
        let _ = WaitOnAddress(
            (awake as *const AtomicU32).cast(),
            (&zero as *const u32).cast(),
            4,
            SYSDEP_WAIT_TIMEOUT_MS,
        );
        frame_chain::parked(parked, slot as u64);
    }
}

extern "system" fn run_job(job: usize) -> usize {
    type Run = extern "system" fn(usize) -> usize;
    let run = unsafe { (job as *const usize).read() };
    let from = frame_chain::mark();
    let result = unsafe { std::mem::transmute::<usize, Run>(run) }(job);
    frame_chain::job_ran(from, in_title(run));
    result
}

type Step = extern "system" fn(usize, usize) -> usize;

extern "system" fn run_step(state: usize, step: usize, function: *const usize) -> usize {
    timed(state, function, |run| unsafe { std::mem::transmute::<usize, Step>(run) }(state, step))
}

extern "system" fn run_system(state: usize, step: usize, function: *const usize) -> usize {
    timed(state, function, |run| {
        systems::run(run, state, step, || unsafe { std::mem::transmute::<usize, Step>(run) }(state, step))
    })
}

fn timed(state: usize, function: *const usize, run_it: impl FnOnce(usize) -> usize) -> usize {
    let run = unsafe { function.read() };
    let named = unsafe { what_runs(run, state, LOOP_PIECE.load(Ordering::Relaxed)) };
    let from = frame_chain::mark();
    let result = run_it(run);
    frame_chain::step_ran(from, in_title(named));
    result
}

unsafe fn what_runs(run: usize, state: usize, loop_piece: usize) -> usize {
    if run == loop_piece { unsafe { (state as *const [usize; 2]).read()[1] } } else { run }
}

fn in_title(function: usize) -> u32 {
    function.wrapping_sub(TITLE.load(Ordering::Relaxed)) as u32
}

fn jump(first: &[u8], to: *const ()) -> Vec<u8> {
    let mut stub = first.to_vec();
    stub.extend([0xFF, 0x25, 0, 0, 0, 0]);
    stub.extend((to as u64).to_le_bytes());
    stub
}

fn step_stub(step: &JobStep, to: *const ()) -> Vec<u8> {
    let function_in_r8 = [&[0x4C, 0x8D, step.call[1] & 0xC7], &step.call[2..]].concat();
    jump(&[step.arguments, &function_in_r8].concat(), to)
}

pub(crate) fn install(hash: &str, base: usize, image: &coroq_image::Image) {
    let Some(sites) = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.job_waits) else {
        tracing::warn!("hook: none for this build (SysDependency waits): the title's events stay");
        return;
    };
    policy::start();
    worker_events::init(true);
    EVENT_WAIT.store(base + sites.event_wait, Ordering::Release);
    let stub = jump(&[0x48, 0x89, 0xF1], sysdep_worker_wait as *const ());
    unsafe {
        if let Err(e) = coroq_loader::detour(
            base + sites.wake.rva,
            sites.wake.entry,
            sites.wake.rip_relative,
            sysdep_wake_workers as *const () as usize,
            &ORIG_SYSDEP_WAKE,
        ) {
            tracing::warn!("SysDependency futex: wake detour not placed: {e}");
            return;
        }
        super::fence_wait::title_code_patched(sites.wake.rva, sites.wake.entry.len());
        if let Err(e) = coroq_loader::call_stub(base + sites.sleep_rva, sites.sleep, &stub) {
            tracing::warn!("SysDependency futex: wait stub not placed: {e}");
            return;
        }
        super::fence_wait::title_code_patched(sites.sleep_rva, sites.sleep.len());
    }
    place_steps(base, &sites, image);
    SYSDEP_FUTEX_READY.store(true, Ordering::Release);
    tracing::info!(
        enabled = job_futex_enabled(),
        "SysDependency futex: installed (COROQ_JOB_FUTEX=0: the title's events, as before)"
    );
}

fn place_steps(base: usize, sites: &JobWaits, image: &coroq_image::Image) {
    TITLE.store(base, Ordering::Release);
    LOOP_PIECE.store(base + sites.loop_piece, Ordering::Release);
    let place = |rva: usize, code: &[u8], stub: &[u8]| {
        unsafe { coroq_loader::call_stub(base + rva, code, stub) }
            .inspect(|()| super::fence_wait::title_code_patched(rva, code.len()))
            .inspect_err(|e| tracing::warn!("hook: the title's own code runs its jobs (title+{rva:#x}): {e}"))
            .is_ok()
    };
    let place_step = |step: &JobStep, to: *const ()| {
        place(step.rva, &[step.arguments, step.call].concat(), &step_stub(step, to))
    };
    let ahead = systems::asked() && place_step(&sites.steps[sites.system_step], run_system as *const ());
    if let (true, Some(code)) = (ahead, image.sections.iter().find(|section| section.name == ".text")) {
        let start = base + code.rva as usize;
        systems::start(start..start + code.virtual_size as usize);
    }
    let Some(us) = frame_chain::least_job_named_us() else { return };
    if !place(sites.run_rva, sites.run, &jump(&[0x48, 0x89, 0xD9], run_job as *const ())) {
        return;
    }
    let placed = |k: usize| ahead && k == sites.system_step;
    let steps = sites.steps.iter().enumerate().filter(|(k, step)| placed(*k) || place_step(step, run_step as *const ()));
    tracing::info!(
        steps = steps.count(),
        "frame chain: the file names each of the title's jobs of {us} us or more by its function, and counts the others; \
         a line \"step\" names each system and each piece of a loop they run, by what the loop does \
         (COROQ_FRAME_CHAIN_JOBS_US, 0: no job)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Job {
        run: extern "system" fn(usize) -> usize,
        seen: AtomicUsize,
    }

    extern "system" fn sees_itself(job: usize) -> usize {
        unsafe { &*(job as *const Job) }.seen.store(job, Ordering::Relaxed);
        0x1_0000_0001
    }

    #[test]
    fn a_job_runs_with_its_own_address_and_its_answer_comes_back() {
        let job = Job { run: sees_itself, seen: AtomicUsize::new(0) };
        let at = &raw const job as usize;
        assert_eq!(run_job(at), 0x1_0000_0001);
        assert_eq!(job.seen.load(Ordering::Relaxed), at);
    }

    #[test]
    fn a_stub_moves_the_object_and_jumps() {
        let stub = jump(&[0x48, 0x89, 0xD9], 0x1122_3344_5566_7788 as *const ());
        assert_eq!(stub, [0x48, 0x89, 0xD9, 0xFF, 0x25, 0, 0, 0, 0, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11]);
    }

    #[test]
    fn a_piece_of_a_loop_is_named_by_what_the_loop_does() {
        let state = [0x1000usize, 0x2000];
        let named = |run| unsafe { what_runs(run, state.as_ptr() as usize, 0x3000) };
        assert_eq!([0x3000, 0x3001, 0].map(named), [0x2000, 0x3001, 0]);
        assert_eq!(unsafe { what_runs(0x4000, 0, 0x3000) }, 0x4000, "the state of the others is not read");
    }

    static SEEN: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

    extern "system" fn tells_its_arguments(state: usize, step: usize) -> usize {
        SEEN[0].store(state, Ordering::Relaxed);
        SEEN[1].store(step, Ordering::Relaxed);
        state.rotate_left(32) ^ step
    }

    fn a_page_of_code(code: &[u8]) -> usize {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        let at = unsafe { VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        assert!(!at.is_null());
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at.cast(), code.len()) };
        at as usize
    }

    #[test]
    fn each_step_gets_the_same_arguments_and_gives_the_same_answer_through_the_engine() {
        const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
        const TWO_ARGUMENTS_TO_RBX_RSI_AND_RDI: &[u8] =
            &[0x53, 0x56, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCB, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD7];
        const BACK: &[u8] = &[0x48, 0x83, 0xC4, 0x20, 0x5F, 0x5E, 0x5B, 0xC3];
        let sites = coroq_game::hooks::find_build_hooks(IMAGE).and_then(|h| h.job_waits).unwrap();
        let steps = sites.steps;
        assert_eq!(steps.len(), 4);
        let mut object = [0usize; 32];
        for function in [0x30, 0x50, 0xB0] {
            object[function / 8] = tells_its_arguments as *const () as usize;
        }
        let object = object.as_ptr() as usize;
        let through: [(&JobStep, *const ()); 5] = [
            (&steps[0], run_step as *const ()),
            (&steps[1], run_step as *const ()),
            (&steps[2], run_step as *const ()),
            (&steps[3], run_step as *const ()),
            (&steps[sites.system_step], run_system as *const ()),
        ];
        for (step, to) in through {
            let site = [step.arguments, step.call].concat();
            let code = a_page_of_code(&[TWO_ARGUMENTS_TO_RBX_RSI_AND_RDI, &site, BACK].concat());
            let run = || {
                let run = unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize) -> usize>(code) };
                (run(object, 0x5E7), SEEN.each_ref().map(|seen| seen.swap(0, Ordering::Relaxed)))
            };
            let title_alone = run();
            let at = code + TWO_ARGUMENTS_TO_RBX_RSI_AND_RDI.len();
            unsafe { coroq_loader::call_stub(at, &site, &step_stub(step, to)) }.unwrap();
            assert_eq!(unsafe { (at as *const u8).read() }, 0xE8);
            assert_eq!(run(), title_alone, "title+{:#x}", step.rva);
            assert!(title_alone.1[0] - object < 0x30 && title_alone.1[0] % 16 == 0 && title_alone.1[1] != 0);
        }
    }
}
