use super::*;
use crate::diag::long_send::{self, Call};

mod admission;
pub(crate) mod constants_kept;
mod deferred_record;
pub(crate) mod folded;
mod left_out;
pub(crate) mod notes;
mod rate;
mod recording;
mod root_arguments;
mod spent;
pub(crate) mod tally;
pub(super) use deferred_record::again;
pub(crate) use deferred_record::behind;
pub(crate) use deferred_record::beside_present;
pub(crate) use deferred_record::constant_rows;
pub(crate) use deferred_record::put_back;
pub(crate) use deferred_record::copy_rows;
pub(crate) use deferred_record::depth_first;
pub(crate) use deferred_record::draw_runs::report as report_draw_runs;
pub(crate) use deferred_record::first_bind;
pub(crate) use deferred_record::launch_runs::Begun;
pub(crate) use deferred_record::{Arg as RootView, TargetSet, helps, work_first};
pub(crate) use folded::Folded;
pub(crate) use recording::{Recording, work};
pub(crate) use root_arguments::RootArguments;

static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn asynchronous() -> bool {
    static ASYNC: OnceLock<bool> = OnceLock::new();
    *ASYNC.get_or_init(|| late() && chosen(std::env::var("COROQ_ASYNC_COMPUTE").ok().as_deref())) && !REFUSED.load(Ordering::Relaxed)
}

fn refuse(why: std::fmt::Arguments<'_>) {
    if asynchronous() {
        REFUSED.store(true, Ordering::Relaxed);
        tracing::warn!("async compute: {why}; the title's compute lists run as graphics lists");
    }
}

pub(super) fn made(device: &ID3D12Device, owner: &mut ID3D12CommandQueue) -> Option<ComputeQueue> {
    if !enabled() {
        return None;
    }
    let mut queue = match ComputeQueue::new(device) {
        Ok(queue) => queue,
        Err(e) => {
            tracing::warn!(error = %e, "native compute queue unavailable");
            refuse(format_args!("no compute queue"));
            return None;
        }
    };
    if asynchronous() && !super::capabilities::writes_on_compute_lists(device) {
        refuse(format_args!("the card writes no words from a compute list"));
    }
    if asynchronous() {
        queue.own_timeline(owner);
        tracing::info!("guest compute timeline on COMPUTE, DIRECT fallback");
    }
    Some(queue)
}

pub(super) fn takes_compute_lists(queue: usize) -> bool {
    queue == crate::submission::queue::host_queues::COMPUTE && asynchronous()
}

pub(crate) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        asynchronous() || chosen(std::env::var("COROQ_COMPUTE_QUEUE").ok().as_deref())
    })
}

fn chosen(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

static LAST_COMPUTE_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
static PRELUDE_SPLITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(super) fn submitted(queue: usize) {
    if queue == crate::submission::queue::host_queues::COMPUTE {
        LAST_COMPUTE_FRAME.store(crate::submission::frame::current(), Ordering::Relaxed);
    }
}

fn recent_compute(frame: u64, last: u64) -> bool {
    frame.checked_sub(last).is_some_and(|age| age <= 4)
}

pub(crate) fn in_use() -> bool {
    asynchronous() || recent_compute(crate::submission::frame::current(), LAST_COMPUTE_FRAME.load(Ordering::Relaxed))
}

fn prelude_split_wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(super) fn split_async_prelude() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = prelude_split_wanted(std::env::var("COROQ_ASYNC_PRELUDE_SPLIT").ok().as_deref());
        let on = asynchronous() && asked;
        if asynchronous() {
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "async compute: a graphics submission's prologue sends end a group of their own while the compute \
                 queue ran in the last 4 frames, its wait for them no longer covering the title's lists \
                 (COROQ_ASYNC_PRELUDE_SPLIT=0: the whole batch, as before)"
            );
        }
        on
    }) && recent_compute(crate::submission::frame::current(), LAST_COMPUTE_FRAME.load(Ordering::Relaxed))
}

pub(super) fn prelude_split() {
    PRELUDE_SPLITS.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn take_prelude_splits() -> u64 {
    PRELUDE_SPLITS.swap(0, Ordering::Relaxed)
}

#[test]
fn async_prelude_requires_recent_compute() {
    assert!(!recent_compute(0, u64::MAX));
    assert!(recent_compute(0, 0));
    assert!(recent_compute(12, 8));
    assert!(!recent_compute(13, 8));
    assert!(prelude_split_wanted(None));
    assert!(prelude_split_wanted(Some("1")));
    assert!(!prelude_split_wanted(Some(" Off ")));
}

pub(super) struct ComputeQueue {
    queue: ID3D12CommandQueue,
    auxiliary_type: D3D12_COMMAND_LIST_TYPE,
    incoming: ID3D12Fence,
    outgoing: ID3D12Fence,
    serial: Mutex<u64>,
}

impl ComputeQueue {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        unsafe {
            Ok(Self {
                queue: device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                    ..Default::default()
                })?,
                auxiliary_type: D3D12_COMMAND_LIST_TYPE_COMPUTE,
                incoming: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                outgoing: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                serial: Mutex::new(0),
            })
        }
    }

    fn own_timeline(&mut self, owner: &mut ID3D12CommandQueue) {
        std::mem::swap(owner, &mut self.queue);
        self.auxiliary_type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    }

    pub(super) unsafe fn execute(
        &self,
        owner: &ID3D12CommandQueue,
        lists: &[Option<ID3D12CommandList>],
    ) -> windows::core::Result<()> {
        let auxiliary = |l: &Option<ID3D12CommandList>| {
            l.as_ref()
                .is_some_and(|l| unsafe { l.GetType() } == self.auxiliary_type)
        };
        let mut serial = self.serial.lock().unwrap_or_else(|e| e.into_inner());
        for run in lists.chunk_by(|a, b| auxiliary(a) == auxiliary(b)) {
            tally::sent(!auxiliary(&run[0]), run.len());
            if auxiliary(&run[0]) {
                *serial = serial.checked_add(1).expect("compute fence exhausted");
                let value = *serial;
                unsafe {
                    {
                        let _long = long_send::inside(Call::Signal, "compute", "before the list", 0);
                        owner.Signal(&self.incoming, value)?;
                        self.queue.Wait(&self.incoming, value)?;
                    }
                    crate::host::queue_lock::serial(|| {
                        let _long = long_send::inside(Call::Execute, "compute", "beside the graphics queue", run.len());
                        self.queue.ExecuteCommandLists(run);
                    });
                    let _long = long_send::inside(Call::Signal, "compute", "after the list", 0);
                    self.queue.Signal(&self.outgoing, value)?;
                    owner.Wait(&self.outgoing, value)?;
                }
                super::queue_trail::wait(owner, &self.outgoing, value);
            } else {
                crate::host::queue_lock::serial(|| {
                    let _long = long_send::inside(Call::Execute, "compute", "its own", run.len());
                    unsafe { owner.ExecuteCommandLists(run) }
                });
            }
        }
        Ok(())
    }
}

pub(super) fn select_groups<T: Clone>(
    lists: &mut [Option<T>],
    ends: &[usize],
    mut candidates: &[(usize, T)],
) {
    if candidates.is_empty() {
        return;
    }
    let mut start = 0;
    for end in ends.iter().copied().chain(std::iter::once(lists.len())) {
        let (group, rest) = candidates.split_at(candidates.partition_point(|(at, _)| *at < end));
        if group.len() == end - start {
            for (at, native) in group {
                lists[*at] = Some(native.clone());
            }
        }
        candidates = rest;
        start = end;
    }
}

const ROOT_BUFFERS: windows::core::GUID =
    windows::core::GUID::from_u128(0x0ccbdd6a_40a1_4928_b8dc_32ef55f47668);

fn heap_independent(pso: &ID3D12PipelineState) -> bool {
    let mut tag = 0u32;
    let mut len = std::mem::size_of_val(&tag) as u32;
    unsafe { pso.GetPrivateData(&ROOT_BUFFERS, &mut len, Some((&raw mut tag).cast())) }.is_ok()
        && tag == 1
}

pub(crate) unsafe fn note_shader(pso: &ID3D12PipelineState, cs: &D3D12_SHADER_BYTECODE) {
    if !enabled() || cs.pShaderBytecode.is_null() || cs.BytecodeLength == 0 {
        return;
    }
    let bytes =
        unsafe { std::slice::from_raw_parts(cs.pShaderBytecode.cast::<u8>(), cs.BytecodeLength) };
    let Ok(container) = coroq_shader::dxbc::Container::parse(bytes) else {
        return;
    };
    let features = container
        .parts
        .iter()
        .filter(|part| part.fourcc.0 == *b"SFI0")
        .map(|part| part.data);
    if admission::root_resources_only(features) {
        let tag = 1u32;
        let _ = unsafe {
            pso.SetPrivateData(
                &ROOT_BUFFERS,
                std::mem::size_of_val(&tag) as u32,
                Some((&raw const tag).cast()),
            )
        };
    }
}
