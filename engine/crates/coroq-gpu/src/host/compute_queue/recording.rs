use super::deferred_record::again::Own;
use super::deferred_record::behind;
use super::deferred_record::constant_rows;
use super::deferred_record::copy_rows::Copied;
use super::deferred_record::depth_first::Twins;
use super::deferred_record::{Chunk, Command, NativeSection, Stream};
use super::left_out::LeftOut;
use super::notes::Notes;
use super::rate::HostRate;
use super::spent::Spent;
use super::*;
use crate::host::arc::commands;
use crate::host::lists::KeptByList;
use crate::host::lists::finish::Trace;
use crate::submission::barriers::coalesce::{self, Held};
use crate::submission::barriers::origins::{self, Joins, Taken};
use crate::submission::barriers::structure_chain::{self, Access, Chain, Join};
use crate::submission::barriers::{GlobalBarrier, TextureBarrier};
use crate::submission::draw::reach::Touch;
use std::ops::Deref;
use std::panic::Location;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

pub(crate) mod work {
    pub(crate) const DRAW: u8 = 1;
    pub(crate) const COPY: u8 = 2;
    pub(crate) const BARRIER: u8 = 4;
    pub(crate) const OTHER: u8 = 8;
    pub(crate) const MARKS: u8 = 16;
}

pub(super) fn changes_contents(bits: u8) -> bool {
    bits & !work::BARRIER != 0
}

#[inline]
fn note_captured(lean: bool, work: &AtomicU8, unchanged: &AtomicBool, bits: u8) {
    if !lean {
        work.fetch_or(bits, Ordering::Release);
        if changes_contents(bits) {
            unchanged.store(false, Ordering::Relaxed);
        }
        return;
    }
    if work.load(Ordering::Relaxed) & bits != bits {
        work.fetch_or(bits, Ordering::Release);
    }
    if changes_contents(bits) && unchanged.load(Ordering::Relaxed) {
        unchanged.store(false, Ordering::Relaxed);
    }
}

#[inline]
fn invalidate(lean: bool, valid: &AtomicBool) {
    if !lean || valid.load(Ordering::Relaxed) {
        valid.store(false, Ordering::Relaxed);
    }
}

pub(super) struct KeepContents<'a>(Option<&'a AtomicBool>);

impl Drop for KeepContents<'_> {
    fn drop(&mut self) {
        if let Some(unchanged) = self.0 {
            unchanged.store(true, Ordering::Relaxed);
        }
    }
}

pub(crate) struct Recording<T> {
    native: T,
    seven: ID3D12GraphicsCommandList7,
    compute: bool,
    shared: Option<Arc<Candidate>>,
    stream: Option<Arc<Stream>>,
    work: Arc<AtomicU8>,
    unchanged: Arc<AtomicBool>,
    pub(in crate::host) finish: Option<Arc<Trace>>,
    mesh: Arc<MeshSlot>,
    pub(super) rate: Arc<HostRate>,
    pub(super) left_out: Arc<LeftOut>,
    pending: Arc<PendingBarriers>,
    notes: Arc<Notes>,
    pub(super) spent: Arc<Spent>,
}

#[derive(Default)]
pub(super) struct PendingBarriers {
    has: AtomicBool,
    held: Mutex<Pending>,
}

#[derive(Default)]
struct Pending {
    batch: Held,
    chain: Option<Chain>,
}

impl PendingBarriers {
    fn held(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn queue(&self, list: &ID3D12GraphicsCommandList7, globals: &[GlobalBarrier], textures: &[TextureBarrier]) {
        let mut held = self.held();
        held.chain = None;
        if !held.batch.merge(globals, textures) {
            held.batch.record(list);
            held.batch.clear();
            let taken = held.batch.merge(globals, textures);
            debug_assert!(taken, "an empty batch takes any call");
        }
        self.has.store(true, Ordering::Relaxed);
    }

    #[inline]
    fn has(&self) -> bool {
        self.has.load(Ordering::Relaxed)
    }

    #[inline]
    fn flush(&self, list: &ID3D12GraphicsCommandList7) {
        if self.has() {
            self.flush_held(list);
        }
    }

    #[cold]
    fn flush_held(&self, list: &ID3D12GraphicsCommandList7) {
        if !self.has.swap(false, Ordering::Relaxed) {
            return;
        }
        let mut held = self.held();
        held.batch.record(list);
        held.batch.clear();
        held.chain = None;
    }

    #[inline]
    fn flush_outside_chain(&self, list: &ID3D12GraphicsCommandList7) {
        if self.has() {
            self.flush_unchained(list);
        }
    }

    #[cold]
    fn flush_unchained(&self, list: &ID3D12GraphicsCommandList7) {
        let mut held = self.held();
        if held.chain.is_some() || !self.has.swap(false, Ordering::Relaxed) {
            return;
        }
        held.batch.record(list);
        held.batch.clear();
    }

    fn join_chain(&self, list: &ID3D12GraphicsCommandList7, top: bool, access: &Access) -> Join {
        let mut held = self.held();
        let join = match held.chain.as_mut() {
            Some(chain) if self.has() => chain.join(top, access),
            _ => Join::Alone,
        };
        if join != Join::Joined && self.has.swap(false, Ordering::Relaxed) {
            held.batch.record(list);
            held.batch.clear();
            held.chain = None;
        }
        join
    }

    fn defer_chain(&self, list: &ID3D12GraphicsCommandList7, top: bool, access: &Access) {
        let mut held = self.held();
        if self.has() {
            if let Some(chain) = held.chain.as_mut().filter(|c| c.top() == top) {
                chain.add(access);
                return;
            }
            if !held.batch.is_empty() {
                drop(held);
                structure_chain::tally::recorded_in_place();
                crate::submission::barriers::record_global(list, structure_chain::AFTER);
                return;
            }
        }
        held.batch.clear();
        let taken = held.batch.merge(&[structure_chain::AFTER], &[]);
        debug_assert!(taken, "an empty batch takes any call");
        held.chain = Some(Chain::new(top, access));
        self.has.store(true, Ordering::Relaxed);
        structure_chain::tally::begun();
    }

    fn take(&self) -> Option<Held> {
        self.has.swap(false, Ordering::Relaxed).then(|| {
            let mut held = self.held();
            held.chain = None;
            std::mem::take(&mut held.batch)
        })
    }

    fn discard(&self) {
        if self.has.swap(false, Ordering::Relaxed) {
            let mut held = self.held();
            held.batch.clear();
            held.chain = None;
        }
    }
}

#[derive(Default)]
pub(super) struct MeshSlot {
    bound: AtomicBool,
    last: Mutex<Option<ID3D12PipelineState>>,
}

unsafe impl Send for MeshSlot {}
unsafe impl Sync for MeshSlot {}

struct Candidate {
    device: ID3D12Device,
    valid: AtomicBool,
    begun: AtomicBool,
    commands: Mutex<Option<Commands>>,
}

struct Commands {
    list: ID3D12GraphicsCommandList,
    allocator: ID3D12CommandAllocator,
    dispatched: bool,
    phase: Phase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Recording,
    Closed,
    Reusable,
}

impl<T> Recording<T> {
    #[track_caller]
    pub(crate) fn require_direct(&self) {
        if !crate::submission::record_workers::wide()
            && let Some(stream) = &self.stream
        {
            stream.native(Location::caller());
        }
        if let Some(c) = &self.shared {
            c.valid.store(false, Ordering::Relaxed);
        }
    }

    pub(crate) fn notes(&self) -> &Notes {
        &self.notes
    }

    #[inline]
    pub(crate) fn on_compute(&self) -> bool {
        self.compute
    }

    #[track_caller]
    pub(super) fn here(&self) -> &T {
        self.park_mesh();
        self.direct_now(Location::caller());
        &self.native
    }

    #[track_caller]
    pub(crate) fn lifecycle(&self) -> &T {
        self.notes.unknown();
        self.contents_may_change();
        let site = Location::caller();
        if let Some(stream) = &self.stream {
            stream.native(site);
        }
        if let Some(c) = &self.shared {
            c.valid.store(false, Ordering::Relaxed);
        }
        &self.native
    }

    #[inline]
    pub(super) fn note_work(&self, bits: u8) {
        if changes_contents(bits) {
            self.contents_may_change();
        }
        if self.work.load(Ordering::Relaxed) & bits != bits {
            self.work.fetch_or(bits, Ordering::Release);
        }
    }

    #[inline]
    pub(crate) fn work_bits(&self) -> u8 {
        self.work.load(Ordering::Acquire)
    }

    pub(crate) fn marked(&self, marks: impl FnOnce()) {
        let before = self.work_bits();
        marks();
        if self.work_bits() != before {
            self.work.store(before | work::MARKS, Ordering::Release);
        }
    }

    pub(crate) fn mark_contents(&self) {
        self.unchanged.store(true, Ordering::Relaxed);
    }

    pub(crate) fn contents_unchanged(&self) -> bool {
        self.unchanged.load(Ordering::Relaxed)
    }

    #[inline]
    pub(crate) fn contents_may_change(&self) {
        if self.unchanged.load(Ordering::Relaxed) {
            self.unchanged.store(false, Ordering::Relaxed);
        }
    }

    pub(super) fn keep_contents(&self) -> KeepContents<'_> {
        KeepContents(self.contents_unchanged().then_some(&*self.unchanged))
    }

    fn direct_now(&self, site: &'static Location<'static>) {
        self.direct_prepare(site);
        self.pending.flush(&self.seven);
    }

    fn direct_prepare(&self, site: &'static Location<'static>) {
        if let Some(trace) = &self.finish {
            trace.native(site);
        }
        self.note_work(work::OTHER);
        if let Some(stream) = &self.stream {
            stream.native(site);
        }
        self.left_out.before_direct(&self.seven);
        if let Some(c) = &self.shared {
            c.valid.store(false, Ordering::Relaxed);
        }
    }

    pub(super) fn queue_barriers(
        &self,
        site: &'static Location<'static>,
        globals: &[GlobalBarrier],
        textures: &[TextureBarrier],
    ) {
        self.direct_prepare(site);
        self.pending.queue(&self.seven, globals, textures);
    }

    pub(super) fn capture_barriers(&self, wide: bool, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Taken {
        let Some(stream) = &self.stream else { return Taken::Refused };
        if wide && !crate::submission::record_workers::wide() {
            return Taken::Refused;
        }
        self.pending_into_stream();
        let taken = stream.takes_barriers(globals, textures);
        if taken == Taken::Refused {
            return taken;
        }
        self.work.fetch_or(work::BARRIER, Ordering::Release);
        if let Some(c) = &self.shared {
            c.valid.store(false, Ordering::Relaxed);
        }
        taken
    }

    fn pending_into_stream(&self) {
        if !self.pending.has() {
            return;
        }
        let Some(stream) = &self.stream else { return };
        if !stream.capturing() {
            return;
        }
        let Some(held) = self.pending.take() else { return };
        let mut held = Some(held);
        if stream.capture(|_| Command::Barriers(Box::new(held.take().expect("pending barriers")))) {
            self.work.fetch_or(work::BARRIER, Ordering::Release);
        } else if let Some(held) = held {
            held.record(&self.seven);
        }
    }

    pub(super) fn seven(&self, site: &'static Location<'static>) -> &ID3D12GraphicsCommandList7 {
        self.direct_now(site);
        &self.seven
    }

    pub(super) fn raw_kept(&self, site: &'static Location<'static>) -> &T {
        let _kept = self.keep_contents();
        self.direct_now(site);
        &self.native
    }

    pub(crate) fn names_pass(&self, ends: bool, name: Option<&[u8]>) {
        if !self.stream.as_ref().is_some_and(|stream| stream.capture_name(ends, name)) {
            crate::diag::card_time::named::turns(&self.seven, ends, name);
        }
    }

    #[track_caller]
    pub(crate) fn for_a_timestamp(&self) -> &T {
        self.notes.timestamp();
        self.set_apart()
    }

    #[track_caller]
    fn set_apart(&self) -> &T {
        self.park_mesh();
        self.shading_rate(0);
        self.leaves_nothing_out();
        self.direct_now(Location::caller());
        &self.native
    }

    #[track_caller]
    fn bind_kept(&self, pso: &ID3D12PipelineState) {
        if !self.capture_wide(|_| Command::OwnPipeline(pso.clone())) {
            let site = Location::caller();
            self.direct_now(site);
            super::deferred_record::first_bind::set(&self.seven, pso);
        }
    }

    pub(crate) fn mesh_bound(&self, pso: &ID3D12PipelineState) {
        if crate::host::mesh_park::on() {
            *self.mesh.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(pso.clone());
            self.mesh.bound.store(true, Ordering::Relaxed);
        }
    }

    #[track_caller]
    pub(crate) fn park_mesh(&self) {
        if !self.mesh.bound.load(Ordering::Relaxed) || !self.mesh.bound.swap(false, Ordering::Relaxed) {
            return;
        }
        let Some(park) = crate::host::mesh_park::pipeline(&self.seven) else { return };
        self.bind_kept(&park);
        crate::host::mesh_park::parked();
    }

    #[track_caller]
    pub(crate) fn mesh_ready(&self) {
        if !crate::host::mesh_park::on() || self.mesh.bound.load(Ordering::Relaxed) {
            return;
        }
        let last = self.mesh.last.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(pso) = last {
            self.spend(commands::MESH_PIPELINE);
            self.bind_kept(&pso);
            self.mesh.bound.store(true, Ordering::Relaxed);
            crate::host::mesh_park::bound_again();
        }
    }

    fn mesh_forgotten(&self) {
        self.mesh.bound.store(false, Ordering::Relaxed);
        *self.mesh.last.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    #[track_caller]
    pub(crate) fn native_section(&self) -> NativeSection<'_> {
        let section = self.enter_section(Location::caller());
        self.pending.flush(&self.seven);
        section
    }

    #[track_caller]
    pub(crate) fn structure_section(&self) -> NativeSection<'_> {
        let section = self.enter_section(Location::caller());
        self.pending.flush_outside_chain(&self.seven);
        section
    }

    #[track_caller]
    pub(crate) fn section_unless_in_packets(&self, in_packets: bool) -> Option<NativeSection<'_>> {
        let captures = || self.stream.as_ref().is_some_and(|stream| stream.capturing());
        if in_packets && crate::submission::record_workers::wide() && captures() {
            self.before_own_work();
            return None;
        }
        Some(self.native_section())
    }

    #[track_caller]
    fn before_own_work(&self) {
        self.notes.unknown();
        self.spend_besides(commands::SECTION);
        self.park_mesh();
        self.shading_rate(0);
        self.leaves_nothing_out();
    }

    fn enter_section(&self, site: &'static Location<'static>) -> NativeSection<'_> {
        self.before_own_work();
        if crate::submission::record_workers::wide() {
            NativeSection::enter(self.stream.as_ref(), site)
        } else {
            if let Some(stream) = &self.stream {
                stream.native(site);
            }
            NativeSection::enter(None, site)
        }
    }

    #[track_caller]
    pub(crate) fn external_section(&self) -> NativeSection<'_> {
        self.notes.unknown();
        self.spend_besides(commands::SECTION);
        self.park_mesh();
        self.shading_rate(0);
        self.leaves_nothing_out();
        if let Some(stream) = &self.stream
            && stream.capturing()
        {
            stream.mark_sensitive();
        }
        if crate::submission::record_workers::resume_after_external() {
            return self.native_section();
        }
        self.direct_now(Location::caller());
        NativeSection::enter(None, Location::caller())
    }

    #[track_caller]
    pub(crate) fn guard_sensitive(&self, written: impl IntoIterator<Item = *mut std::ffi::c_void>) {
        let Some(stream) = &self.stream else { return };
        if !crate::submission::record_workers::wide() || !stream.capturing() || !crate::submission::sensitive::any(written) {
            return;
        }
        if crate::submission::sensitive::finished_by_who_records() {
            stream.mark_sensitive();
            stream.native(Location::caller());
        } else {
            stream.mark_shown();
        }
    }

    pub(super) fn capture(&self, make: impl FnOnce(&mut Chunk) -> Command) -> bool {
        self.pending_into_stream();
        let (work, unchanged) = (&self.work, &self.unchanged);
        let captured = self.stream.as_ref().is_some_and(|s| {
            let lean = s.lean();
            s.capture(|chunk| {
                let command = make(chunk);
                self.left_out.before(chunk, &command);
                note_captured(lean, work, unchanged, command.work());
                command
            })
        });
        if captured && let Some(c) = &self.shared {
            invalidate(self.stream.as_ref().is_some_and(|s| s.lean()), &c.valid);
        }
        captured
    }

    pub(super) fn capture_wide(&self, make: impl FnOnce(&mut Chunk) -> Command) -> bool {
        self.stream.is_some() && crate::submission::record_workers::wide() && self.capture(make)
    }

    pub(super) fn goes_apart(&self, kind: u64) -> bool {
        !self.compute && self.stream.as_ref().is_some_and(|stream| stream.goes_apart(kind))
    }

    pub(in crate::host) fn was_written_past(&self) -> bool {
        self.stream.as_ref().is_some_and(|stream| stream.was_written_past())
    }

    pub(in crate::host) fn written_again(&self) -> Option<Arc<Own>> {
        self.stream.as_ref()?.written_again()
    }

    #[cfg(test)]
    pub(super) fn written_again_onto(&self, list: &ID3D12GraphicsCommandList7) -> super::deferred_record::again::Told {
        self.stream.as_ref().expect("packets").written_again_onto(list)
    }

    pub(super) fn capture_in_row(&self, copy: &Copied, after: GlobalBarrier) -> bool {
        let Some(stream) = self.stream.as_ref().filter(|_| !self.pending.has()) else { return false };
        if !stream.copy_joins(copy, after) {
            return false;
        }
        note_captured(stream.lean(), &self.work, &self.unchanged, work::COPY);
        if let Some(c) = &self.shared {
            invalidate(stream.lean(), &c.valid);
        }
        true
    }

    pub(super) fn row_begins(&self, copy: &Copied) {
        self.stream.iter().for_each(|stream| stream.copy_begins(copy));
    }

    pub(super) fn constants_begin(&self, row: &Arc<constant_rows::Row>) -> bool {
        self.left_out.leaves_nothing() && self.stream.as_ref().is_some_and(|stream| stream.constants_begin(row))
    }

    pub(super) fn constants_join(&self, copied: constant_rows::Copied) -> Result<(), constant_rows::Copied> {
        let Some(stream) = &self.stream else { return Err(copied) };
        stream.constants_join(copied)?;
        self.spend(commands::COPY);
        note_captured(stream.lean(), &self.work, &self.unchanged, work::OTHER);
        if let Some(c) = &self.shared {
            invalidate(stream.lean(), &c.valid);
        }
        Ok(())
    }

    pub(super) fn run_begins(&self) {
        self.stream.iter().for_each(|stream| stream.run_begins());
    }

    pub(crate) fn depth_first_takes(&self, twins: &Twins) -> bool {
        self.pending_into_stream();
        self.stream.as_ref().is_some_and(|stream| stream.run_takes(twins))
    }
}

impl<T> Deref for Recording<T> {
    type Target = T;

    #[track_caller]
    fn deref(&self) -> &T {
        self.notes.unknown();
        self.spend(commands::WORK);
        self.set_apart()
    }
}

impl<T> Drop for Recording<T> {
    fn drop(&mut self) {
        if let Some(stream) = &self.stream {
            stream.quiesce();
        }
    }
}

impl Recording<ID3D12GraphicsCommandList7> {
    #[track_caller]
    pub(crate) fn global_barrier(&self, barrier: crate::submission::barriers::GlobalBarrier) {
        self.notes.barriers(&[barrier]);
        self.spend_besides(commands::WAIT);
        let _kept = self.keep_contents();
        self.park_mesh();
        coalesce::tally::add(coalesce::tally::ASKED, 1);
        if coalesce::layer_on() {
            let taken = self.capture_barriers(false, &[barrier], &[]);
            if origins::on() {
                origins::note(Location::caller(), taken);
            }
            if taken == Taken::Refused {
                self.queue_barriers(Location::caller(), &[barrier], &[]);
            }
            return;
        }
        if !self.capture(|_| Command::Global(barrier)) {
            crate::submission::barriers::record_global(self, barrier);
        }
    }

    pub(crate) fn reach_wanted(&self) -> bool {
        self.stream.as_ref().is_some_and(|stream| stream.reach_wanted())
    }

    pub(crate) fn reaches(&self, touches: &[Touch]) {
        self.capture_wide(|chunk| Command::Reach(chunk.stash(touches)));
    }

    pub(crate) fn ends_launch(&self) {
        self.stream.iter().for_each(|stream| stream.ends_launch());
    }

    pub(crate) fn joins_launch(&self) -> bool {
        let joins = self.stream.as_ref().map_or(Joins::WrittenInPlace, |stream| stream.how_a_launch_joins());
        if origins::on() {
            origins::note_row(joins);
        }
        joins == Joins::Yes
    }
}

impl Recording<ID3D12GraphicsCommandList> {
    pub(in crate::host) fn identity(&self) -> usize {
        self.native.as_raw() as usize
    }

    pub(in crate::host) fn pair(
        native: ID3D12GraphicsCommandList,
        extended: ID3D12GraphicsCommandList7,
        device: Option<&ID3D12Device>,
    ) -> (Self, Recording<ID3D12GraphicsCommandList7>) {
        Self::with_deferred(
            native,
            extended,
            device,
            crate::submission::record_workers::enabled(),
        )
    }

    pub(super) fn with_deferred(
        native: ID3D12GraphicsCommandList,
        extended: ID3D12GraphicsCommandList7,
        device: Option<&ID3D12Device>,
        enabled: bool,
    ) -> (Self, Recording<ID3D12GraphicsCommandList7>) {
        let compute = unsafe { native.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE;
        let stream = enabled.then(|| Stream::new(extended.clone()));
        let pending = Arc::new(PendingBarriers::default());
        let work = Arc::new(AtomicU8::new(0));
        let unchanged = Arc::new(AtomicBool::new(false));
        let finish = Trace::for_recording();
        let mesh = Arc::new(MeshSlot::default());
        let rate = Arc::new(HostRate::default());
        let left_out = Arc::new(LeftOut::default());
        let notes = Arc::new(Notes::default());
        let spent = Arc::new(Spent::default());
        let shared = device.filter(|_| !compute).map(|d| {
            Arc::new(Candidate {
                device: d.clone(),
                valid: AtomicBool::new(false),
                begun: AtomicBool::new(false),
                commands: Mutex::default(),
            })
        });
        (
            Self {
                native,
                seven: extended.clone(),
                compute,
                shared: shared.clone(),
                stream: stream.clone(),
                work: work.clone(),
                unchanged: unchanged.clone(),
                finish: finish.clone(),
                mesh: mesh.clone(),
                rate: rate.clone(),
                left_out: left_out.clone(),
                pending: pending.clone(),
                notes: notes.clone(),
                spent: spent.clone(),
            },
            Recording {
                native: extended.clone(),
                seven: extended,
                compute,
                shared,
                stream,
                work,
                unchanged,
                finish,
                mesh,
                rate,
                left_out,
                pending,
                notes,
                spent,
            },
        )
    }

    pub(crate) fn begin(&self, markers_open: bool) {
        self.begin_direct(markers_open);
        if let Some(c) = &self.shared {
            c.valid.store(!markers_open, Ordering::Relaxed);
            c.begun.store(!markers_open, Ordering::Relaxed);
        }
    }

    pub(crate) fn begin_direct(&self, markers_open: bool) {
        self.notes.begin();
        self.mesh_forgotten();
        self.rate.forget();
        self.left_out.forget();
        if !markers_open && let Some(stream) = &self.stream {
            stream.begin();
        }
    }

    pub(in crate::host) fn deferred(&self) -> bool {
        self.stream.is_some()
    }

    #[cfg(test)]
    pub(crate) fn captures(&self) -> bool {
        self.stream.as_ref().is_some_and(|stream| stream.capturing())
    }

    pub(in crate::host) fn open_late(&self, opening: Box<dyn FnOnce() + Send>) {
        match &self.stream {
            Some(stream) => stream.open_late(opening),
            None => opening(),
        }
    }

    pub(in crate::host) fn close_deferred(&self, closed: Option<Box<dyn FnOnce() + Send>>, to_be_sent: bool) -> bool {
        self.park_mesh();
        self.leaves_nothing_out();
        self.pending_into_stream();
        let may_be_held = to_be_sent && !self.compute && behind::on();
        if !self.stream.as_ref().is_some_and(|s| s.closes(closed, may_be_held)) {
            return false;
        }
        if let Some(c) = &self.shared {
            c.close();
            if c.begun.load(Ordering::Relaxed) {
                crate::submission::record_workers::candidate_closed(c.ready());
            }
        }
        true
    }

    pub(in crate::host) fn settle(&self) {
        if let Some(stream) = &self.stream {
            stream.quiesce();
        }
    }

    pub(in crate::host) fn join(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.join())
    }

    pub(in crate::host) fn unopened(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.unopened())
    }

    pub(in crate::host) fn folded(&self) -> Option<Vec<super::Folded>> {
        self.stream.as_ref()?.folded()
    }

    pub(in crate::host) fn foldable(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.foldable())
    }

    pub(super) fn stream(&self) -> Option<&Arc<Stream>> {
        self.stream.as_ref()
    }

    pub(in crate::host) fn barriers_alone(&self) -> Option<Vec<super::Folded>> {
        self.stream.as_ref()?.barriers_alone()
    }

    pub(in crate::host) fn goes_on_with(&self, barriers: &[super::Folded]) -> Option<bool> {
        self.stream.as_ref()?.goes_on_with(barriers)
    }

    #[cfg(test)]
    pub(crate) fn refuses_to_close_for_test(&self) {
        self.stream.as_ref().expect("packets").refuses_to_close_for_test();
    }

    #[cfg(test)]
    pub(crate) fn takes_more_for_test(&self) -> bool {
        self.goes_on_with(&[]).is_some()
    }

    pub(in crate::host) fn waiting_commands(&self) -> usize {
        self.stream.as_ref().map_or(0, |s| s.waiting_commands())
    }

    pub(in crate::host) fn recording_tag(&self) -> Option<usize> {
        self.stream.as_ref().map(|s| s.tag())
    }

    pub(in crate::host) fn help(&self) {
        if let Some(stream) = &self.stream {
            stream.help();
        }
    }

    pub(in crate::host) fn deferred_close_failed(&self) -> bool {
        self.stream.as_ref().is_some_and(|s| s.failed())
    }

    pub(in crate::host) fn clear(&self) {
        if let Some(trace) = &self.finish {
            trace.clear();
        }
        self.work.store(0, Ordering::Release);
        self.unchanged.store(false, Ordering::Relaxed);
        self.mesh_forgotten();
        self.rate.forget();
        self.left_out.forget();
        self.notes.clear();
        self.pending.discard();
        if let Some(stream) = &self.stream {
            stream.clear();
        }
        if let Some(c) = &self.shared {
            c.valid.store(false, Ordering::Relaxed);
            c.begun.store(false, Ordering::Relaxed);
            let mut slot = c.commands.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cmd) = slot.as_mut() {
                if cmd.phase != Phase::Recording && reuse_enabled() {
                    cmd.phase = Phase::Reusable;
                    cmd.dispatched = false;
                } else {
                    *slot = None;
                }
            }
        }
    }

    #[track_caller]
    fn record(&self, dispatch: bool, issue: impl Fn(&ID3D12GraphicsCommandList)) {
        if let Some(trace) = &self.finish {
            trace.native(Location::caller());
        }
        if let Some(stream) = &self.stream {
            stream.native(Location::caller());
        }
        self.left_out.before_direct(&self.seven);
        self.pending.flush(&self.seven);
        if dispatch {
            self.note_work(work::DRAW);
        }
        issue(&self.native);
        self.counterpart(dispatch, &issue);
    }

    #[track_caller]
    pub(super) fn mirror(
        &self,
        dispatch: bool,
        make: impl FnOnce(&mut Chunk) -> Command,
        issue: impl Fn(&ID3D12GraphicsCommandList),
    ) {
        self.pending_into_stream();
        let (work, unchanged) = (&self.work, &self.unchanged);
        let captured = self.stream.as_ref().is_some_and(|s| {
            let lean = s.lean();
            s.capture(|chunk| {
                let command = make(chunk);
                self.left_out.before(chunk, &command);
                note_captured(lean, work, unchanged, command.work());
                command
            })
        });
        if captured {
            self.counterpart(dispatch, &issue);
        } else {
            self.record(dispatch, issue);
        }
    }

    #[track_caller]
    pub(super) fn mirror_wide(
        &self,
        dispatch: bool,
        make: impl FnOnce(&mut Chunk) -> Command,
        issue: impl Fn(&ID3D12GraphicsCommandList),
    ) {
        if self.stream.is_some() && crate::submission::record_workers::wide() {
            self.mirror(dispatch, make, issue);
        } else {
            self.record(dispatch, issue);
        }
    }

    fn counterpart(&self, dispatch: bool, issue: &impl Fn(&ID3D12GraphicsCommandList)) {
        let Some(c) = &self.shared else { return };
        if !c.valid.load(Ordering::Relaxed) {
            return;
        }
        let mut commands = c.commands.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cmd) = commands.as_mut()
            && cmd.phase == Phase::Reusable
            && cmd.reopen().is_err()
        {
            *commands = None;
            c.valid.store(false, Ordering::Relaxed);
            return;
        }
        if commands.is_none() {
            *commands = Commands::new(&c.device).ok();
        }
        if let Some(cmd) = commands.as_mut() {
            issue(&cmd.list);
            cmd.dispatched |= dispatch;
        } else {
            c.valid.store(false, Ordering::Relaxed);
        }
    }

    #[track_caller]
    pub(crate) fn compute_pipeline(&self, kept: KeptByList<ID3D12PipelineState>) {
        let pso = kept.object();
        self.park_mesh();
        if self
            .shared
            .as_ref()
            .is_some_and(|c| c.valid.load(Ordering::Relaxed))
            && !heap_independent(pso)
        {
            self.require_direct();
        }
        self.mirror(
            false,
            |_| Command::Pipeline(kept.lent()),
            |l| super::deferred_record::first_bind::set(l, pso),
        );
    }

    #[track_caller]
    pub(crate) fn structure_native(&self) -> &ID3D12GraphicsCommandList {
        self.notes.unknown();
        self.park_mesh();
        self.shading_rate(0);
        self.leaves_nothing_out();
        self.direct_prepare(Location::caller());
        self.pending.flush_outside_chain(&self.seven);
        &self.native
    }

    pub(crate) fn record_pending(&self) {
        self.pending.flush(&self.seven);
    }

    pub(crate) fn join_structure_chain(&self, top: bool, access: &Access) -> bool {
        let join = self.pending.join_chain(&self.seven, top, access);
        structure_chain::tally::joined(join);
        join == Join::Joined
    }

    pub(crate) fn defer_structure_barrier(&self, top: bool, access: &Access) {
        self.notes.barrier();
        self.pending.defer_chain(&self.seven, top, access);
    }

    pub(in crate::host) fn natives(&self) -> [Option<ID3D12CommandList>; 2] {
        let for_compute = self.shared.as_ref().and_then(|c| {
            let commands = c.commands.lock().unwrap_or_else(|e| e.into_inner());
            commands.as_ref()?.list.cast().ok()
        });
        [self.native.cast().ok(), for_compute]
    }

    pub(in crate::host) fn native_type(&self) -> D3D12_COMMAND_LIST_TYPE {
        unsafe { self.native.GetType() }
    }

    pub(in crate::host) fn close(&self) -> windows::core::Result<()> {
        self.join();
        self.pending.flush(&self.seven);
        unsafe { self.native.Close()? };
        if let Some(c) = &self.shared {
            c.close();
        }
        Ok(())
    }

    pub(in crate::host) fn breadcrumb_id(&self) -> usize {
        self.native.as_raw() as usize
    }

    pub(in crate::host) fn direct_list(&self) -> ID3D12CommandList {
        self.join();
        self.native.cast().expect("direct command list")
    }

    pub(super) fn has_pending(&self) -> bool {
        self.pending.has()
    }

    pub(super) fn left_out_is_over(&self) -> bool {
        self.left_out.is_over()
    }

    pub(in crate::host) fn has_counterpart(&self) -> bool {
        self.shared.as_ref().is_some_and(|c| c.valid.load(Ordering::Relaxed))
    }

    pub(in crate::host) fn compute_list(&self) -> Option<ID3D12CommandList> {
        let c = self.shared.as_ref()?;
        if !c.valid.load(Ordering::Relaxed) {
            return None;
        }
        let commands = c.commands.lock().unwrap_or_else(|e| e.into_inner());
        let cmd = commands.as_ref()?;
        (cmd.dispatched && cmd.phase == Phase::Closed)
            .then(|| cmd.list.cast().expect("compute command list"))
    }

    #[cfg(test)]
    pub(crate) fn lists_for_test(&self) -> [Option<usize>; 2] {
        let list = |list: ID3D12CommandList| list.cast::<ID3D12GraphicsCommandList7>().expect("a command list").as_raw() as usize;
        [Some(list(self.direct_list())), self.compute_list().map(list)]
    }
}

impl Candidate {
    fn close(&self) {
        let mut slot = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cmd) = slot.as_mut()
            && cmd.phase == Phase::Recording
        {
            if unsafe { cmd.list.Close() }.is_ok() {
                cmd.phase = Phase::Closed;
            } else {
                *slot = None;
                self.valid.store(false, Ordering::Relaxed);
            }
        }
    }

    fn ready(&self) -> bool {
        self.valid.load(Ordering::Relaxed)
            && self
                .commands
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|cmd| cmd.dispatched && cmd.phase == Phase::Closed)
    }
}

#[cfg(test)]
std::thread_local! {
    pub(super) static CREATIONS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn reuse_enabled() -> bool {
    static REUSE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REUSE.get_or_init(|| std::env::var("COROQ_COMPUTE_REUSE").as_deref() != Ok("0"))
}

impl Commands {
    fn reopen(&mut self) -> windows::core::Result<()> {
        unsafe {
            self.allocator.Reset()?;
            self.list.Reset(&self.allocator, None)?;
        }
        self.phase = Phase::Recording;
        Ok(())
    }

    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        unsafe {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE)?;
            #[cfg(test)]
            CREATIONS.with(|count| {
                let (a, l) = count.get();
                count.set((a + 1, l));
            });
            let list =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None)?;
            #[cfg(test)]
            CREATIONS.with(|count| {
                let (a, l) = count.get();
                count.set((a, l + 1));
            });
            Ok(Self {
                list,
                allocator,
                dispatched: false,
                phase: Phase::Recording,
            })
        }
    }
}
