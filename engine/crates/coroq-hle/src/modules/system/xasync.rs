// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::modules::storage::waits;
use crate::modules::system::xgameruntime::{Guid, HRESULT, Interface, Methods, Object, S_OK, add_ref, missing};

pub const PROVIDER: Guid = Guid {
    data1: 0x073b_7dcb,
    data2: 0x1fcf,
    data3: 0x4030,
    data4: [0x94, 0xbe, 0xe3, 0xc9, 0xeb, 0x62, 0x34, 0x28],
};

pub const E_PENDING: HRESULT = 0x8000_000A_u32 as i32;
pub const E_ABORT: HRESULT = 0x8000_4004_u32 as i32;
pub const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
pub const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
pub const E_NOT_SUFFICIENT_BUFFER: HRESULT = 0x8007_007A_u32 as i32;
pub const E_ILLEGAL_METHOD_CALL: HRESULT = 0x8000_000E_u32 as i32;
const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;

const WORK_PORT: u32 = 0;
const COMPLETION_PORT: u32 = 1;
const INFINITE: u32 = u32::MAX;

type XTaskQueueCallback = extern "system" fn(*mut c_void, bool);
type DropContext = extern "system" fn(*mut c_void);
type XTaskQueueMonitorCallback = extern "system" fn(*mut c_void, *const Queue, u32);
type XTaskQueueTerminatedCallback = extern "system" fn(*mut c_void);
type XAsyncCompletionRoutine = extern "system" fn(*mut AsyncBlock);
type XAsyncProvider = extern "system" fn(u32, *const ProviderData) -> HRESULT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XTaskQueueDispatchMode {
    Manual,
    ThreadPool,
    Serialized,
    Immediate,
}

impl XTaskQueueDispatchMode {
    fn from_raw(mode: u32) -> Option<XTaskQueueDispatchMode> {
        [
            XTaskQueueDispatchMode::Manual,
            XTaskQueueDispatchMode::ThreadPool,
            XTaskQueueDispatchMode::Serialized,
            XTaskQueueDispatchMode::Immediate,
        ]
        .get(mode as usize)
        .copied()
    }
}

#[derive(Clone, Copy)]
enum TaskCall {
    Callback(XTaskQueueCallback),
    Completion(XAsyncCompletionRoutine),
}

#[derive(Clone, Copy)]
struct QueuedCallback {
    context: usize,
    call: TaskCall,
    on_drop: Option<DropContext>,
}

impl QueuedCallback {
    fn new(context: *mut c_void, callback: XTaskQueueCallback) -> QueuedCallback {
        QueuedCallback {
            context: context as usize,
            call: TaskCall::Callback(callback),
            on_drop: None,
        }
    }

    fn completion(block: *mut AsyncBlock, routine: XAsyncCompletionRoutine) -> QueuedCallback {
        QueuedCallback {
            context: block as usize,
            call: TaskCall::Completion(routine),
            on_drop: None,
        }
    }

    fn owning(context: *mut c_void, callback: XTaskQueueCallback, on_drop: DropContext) -> QueuedCallback {
        QueuedCallback {
            on_drop: Some(on_drop),
            ..Self::new(context, callback)
        }
    }

    fn reclaim(&self) {
        if let Some(on_drop) = self.on_drop {
            on_drop(self.context as *mut c_void);
        }
    }

    fn run(self, canceled: bool) {
        match self.call {
            TaskCall::Callback(callback) => callback(self.context as *mut c_void, canceled),
            TaskCall::Completion(routine) => routine(self.context as *mut AsyncBlock),
        }
    }
}

struct TermCallback {
    context: usize,
    callback: XTaskQueueTerminatedCallback,
}

impl TermCallback {
    fn new(context: *mut c_void, callback: XTaskQueueTerminatedCallback) -> Self {
        Self {
            context: context as usize,
            callback,
        }
    }

    fn run(self) {
        (self.callback)(self.context as *mut c_void);
    }
}

struct QueueAccounting {
    terminated: AtomicBool,
    term: Mutex<TermState>,
    term_cv: Condvar,
}

#[derive(Default)]
struct TermState {
    terminated: bool,
    outstanding: usize,
    pending_callbacks: Vec<TermCallback>,
    running_callbacks: usize,
    held_by_waiters: usize,
    #[cfg(test)]
    delayed: usize,
}

impl QueueAccounting {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            terminated: AtomicBool::new(false),
            term: Mutex::default(),
            term_cv: Condvar::new(),
        })
    }

    fn is_terminated(&self) -> bool {
        self.terminated.load(Ordering::Acquire)
    }

    fn try_acquire_work(self: &Arc<Self>) -> Option<WorkGuard> {
        let mut term = lock_unpoisoned(&self.term);
        if term.terminated {
            return None;
        }
        term.outstanding += 1;
        Some(WorkGuard(Arc::clone(self)))
    }

    fn take_ready_termination_callbacks(
        self: &Arc<Self>,
        term: &mut TermState,
    ) -> Option<(Vec<TermCallback>, RunningCallbackGuard)> {
        if !term.terminated
            || term.outstanding != 0
            || term.running_callbacks != 0
            || term.pending_callbacks.is_empty()
        {
            return None;
        }
        let callbacks = std::mem::take(&mut term.pending_callbacks);
        term.running_callbacks += 1;
        Some((callbacks, RunningCallbackGuard(Arc::clone(self))))
    }

    fn dispatch_pending_termination_callbacks(self: &Arc<Self>) {
        let dispatch = {
            let mut term = lock_unpoisoned(&self.term);
            self.take_ready_termination_callbacks(&mut term)
        };
        if let Some((callbacks, guard)) = dispatch {
            Self::spawn_termination_callbacks(callbacks, guard);
        }
    }

    fn spawn_termination_callbacks(callbacks: Vec<TermCallback>, guard: RunningCallbackGuard) {
        std::thread::spawn(move || {
            coroq_telemetry::thread_name("xasync: terminated callback");
            crate::modules::system::placement::title_thread();
            let _running = Running::enter(&guard.0);
            for callback in callbacks {
                callback.run();
            }
        });
    }
}

struct WorkGuard(Arc<QueueAccounting>);

impl Drop for WorkGuard {
    fn drop(&mut self) {
        let dispatch = {
            let mut term = lock_unpoisoned(&self.0.term);
            term.outstanding -= 1;
            if term.outstanding == 0 || term.terminated {
                self.0.term_cv.notify_all();
            }
            if term.outstanding == 0 {
                self.0.take_ready_termination_callbacks(&mut term)
            } else {
                None
            }
        };
        if let Some((callbacks, guard)) = dispatch {
            QueueAccounting::spawn_termination_callbacks(callbacks, guard);
        }
    }
}

struct RunningCallbackGuard(Arc<QueueAccounting>);

impl Drop for RunningCallbackGuard {
    fn drop(&mut self) {
        let mut term = lock_unpoisoned(&self.0.term);
        term.running_callbacks -= 1;
        let next = self.0.take_ready_termination_callbacks(&mut term);
        self.0.term_cv.notify_all();
        drop(term);
        if let Some((callbacks, guard)) = next {
            QueueAccounting::spawn_termination_callbacks(callbacks, guard);
        }
    }
}

struct ScheduledTask {
    task: QueuedCallback,
    work: WorkGuard,
}

impl ScheduledTask {
    fn belongs_to(&self, accounting: &Arc<QueueAccounting>) -> bool {
        Arc::ptr_eq(&self.work.0, accounting)
    }

    fn is_canceled(&self) -> bool {
        self.work.0.is_terminated()
    }

    fn run(mut self, canceled: bool) {
        let task = self.task;
        self.task.on_drop = None;
        let _running = Running::enter(&self.work.0);
        task.run(canceled);
    }
}

impl Drop for ScheduledTask {
    fn drop(&mut self) {
        self.task.reclaim();
    }
}

thread_local! {
    static RUNNING: std::cell::RefCell<Vec<(usize, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Running;

impl Running {
    fn enter(accounting: &Arc<QueueAccounting>) -> Running {
        Self::holding(accounting, 1)
    }

    fn holding(accounting: &Arc<QueueAccounting>, count: usize) -> Running {
        RUNNING.with(|r| r.borrow_mut().push((Arc::as_ptr(accounting) as usize, count)));
        Running
    }

    fn depth(accounting: &Arc<QueueAccounting>) -> usize {
        let at = Arc::as_ptr(accounting) as usize;
        RUNNING.with(|r| r.borrow().iter().filter(|&&(q, _)| q == at).map(|&(_, n)| n).sum())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.with(|r| r.borrow_mut().pop());
    }
}

fn cancel_pending(tasks: Vec<ScheduledTask>) {
    let mut tasks = tasks.into_iter();
    while let Some(task) = tasks.next() {
        let _siblings = Running::holding(&task.work.0, tasks.len());
        task.run(true);
    }
}

fn drain_queue_tasks(deque: &mut VecDeque<ScheduledTask>, accounting: &Arc<QueueAccounting>) -> Vec<ScheduledTask> {
    let mut removed = Vec::new();
    for _ in 0..deque.len() {
        if let Some(task) = deque.pop_front() {
            if task.belongs_to(accounting) {
                removed.push(task);
            } else {
                deque.push_back(task);
            }
        }
    }
    removed
}

struct Port {
    mode: XTaskQueueDispatchMode,
    tasks: Mutex<VecDeque<ScheduledTask>>,
    ready: Condvar,
}

impl Port {
    fn new(mode: XTaskQueueDispatchMode) -> Arc<Port> {
        let port = Arc::new(Port {
            mode,
            tasks: Mutex::default(),
            ready: Condvar::new(),
        });
        if mode == XTaskQueueDispatchMode::Serialized {
            let worker = port.clone();
            std::thread::spawn(move || {
                coroq_telemetry::thread_name("xasync: serialized port");
                crate::modules::system::placement::title_thread();
                loop {
                    match worker.take(1000, || false) {
                        Some(task) => {
                            let canceled = task.is_canceled();
                            task.run(canceled);
                        }
                        None if Arc::strong_count(&worker) == 1 => break,
                        None => {}
                    }
                }
            });
        }
        port
    }

    fn submit(&self, task: ScheduledTask) -> Result<(), ScheduledTask> {
        match self.mode {
            XTaskQueueDispatchMode::Immediate => {
                if task.is_canceled() {
                    return Err(task);
                }
                task.run(false);
                Ok(())
            }
            XTaskQueueDispatchMode::ThreadPool => CALLBACK_POOL.submit_task(task),
            XTaskQueueDispatchMode::Manual | XTaskQueueDispatchMode::Serialized => {
                let mut tasks = lock_unpoisoned(&self.tasks);
                if task.is_canceled() {
                    return Err(task);
                }
                tasks.push_back(task);
                drop(tasks);
                self.ready.notify_one();
                Ok(())
            }
        }
    }

    fn drain_for(&self, accounting: &Arc<QueueAccounting>) -> Vec<ScheduledTask> {
        let mut tasks = lock_unpoisoned(&self.tasks);
        let removed = drain_queue_tasks(&mut tasks, accounting);
        drop(tasks);
        self.ready.notify_all();
        removed
    }

    fn take(&self, timeout_ms: u32, ended: impl Fn() -> bool) -> Option<ScheduledTask> {
        let waiting = |t: &mut VecDeque<ScheduledTask>| t.is_empty() && !ended();
        let tasks = lock_unpoisoned(&self.tasks);
        let mut tasks = if timeout_ms == INFINITE {
            self.ready
                .wait_while(tasks, waiting)
                .unwrap_or_else(|e| e.into_inner())
        } else {
            let timeout = Duration::from_millis(timeout_ms.into());
            self.ready
                .wait_timeout_while(tasks, timeout, waiting)
                .unwrap_or_else(|e| e.into_inner())
                .0
        };
        if ended() {
            return None;
        }
        tasks.pop_front()
    }
}

enum PoolWork {
    Task(ScheduledTask),
    Delayed(DelayedDelivery),
    Monitors {
        queue: Arc<Queue>,
        port: u32,
        monitors: Vec<(u64, usize, usize)>,
    },
    Detached(QueuedCallback),
}

struct CallbackPool {
    state: Mutex<(VecDeque<PoolWork>, usize)>,
    ready: Condvar,
}

static CALLBACK_POOL: CallbackPool = CallbackPool {
    state: Mutex::new((VecDeque::new(), 0)),
    ready: Condvar::new(),
};

impl CallbackPool {
    fn wake_or_spawn(&'static self, need_worker: bool) {
        if need_worker {
            if let Err(err) = std::thread::Builder::new()
                .name("coroq-xasync-worker".into())
                .spawn(move || {
                    coroq_telemetry::thread_name("xasync: worker");
                    crate::modules::system::placement::title_thread();
                    self.work()
                })
            {
                panic!("xasync: failed to start a pool worker thread: {err}");
            }
        } else {
            self.ready.notify_one();
        }
    }

    fn enqueue(&'static self, work: PoolWork) {
        let mut state = lock_unpoisoned(&self.state);
        state.0.push_back(work);
        let need_worker = state.0.len() > state.1;
        drop(state);
        self.wake_or_spawn(need_worker);
    }

    fn submit(&'static self, task: QueuedCallback) {
        self.enqueue(PoolWork::Detached(task));
    }

    fn submit_task(&'static self, task: ScheduledTask) -> Result<(), ScheduledTask> {
        let mut state = lock_unpoisoned(&self.state);
        if task.is_canceled() {
            return Err(task);
        }
        state.0.push_back(PoolWork::Task(task));
        let need_worker = state.0.len() > state.1;
        drop(state);
        self.wake_or_spawn(need_worker);
        Ok(())
    }

    fn drain_for(&self, accounting: &Arc<QueueAccounting>) -> Vec<ScheduledTask> {
        let mut removed = Vec::new();
        {
            let mut state = lock_unpoisoned(&self.state);
            for _ in 0..state.0.len() {
                if let Some(item) = state.0.pop_front() {
                    let matches = match &item {
                        PoolWork::Task(task) => task.belongs_to(accounting),
                        PoolWork::Delayed(delivery) => delivery.scheduled.belongs_to(accounting),
                        PoolWork::Monitors { .. } | PoolWork::Detached(_) => false,
                    };
                    if matches {
                        removed.push(item);
                    } else {
                        state.0.push_back(item);
                    }
                }
            }
        }
        removed
            .into_iter()
            .filter_map(|item| match item {
                PoolWork::Task(task) => Some(task),
                PoolWork::Delayed(delivery) => Some(delivery.scheduled),
                PoolWork::Monitors { .. } | PoolWork::Detached(_) => None,
            })
            .collect()
    }

    fn work(&self) {
        let mut state = lock_unpoisoned(&self.state);
        loop {
            while state.0.is_empty() {
                state.1 += 1;
                state = self.ready.wait(state).unwrap_or_else(|e| e.into_inner());
                state.1 -= 1;
            }
            let item = state.0.pop_front();
            drop(state);
            match item {
                Some(PoolWork::Task(task)) => {
                    let canceled = task.is_canceled();
                    task.run(canceled);
                }
                Some(PoolWork::Delayed(delivery)) => deliver_delayed_on_worker(delivery),
                Some(PoolWork::Monitors { queue, port, monitors }) => queue.invoke_monitors(port, monitors),
                Some(PoolWork::Detached(task)) => task.run(false),
                None => {}
            }
            state = lock_unpoisoned(&self.state);
        }
    }
}

fn deadline_after(now: Instant, delay: Duration) -> Instant {
    now.checked_add(delay).unwrap_or_else(|| {
        let mut step = delay / 2;
        let mut clamped = now;
        while !step.is_zero() {
            if let Some(next) = clamped.checked_add(step) {
                clamped = next;
            }
            step /= 2;
        }
        clamped
    })
}

struct TimerEntry<T> {
    deadline: Instant,
    seq: u64,
    item: T,
}

impl<T> PartialEq for TimerEntry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.deadline == other.deadline && self.seq == other.seq
    }
}

impl<T> Eq for TimerEntry<T> {}

impl<T> PartialOrd for TimerEntry<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for TimerEntry<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.deadline, self.seq).cmp(&(other.deadline, other.seq))
    }
}

enum ScheduleError<T> {
    Closed(T),
    SpawnFailed(T),
}

struct TimerState<T> {
    heap: BinaryHeap<Reverse<TimerEntry<T>>>,
    next_seq: u64,
    worker_running: bool,
    #[cfg(test)]
    shutdown: bool,
    #[cfg(test)]
    worker_handles: Vec<std::thread::JoinHandle<()>>,
    #[cfg(test)]
    worker_thread_id: Option<std::thread::ThreadId>,
    #[cfg(test)]
    worker_spawns: usize,
}

impl<T> TimerState<T> {
    const fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            next_seq: 0,
            worker_running: false,
            #[cfg(test)]
            shutdown: false,
            #[cfg(test)]
            worker_handles: Vec::new(),
            #[cfg(test)]
            worker_thread_id: None,
            #[cfg(test)]
            worker_spawns: 0,
        }
    }
}

enum TimerHandle<T: 'static> {
    Static(&'static DelayTimer<T>),
    #[cfg(test)]
    Arc(Arc<DelayTimer<T>>),
}

impl<T: 'static> Clone for TimerHandle<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Static(timer) => Self::Static(timer),
            #[cfg(test)]
            Self::Arc(timer) => Self::Arc(Arc::clone(timer)),
        }
    }
}

impl<T: Send + 'static> TimerHandle<T> {
    fn timer(&self) -> &DelayTimer<T> {
        match self {
            Self::Static(timer) => timer,
            #[cfg(test)]
            Self::Arc(timer) => timer,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Static(_) => "coroq-xasync-timer",
            #[cfg(test)]
            Self::Arc(_) => "coroq-xasync-timer-test",
        }
    }

    fn spawn_worker(self) -> std::io::Result<std::thread::JoinHandle<()>> {
        let is_static = matches!(self, Self::Static(_));
        std::thread::Builder::new().name(self.name().into()).spawn(move || {
            if is_static {
                coroq_telemetry::thread_name("xasync: delay timer");
            }
            self.run_worker();
        })
    }

    fn run_worker(self) {
        let _exit = WorkerExit(self.clone());
        let timer = self.timer();
        let mut state = lock_unpoisoned(&timer.state);
        #[cfg(test)]
        {
            state.worker_spawns += 1;
            state.worker_thread_id = Some(std::thread::current().id());
        }
        loop {
            #[cfg(test)]
            if state.shutdown {
                break;
            }
            let Some(Reverse(top)) = state.heap.peek() else {
                state = timer.ready.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            match top.deadline.checked_duration_since(Instant::now()) {
                None | Some(Duration::ZERO) => {
                    let Reverse(entry) = state.heap.pop().expect("peeked above");
                    drop(state);
                    (timer.dispatch)(entry.item);
                    state = lock_unpoisoned(&timer.state);
                }
                Some(remaining) => {
                    #[cfg(test)]
                    for Reverse(entry) in state.heap.iter() {
                        (timer.on_wait)(&entry.item);
                    }
                    state = timer
                        .ready
                        .wait_timeout(state, remaining)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
            }
        }
    }
}

struct WorkerExit<T: Send + 'static>(TimerHandle<T>);

impl<T: Send + 'static> Drop for WorkerExit<T> {
    fn drop(&mut self) {
        let timer = self.0.timer();
        let should_respawn = {
            let mut state = lock_unpoisoned(&timer.state);
            #[cfg(test)]
            let stopped = state.shutdown;
            #[cfg(not(test))]
            let stopped = false;
            if !stopped && !state.heap.is_empty() {
                state.worker_running = true;
                true
            } else {
                state.worker_running = false;
                false
            }
        };
        if !should_respawn {
            return;
        }
        match self.0.clone().spawn_worker() {
            Ok(handle) => {
                #[cfg(test)]
                {
                    let mut state = lock_unpoisoned(&timer.state);
                    if state.shutdown {
                        drop(state);
                        timer.ready.notify_all();
                        let _ = handle.join();
                    } else {
                        state.worker_handles.push(handle);
                    }
                }
                #[cfg(not(test))]
                drop(handle);
            }
            Err(err) => {
                lock_unpoisoned(&timer.state).worker_running = false;
                tracing::error!("xasync: failed to restart the delay timer thread: {err}");
            }
        }
    }
}

struct DelayTimer<T> {
    state: Mutex<TimerState<T>>,
    ready: Condvar,
    dispatch: fn(T),
    #[cfg(test)]
    on_wait: fn(&T),
}

impl<T> DelayTimer<T> {
    const fn new(dispatch: fn(T), #[cfg(test)] on_wait: fn(&T)) -> Self {
        Self {
            state: Mutex::new(TimerState::new()),
            ready: Condvar::new(),
            dispatch,
            #[cfg(test)]
            on_wait,
        }
    }

    fn schedule_inner(
        &self,
        deadline: Instant,
        item: T,
        is_open: impl FnOnce(&T) -> bool,
        spawn_worker: impl FnOnce() -> std::io::Result<std::thread::JoinHandle<()>>,
    ) -> Result<(), ScheduleError<T>> {
        let mut state = lock_unpoisoned(&self.state);
        if !is_open(&item) {
            drop(state);
            return Err(ScheduleError::Closed(item));
        }
        if !state.worker_running {
            match spawn_worker() {
                Ok(handle) => {
                    state.worker_running = true;
                    #[cfg(test)]
                    state.worker_handles.push(handle);
                    #[cfg(not(test))]
                    drop(handle);
                }
                Err(err) => {
                    drop(state);
                    tracing::error!("xasync: failed to start the delay timer thread: {err}");
                    return Err(ScheduleError::SpawnFailed(item));
                }
            }
        }
        let prev_earliest = state.heap.peek().map(|Reverse(e)| e.deadline);
        let seq = state.next_seq;
        state.next_seq = state.next_seq.wrapping_add(1);
        state.heap.push(Reverse(TimerEntry { deadline, seq, item }));
        let should_wake = prev_earliest.is_none_or(|earliest| deadline < earliest);
        drop(state);
        if should_wake {
            self.ready.notify_one();
        }
        Ok(())
    }

    fn schedule_static(&'static self, deadline: Instant, item: T, is_open: impl FnOnce(&T) -> bool) -> Result<(), ScheduleError<T>>
    where
        T: Send + 'static,
    {
        self.schedule_inner(deadline, item, is_open, move || TimerHandle::Static(self).spawn_worker())
    }

    #[cfg(test)]
    fn schedule_arc(self: &Arc<Self>, deadline: Instant, item: T) -> Result<(), ScheduleError<T>>
    where
        T: Send + 'static,
    {
        let worker = Arc::clone(self);
        self.schedule_inner(deadline, item, |_| true, move || TimerHandle::Arc(worker).spawn_worker())
    }

    #[cfg(test)]
    fn worker_thread_id(&self) -> Option<std::thread::ThreadId> {
        lock_unpoisoned(&self.state).worker_thread_id
    }

    #[cfg(test)]
    fn worker_spawns(&self) -> usize {
        lock_unpoisoned(&self.state).worker_spawns
    }

    #[cfg(test)]
    fn shutdown(&self) {
        loop {
            let handles = {
                let mut state = lock_unpoisoned(&self.state);
                state.shutdown = true;
                std::mem::take(&mut state.worker_handles)
            };
            if handles.is_empty() {
                break;
            }
            self.ready.notify_all();
            for handle in handles {
                let _ = handle.join();
            }
        }
    }

    fn drain_matching(&self, mut pred: impl FnMut(&T) -> bool) -> Vec<T> {
        let mut state = lock_unpoisoned(&self.state);
        if state.heap.is_empty() {
            return Vec::new();
        }
        let old = std::mem::take(&mut state.heap);
        let mut removed = Vec::new();
        let mut kept = Vec::new();
        for Reverse(entry) in old.into_vec() {
            if pred(&entry.item) {
                removed.push(entry);
            } else {
                kept.push(Reverse(entry));
            }
        }
        state.heap = BinaryHeap::from(kept);
        let any_removed = !removed.is_empty();
        drop(state);
        if any_removed {
            self.ready.notify_one();
        }
        removed.sort_unstable_by_key(|e| (e.deadline, e.seq));
        removed.into_iter().map(|e| e.item).collect()
    }
}

struct DelayedDelivery {
    queue: Arc<Queue>,
    port: u32,
    scheduled: ScheduledTask,
}

fn deliver_delayed_on_worker(delivery: DelayedDelivery) {
    let DelayedDelivery { queue, port, scheduled } = delivery;
    if scheduled.is_canceled() {
        scheduled.run(true);
    } else if let Err(scheduled) = queue.deliver(port, scheduled) {
        scheduled.run(true);
    }
}

fn deliver_delayed(delivery: DelayedDelivery) {
    let immediate = delivery.queue.ports[delivery.port as usize].mode == XTaskQueueDispatchMode::Immediate;
    let has_monitors = !lock_unpoisoned(&delivery.queue.monitors).is_empty();
    if delivery.scheduled.is_canceled() || immediate || has_monitors {
        CALLBACK_POOL.enqueue(PoolWork::Delayed(delivery));
        return;
    }
    let DelayedDelivery { queue, port, scheduled } = delivery;
    match queue.ports[port as usize].submit(scheduled) {
        Ok(()) => {
            let monitors = lock_unpoisoned(&queue.monitors).clone();
            if !monitors.is_empty() {
                CALLBACK_POOL.enqueue(PoolWork::Monitors { queue, port, monitors });
            }
        }
        Err(scheduled) => CALLBACK_POOL.enqueue(PoolWork::Task(scheduled)),
    }
}

#[cfg(test)]
fn note_delayed_waiting(delivery: &DelayedDelivery) {
    let mut term = lock_unpoisoned(&delivery.queue.accounting.term);
    term.delayed = term.delayed.saturating_add(1);
}

static DELAY_TIMER: DelayTimer<DelayedDelivery> = DelayTimer::new(
    deliver_delayed,
    #[cfg(test)]
    note_delayed_waiting,
);

pub struct Queue {
    ports: [Arc<Port>; 2],
    monitors: Mutex<Vec<(u64, usize, usize)>>,
    accounting: Arc<QueueAccounting>,
}

impl Queue {
    fn new(ports: [Arc<Port>; 2]) -> Arc<Queue> {
        Arc::new(Queue {
            ports,
            monitors: Mutex::default(),
            accounting: QueueAccounting::new(),
        })
    }

    fn is_terminated(&self) -> bool {
        self.accounting.is_terminated()
    }

    fn submit(self: &Arc<Self>, port: u32, delay_ms: u32, task: QueuedCallback) -> HRESULT {
        if port > COMPLETION_PORT {
            task.reclaim();
            return E_INVALIDARG;
        }
        let Some(work) = self.accounting.try_acquire_work() else {
            task.reclaim();
            return E_ABORT;
        };
        let scheduled = ScheduledTask { task, work };
        if delay_ms == 0 {
            if let Err(scheduled) = self.deliver(port, scheduled) {
                drop(scheduled);
                return E_ABORT;
            }
        } else {
            let deadline = deadline_after(Instant::now(), Duration::from_millis(delay_ms.into()));
            let delivery = DelayedDelivery {
                queue: Arc::clone(self),
                port,
                scheduled,
            };
            match DELAY_TIMER.schedule_static(deadline, delivery, |d| !d.scheduled.is_canceled()) {
                Ok(()) => {}
                Err(ScheduleError::Closed(delivery)) => {
                    drop(delivery);
                    return E_ABORT;
                }
                Err(ScheduleError::SpawnFailed(delivery)) => {
                    drop(delivery);
                    return E_FAIL;
                }
            }
        }
        S_OK
    }

    fn deliver(self: &Arc<Self>, port: u32, task: ScheduledTask) -> Result<(), ScheduledTask> {
        self.ports[port as usize].submit(task)?;
        let monitors = lock_unpoisoned(&self.monitors).clone();
        self.invoke_monitors(port, monitors);
        Ok(())
    }

    fn invoke_monitors(self: &Arc<Self>, port: u32, monitors: Vec<(u64, usize, usize)>) {
        for (_, context, callback) in monitors {
            let callback: XTaskQueueMonitorCallback = unsafe { std::mem::transmute(callback) };
            callback(context as *mut c_void, Arc::as_ptr(self), port);
        }
    }

    fn drain_pending_tasks(&self) -> Vec<ScheduledTask> {
        let mut pending = Vec::new();
        let delayed = DELAY_TIMER.drain_matching(|d| d.scheduled.belongs_to(&self.accounting));
        pending.extend(delayed.into_iter().map(|d| d.scheduled));
        for port in &self.ports {
            pending.extend(port.drain_for(&self.accounting));
        }
        pending.extend(CALLBACK_POOL.drain_for(&self.accounting));
        pending
    }
}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

static PROCESS_TASK_QUEUE: Mutex<Option<Option<Arc<Queue>>>> = Mutex::new(None);

fn process_task_queue() -> Option<Arc<Queue>> {
    lock_unpoisoned(&PROCESS_TASK_QUEUE)
        .get_or_insert_with(|| {
            Some(Queue::new([
                Port::new(XTaskQueueDispatchMode::ThreadPool),
                Port::new(XTaskQueueDispatchMode::ThreadPool),
            ]))
        })
        .clone()
}

fn queue_from_handle(handle: *const Queue) -> Option<Arc<Queue>> {
    if handle.is_null() {
        return process_task_queue();
    }
    unsafe {
        Arc::increment_strong_count(handle);
        Some(Arc::from_raw(handle))
    }
}

pub fn XTaskQueueCreate(work: u32, completion: u32, out: *mut *const Queue) -> HRESULT {
    let (Some(work), Some(completion)) = (XTaskQueueDispatchMode::from_raw(work), XTaskQueueDispatchMode::from_raw(completion)) else {
        return E_INVALIDARG;
    };
    if out.is_null() {
        return E_INVALIDARG;
    }
    let queue = Queue::new([Port::new(work), Port::new(completion)]);
    unsafe { out.write(Arc::into_raw(queue)) };
    S_OK
}

pub fn XTaskQueueGetPort(handle: *const Queue, port: u32, out: *mut *const c_void) -> HRESULT {
    if handle.is_null() || port > COMPLETION_PORT || out.is_null() {
        return E_INVALIDARG;
    }
    let Some(queue) = queue_from_handle(handle) else {
        return E_INVALIDARG;
    };
    unsafe { out.write(Arc::as_ptr(&queue.ports[port as usize]).cast()) };
    S_OK
}

pub fn XTaskQueueCreateComposite(
    work: *const c_void,
    completion: *const c_void,
    out: *mut *const Queue,
) -> HRESULT {
    if work.is_null() || completion.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let port = |p: *const c_void| {
        unsafe {
            Arc::increment_strong_count(p.cast::<Port>());
            Arc::from_raw(p.cast::<Port>())
        }
    };
    let queue = Queue::new([port(work), port(completion)]);
    unsafe { out.write(Arc::into_raw(queue)) };
    S_OK
}

pub fn XTaskQueueDuplicateHandle(handle: *const Queue, out: *mut *const Queue) -> HRESULT {
    match queue_from_handle(handle) {
        Some(queue) if !out.is_null() => {
            unsafe { out.write(Arc::into_raw(queue)) };
            S_OK
        }
        _ => E_INVALIDARG,
    }
}

pub fn XTaskQueueCloseHandle(handle: *const Queue) {
    if !handle.is_null() {
        unsafe { Arc::decrement_strong_count(handle) };
    }
}

pub fn XTaskQueueDispatch(handle: *const Queue, port: u32, timeout_ms: u32) -> bool {
    let Some(queue) = queue_from_handle(handle) else {
        return false;
    };
    let Some(port) = queue.ports.get(port as usize) else {
        return false;
    };
    if port.mode != XTaskQueueDispatchMode::Manual || queue.is_terminated() {
        return false;
    }
    match port.take(timeout_ms, || queue.is_terminated()) {
        Some(task) => {
            let canceled = task.is_canceled();
            task.run(canceled);
            true
        }
        None => false,
    }
}

pub fn XTaskQueueSubmitDelayedCallback(
    handle: *const Queue,
    port: u32,
    delay_ms: u32,
    context: *mut c_void,
    callback: Option<XTaskQueueCallback>,
) -> HRESULT {
    match (queue_from_handle(handle), callback) {
        (Some(queue), Some(callback)) => queue.submit(port, delay_ms, QueuedCallback::new(context, callback)),
        _ => E_INVALIDARG,
    }
}

pub(crate) fn hold_queue(handle: *const c_void) -> Option<Arc<Queue>> {
    queue_from_handle(handle.cast())
}

pub(crate) fn on_completion(queue: &Arc<Queue>, run: Box<dyn FnOnce() + Send>) -> HRESULT {
    type Run = Box<dyn FnOnce() + Send>;
    extern "system" fn run_boxed(context: *mut c_void, canceled: bool) {
        let run = unsafe { Box::from_raw(context.cast::<Run>()) };
        if !canceled {
            run();
        }
    }
    extern "system" fn drop_boxed(context: *mut c_void) {
        drop(unsafe { Box::from_raw(context.cast::<Run>()) });
    }
    let context = Box::into_raw(Box::new(run)).cast::<c_void>();
    queue.submit(COMPLETION_PORT, 0, QueuedCallback::owning(context, run_boxed, drop_boxed))
}

pub fn XTaskQueueTerminate(
    handle: *const Queue,
    wait: bool,
    context: *mut c_void,
    callback: Option<XTaskQueueTerminatedCallback>,
) -> HRESULT {
    let Some(queue) = queue_from_handle(handle) else {
        return E_INVALIDARG;
    };
    let mut term_cb = callback.map(|cb| TermCallback::new(context, cb));
    let accounting = Arc::clone(&queue.accounting);
    {
        let mut term = lock_unpoisoned(&accounting.term);
        term.terminated = true;
        accounting.terminated.store(true, Ordering::Release);
        if !wait && let Some(cb) = term_cb.take() {
            term.pending_callbacks.push(cb);
        }
        accounting.term_cv.notify_all();
    }
    let pending = queue.drain_pending_tasks();
    if !wait {
        if !pending.is_empty() {
            std::thread::spawn(move || {
                coroq_telemetry::thread_name("xasync: cancel pending");
                crate::modules::system::placement::title_thread();
                cancel_pending(pending);
            });
        }
        accounting.dispatch_pending_termination_callbacks();
        return S_OK;
    }

    cancel_pending(pending);
    accounting.dispatch_pending_termination_callbacks();
    let own = Running::depth(&accounting);
    if own > 0 {
        let mut term = lock_unpoisoned(&accounting.term);
        if term.outstanding == 0 {
            if let Some(cb) = term_cb {
                term.pending_callbacks.push(cb);
            }
            return S_OK;
        }
        term.held_by_waiters += own;
        accounting.term_cv.notify_all();
        let mut term = accounting
            .term_cv
            .wait_while(term, |t| t.outstanding > t.held_by_waiters)
            .unwrap_or_else(|e| e.into_inner());
        term.held_by_waiters -= own;
        if let Some(cb) = term_cb {
            term.pending_callbacks.push(cb);
        }
        return S_OK;
    }
    let sync_cb = {
        let term = lock_unpoisoned(&accounting.term);
        let mut term = accounting
            .term_cv
            .wait_while(term, |t| t.outstanding > 0 || t.running_callbacks > 0 || !t.pending_callbacks.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        term_cb.map(|cb| {
            term.running_callbacks += 1;
            (cb, RunningCallbackGuard(Arc::clone(&accounting)))
        })
    };
    if let Some((cb, guard)) = sync_cb {
        let _running = Running::enter(&guard.0);
        cb.run();
    }
    S_OK
}

static MONITOR_TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn XTaskQueueRegisterMonitor(
    handle: *const Queue,
    context: *mut c_void,
    callback: Option<XTaskQueueMonitorCallback>,
    token: *mut u64,
) -> HRESULT {
    let (Some(queue), Some(callback)) = (queue_from_handle(handle), callback) else {
        return E_INVALIDARG;
    };
    if token.is_null() {
        return E_INVALIDARG;
    }
    let id = MONITOR_TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    lock_unpoisoned(&queue.monitors).push((id, context as usize, callback as usize));
    unsafe { token.write(id) };
    S_OK
}

pub fn XTaskQueueUnregisterMonitor(handle: *const Queue, token: u64) {
    if let Some(queue) = queue_from_handle(handle) {
        lock_unpoisoned(&queue.monitors).retain(|m| m.0 != token);
    }
}

pub fn XTaskQueueGetCurrentProcessTaskQueue(out: *mut *const Queue) -> bool {
    let found = process_task_queue();
    if !out.is_null() {
        unsafe { out.write(found.clone().map_or(std::ptr::null(), Arc::into_raw)) };
    }
    found.is_some()
}

pub fn XTaskQueueSetCurrentProcessTaskQueue(handle: *const Queue) {
    let new = if handle.is_null() {
        None
    } else {
        queue_from_handle(handle)
    };
    *lock_unpoisoned(&PROCESS_TASK_QUEUE) = Some(new);
}

#[repr(C)]
pub struct AsyncBlock {
    pub queue: *const Queue,
    pub context: *mut c_void,
    pub callback: Option<XAsyncCompletionRoutine>,
    pub internal: [usize; 4],
}

#[repr(C)]
pub struct ProviderData {
    pub block: *mut AsyncBlock,
    pub buffer_size: usize,
    pub buffer: *mut c_void,
    pub context: *mut c_void,
}

const OP_BEGIN: u32 = 0;
const OP_DO_WORK: u32 = 1;
const OP_GET_RESULT: u32 = 2;
const OP_CANCEL: u32 = 3;
const OP_CLEANUP: u32 = 4;

#[derive(Default)]
struct CallState {
    completing: bool,
    done: bool,
    retiring: bool,
}

struct AsyncCall {
    provider: XAsyncProvider,
    context: usize,
    identity: usize,
    block: usize,
    queue: Mutex<Option<Arc<Queue>>>,
    state: Mutex<CallState>,
    finished: Condvar,
}

fn holds_call_state() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_XASYNC_HOLD").ok().is_none_or(|v| v.trim() != "0"))
}

fn call_queue(call: &AsyncCall, block: *mut AsyncBlock) -> Option<Arc<Queue>> {
    if holds_call_state() {
        return lock_unpoisoned(&call.queue).clone();
    }
    queue_from_handle(unsafe { (*block).queue })
}

impl AsyncCall {
    fn provider(
        &self,
        op: u32,
        block: *mut AsyncBlock,
        size: usize,
        buffer: *mut c_void,
    ) -> HRESULT {
        let data = ProviderData {
            block,
            buffer_size: size,
            buffer,
            context: self.context as *mut c_void,
        };
        (self.provider)(op, &data)
    }
}

static LIVE_CALLS: LazyLock<Mutex<HashMap<usize, Arc<AsyncCall>>>> = LazyLock::new(Default::default);

fn live_call(block: *mut AsyncBlock) -> Option<Arc<AsyncCall>> {
    lock_unpoisoned(&LIVE_CALLS).get(&(block as usize)).cloned()
}

fn system_area_words(block: *mut AsyncBlock) -> (&'static AtomicUsize, &'static AtomicUsize) {
    unsafe {
        let internal = std::ptr::addr_of_mut!((*block).internal).cast::<AtomicUsize>();
        (&*internal.add(1), &*internal.add(2))
    }
}

fn block_status(block: *mut AsyncBlock) -> HRESULT {
    system_area_words(block).0.load(Ordering::Acquire) as u32 as i32
}

fn zeroed(block: *mut AsyncBlock) -> bool {
    unsafe {
        let internal = std::ptr::addr_of!((*block).internal).cast::<AtomicUsize>();
        (0..4).all(|i| (*internal.add(i)).load(Ordering::Acquire) == 0)
    }
}

fn retiring(calls: &HashMap<usize, Arc<AsyncCall>>, block: *mut AsyncBlock) -> bool {
    calls.get(&(block as usize)).is_some_and(|c| lock_unpoisoned(&c.state).retiring)
}

pub fn XAsyncBegin(
    block: *mut AsyncBlock,
    context: *mut c_void,
    identity: *const c_void,
    _identity_name: *const u8,
    provider: Option<XAsyncProvider>,
) -> HRESULT {
    let Some(provider) = provider else {
        return E_INVALIDARG;
    };
    let call = match register_call(block, context, identity, provider) {
        Ok(call) => call,
        Err(hr) => return hr,
    };
    let hr = call.provider(OP_BEGIN, block, 0, std::ptr::null_mut());
    if hr < 0 {
        complete_call(block, call, hr, 0);
    }
    S_OK
}

fn register_call(
    block: *mut AsyncBlock,
    context: *mut c_void,
    identity: *const c_void,
    provider: XAsyncProvider,
) -> Result<Arc<AsyncCall>, HRESULT> {
    if block.is_null() {
        return Err(E_INVALIDARG);
    }
    let queue = holds_call_state().then(|| queue_from_handle(unsafe { (*block).queue })).flatten();
    let call = Arc::new(AsyncCall {
        provider,
        context: context as usize,
        identity: identity as usize,
        block: block as usize,
        queue: Mutex::new(queue),
        state: Mutex::default(),
        finished: Condvar::new(),
    });
    let file = |calls: &mut HashMap<usize, Arc<AsyncCall>>| {
        let (status, size) = system_area_words(block);
        status.store(E_PENDING as u32 as usize, Ordering::Release);
        size.store(0, Ordering::Release);
        calls.insert(block as usize, call.clone());
    };
    let left_behind = {
        let mut calls = lock_unpoisoned(&LIVE_CALLS);
        match calls.get(&(block as usize)) {
            None => {
                file(&mut calls);
                None
            }
            Some(prev) => {
                let mut state = lock_unpoisoned(&prev.state);
                if !(state.done && !state.retiring && zeroed(block)) {
                    return Err(E_INVALIDARG);
                }
                state.retiring = true;
                Some(Arc::clone(prev))
            }
        }
    };
    if let Some(prev) = left_behind {
        prev.provider(OP_CLEANUP, block, 0, std::ptr::null_mut());
        let mut calls = lock_unpoisoned(&LIVE_CALLS);
        file(&mut calls);
    }
    Ok(call)
}

mod deferred;
pub(crate) use deferred::Deferred;

pub fn XAsyncSchedule(block: *mut AsyncBlock, delay_ms: u32) -> HRESULT {
    extern "system" fn run_do_work(context: *mut c_void, canceled: bool) {
        let scheduled = unsafe { Arc::from_raw(context.cast_const().cast::<AsyncCall>()) };
        let block = scheduled.block as *mut AsyncBlock;
        let current = live_call(block).is_some_and(|call| Arc::ptr_eq(&call, &scheduled));
        if !current || lock_unpoisoned(&scheduled.state).completing {
            return;
        }
        let hr = if canceled {
            E_ABORT
        } else {
            scheduled.provider(OP_DO_WORK, block, 0, std::ptr::null_mut())
        };
        if hr != E_PENDING {
            complete_call(block, scheduled, hr, 0);
        }
    }
    extern "system" fn drop_call(context: *mut c_void) {
        drop(unsafe { Arc::from_raw(context.cast_const().cast::<AsyncCall>()) });
    }
    if block.is_null() {
        return E_INVALIDARG;
    }
    let Some(call) = live_call(block) else {
        return E_INVALIDARG;
    };
    if lock_unpoisoned(&call.state).retiring {
        return E_INVALIDARG;
    }
    let Some(queue) = call_queue(&call, block) else {
        return E_INVALIDARG;
    };
    let context = Arc::into_raw(call);
    queue.submit(WORK_PORT, delay_ms, QueuedCallback::owning(context.cast_mut().cast(), run_do_work, drop_call))
}

pub fn XAsyncComplete(block: *mut AsyncBlock, result: HRESULT, required_size: usize) {
    let Some(call) = live_call(block) else { return };
    complete_call(block, call, result, required_size);
}

fn complete_with_context(block: *mut AsyncBlock, expected_context: usize, result: HRESULT, required_size: usize) {
    let Some(call) = live_call(block) else { return };
    if call.context != expected_context {
        return;
    }
    complete_call(block, call, result, required_size);
}

fn complete_call(block: *mut AsyncBlock, call: Arc<AsyncCall>, result: HRESULT, required_size: usize) {
    if result == E_PENDING {
        return;
    }
    {
        let mut state = lock_unpoisoned(&call.state);
        if state.completing {
            return;
        }
        state.completing = true;
    }
    let held = lock_unpoisoned(&call.queue).take();
    let routine = unsafe { (*block).callback };
    let queue = routine.and_then(|_| {
        if holds_call_state() {
            held
        } else {
            queue_from_handle(unsafe { (*block).queue })
        }
    });
    let (status, size) = system_area_words(block);
    let ends = result < 0 || required_size == 0;
    if ends {
        call.provider(OP_CLEANUP, block, 0, std::ptr::null_mut());
    }
    {
        let mut calls = lock_unpoisoned(&LIVE_CALLS);
        let mut state = lock_unpoisoned(&call.state);
        if ends && calls.get(&(block as usize)).is_some_and(|listed| Arc::ptr_eq(listed, &call)) {
            calls.remove(&(block as usize));
        }
        size.store(required_size, Ordering::Release);
        status.store(result as u32 as usize, Ordering::Release);
        state.done = true;
        call.finished.notify_all();
    }
    if let Some(routine) = routine {
        let task = QueuedCallback::completion(block, routine);
        match queue {
            Some(queue) if queue.submit(COMPLETION_PORT, 0, task) == S_OK => {}
            _ => task.run(true),
        }
    }
}

pub fn XAsyncGetStatus(block: *mut AsyncBlock, wait: bool) -> HRESULT {
    if block.is_null() {
        return E_INVALIDARG;
    }
    let call = {
        let calls = lock_unpoisoned(&LIVE_CALLS);
        let call = calls.get(&(block as usize)).cloned();
        if call.as_ref().is_some_and(|c| lock_unpoisoned(&c.state).retiring) {
            return E_ILLEGAL_METHOD_CALL;
        }
        if !wait {
            return block_status(block);
        }
        call
    };
    if let Some(call) = call {
        let _asked = waits::Asked::wanted("XAsyncGetStatus, asked to wait");
        let state = lock_unpoisoned(&call.state);
        drop(call.finished.wait_while(state, |s| !s.done));
    }
    block_status(block)
}

pub fn XAsyncGetResultSize(block: *mut AsyncBlock, out: *mut usize) -> HRESULT {
    if block.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let calls = lock_unpoisoned(&LIVE_CALLS);
    if retiring(&calls, block) {
        return E_ILLEGAL_METHOD_CALL;
    }
    let hr = block_status(block);
    if hr >= 0 {
        unsafe { out.write(system_area_words(block).1.load(Ordering::Acquire)) };
    }
    hr
}

pub fn XAsyncCancel(block: *mut AsyncBlock) {
    if let Some(call) = live_call(block) {
        if lock_unpoisoned(&call.state).completing {
            return;
        }
        call.provider(OP_CANCEL, block, 0, std::ptr::null_mut());
        complete_call(block, call, E_ABORT, 0);
    }
}

pub fn XAsyncGetResult(
    block: *mut AsyncBlock,
    identity: *const c_void,
    buffer_size: usize,
    buffer: *mut c_void,
    used: *mut usize,
) -> HRESULT {
    if block.is_null() {
        return E_INVALIDARG;
    }
    let (call, size) = {
        let mut calls = lock_unpoisoned(&LIVE_CALLS);
        if retiring(&calls, block) {
            return E_ILLEGAL_METHOD_CALL;
        }
        let hr = block_status(block);
        let size = system_area_words(block).1.load(Ordering::Acquire);
        if hr < 0 || size == 0 {
            if hr >= 0 && !used.is_null() {
                unsafe { used.write(0) };
            }
            return hr;
        }
        let Some(call) = calls.get(&(block as usize)) else {
            return E_ILLEGAL_METHOD_CALL;
        };
        if call.identity != identity as usize {
            return E_INVALIDARG;
        }
        if buffer_size < size || buffer.is_null() {
            return E_NOT_SUFFICIENT_BUFFER;
        }
        (calls.remove(&(block as usize)).expect("listed: checked above"), size)
    };
    let hr = call.provider(OP_GET_RESULT, block, buffer_size, buffer);
    if !used.is_null() {
        unsafe { used.write(size) };
    }
    call.provider(OP_CLEANUP, block, 0, std::ptr::null_mut());
    hr
}

pub fn finished(block: *mut AsyncBlock, identity: *const c_void, hr: HRESULT) -> HRESULT {
    finished_with(
        block,
        identity,
        if hr < 0 { Err(hr) } else { Ok(Vec::new()) },
    )
}

pub fn finished_with(
    block: *mut AsyncBlock,
    identity: *const c_void,
    result: Result<Vec<u8>, HRESULT>,
) -> HRESULT {
    type Data = Result<Vec<u8>, HRESULT>;
    extern "system" fn provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        let result = data.context.cast::<Data>();
        match op {
            OP_CLEANUP => drop(unsafe { Box::from_raw(result) }),
            OP_BEGIN => {
                let (hr, len) = match unsafe { &*result } {
                    Ok(bytes) => (S_OK, bytes.len()),
                    Err(hr) => (*hr, 0),
                };
                XAsyncComplete(data.block, hr, len);
            }
            OP_GET_RESULT => unsafe {
                if let Ok(bytes) = &*result {
                    data.buffer
                        .cast::<u8>()
                        .copy_from(bytes.as_ptr(), bytes.len());
                }
            },
            _ => {}
        }
        S_OK
    }
    let context = Box::into_raw(Box::new(result));
    let hr = XAsyncBegin(
        block,
        context.cast(),
        identity,
        std::ptr::null(),
        Some(provider),
    );
    if hr < 0 {
        drop(unsafe { Box::from_raw(context) });
    }
    hr
}

pub fn finish_after_work(
    block: *mut AsyncBlock,
    identity: *const c_void,
    work: impl FnOnce() -> Result<Vec<u8>, HRESULT> + Send + 'static,
) -> HRESULT {
    type WorkFn = Box<dyn FnOnce() -> Result<Vec<u8>, HRESULT> + Send>;
    struct PendingData {
        inner: Mutex<(Option<WorkFn>, Vec<u8>)>,
        cleaned: AtomicBool,
    }
    extern "system" fn provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        let state = data.context.cast::<PendingData>();
        match op {
            OP_CLEANUP => {
                let state = unsafe { Arc::from_raw(state) };
                state.cleaned.store(true, Ordering::Release);
            }
            OP_BEGIN => {
                let worker_state = unsafe {
                    Arc::increment_strong_count(state);
                    Arc::from_raw(state)
                };
                let work = lock_unpoisoned(&worker_state.inner).0.take();
                let (block, context) = (data.block as usize, Arc::as_ptr(&worker_state) as usize);
                std::thread::spawn(move || {
                    coroq_telemetry::thread_name("xasync: asynchronous work");
                    crate::modules::system::placement::title_thread();
                    let result = work.map_or(Err(E_ABORT), |work| work());
                    if worker_state.cleaned.load(Ordering::Acquire) {
                        return;
                    }
                    let (hr, len) = match &result {
                        Ok(bytes) => (S_OK, bytes.len()),
                        Err(hr) => (*hr, 0),
                    };
                    if let Ok(bytes) = result {
                        lock_unpoisoned(&worker_state.inner).1 = bytes;
                    }
                    complete_with_context(block as *mut AsyncBlock, context, hr, len);
                });
            }
            OP_GET_RESULT => unsafe {
                let inner = lock_unpoisoned(&(*state).inner);
                data.buffer
                    .cast::<u8>()
                    .copy_from(inner.1.as_ptr(), inner.1.len());
            },
            _ => {}
        }
        S_OK
    }
    let state = Arc::new(PendingData {
        inner: Mutex::new((Some(Box::new(work)), Vec::new())),
        cleaned: AtomicBool::new(false),
    });
    let context = Arc::into_raw(state);
    let hr = XAsyncBegin(block, context.cast_mut().cast(), identity, std::ptr::null(), Some(provider));
    if hr < 0 {
        drop(unsafe { Arc::from_raw(context) });
    }
    hr
}

pub fn result<T>(block: *mut AsyncBlock, identity: *const c_void, out: *mut T) -> HRESULT {
    XAsyncGetResult(
        block,
        identity,
        size_of::<T>(),
        out.cast(),
        std::ptr::null_mut(),
    )
}

pub unsafe trait FlatBytes: Copy {}

macro_rules! impl_flat_bytes {
    ($($t:ty),+ $(,)?) => {
        $(
            unsafe impl FlatBytes for $t {}
        )+
    };
}
impl_flat_bytes!(u8, i8, u16, i16, u32, i32, u64, i64, usize, isize);

unsafe impl<T> FlatBytes for *const T {}
unsafe impl<T> FlatBytes for *mut T {}

pub fn bytes<T: FlatBytes>(value: T) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts((&raw const value).cast::<u8>(), size_of::<T>()) }.to_vec()
}

type XAsyncWork = extern "system" fn(*mut AsyncBlock) -> HRESULT;

pub fn XAsyncRun(block: *mut AsyncBlock, work: Option<XAsyncWork>) -> HRESULT {
    extern "system" fn provider(op: u32, data: *const ProviderData) -> HRESULT {
        let data = unsafe { &*data };
        match op {
            OP_BEGIN => XAsyncSchedule(data.block, 0),
            OP_DO_WORK => {
                let work = unsafe { std::mem::transmute::<*mut c_void, XAsyncWork>(data.context) };
                work(data.block)
            }
            _ => S_OK,
        }
    }
    let Some(work) = work else {
        return E_INVALIDARG;
    };
    let identity = XAsyncRun as *const c_void;
    XAsyncBegin(
        block,
        work as *mut c_void,
        identity,
        std::ptr::null(),
        Some(provider),
    )
}

pub static OBJECT: Object = Object::new("task queue", &TASK_QUEUE_METHODS);

pub const INTERFACES: &[Interface] = &[(PROVIDER, PROVIDER, &OBJECT)];

type This = *const Object;
extern "system" fn x_async_get_status(_: This, b: *mut AsyncBlock, wait: u8) -> HRESULT {
    XAsyncGetStatus(b, wait != 0)
}
extern "system" fn x_async_get_result_size(_: This, b: *mut AsyncBlock, out: *mut usize) -> HRESULT {
    XAsyncGetResultSize(b, out)
}
extern "system" fn x_async_cancel(_: This, b: *mut AsyncBlock) {
    XAsyncCancel(b)
}
extern "system" fn x_async_run(_: This, b: *mut AsyncBlock, work: Option<XAsyncWork>) -> HRESULT {
    XAsyncRun(b, work)
}
extern "system" fn x_async_begin(
    _: This,
    b: *mut AsyncBlock,
    context: *mut c_void,
    identity: *const c_void,
    name: *const u8,
    provider: Option<XAsyncProvider>,
) -> HRESULT {
    XAsyncBegin(b, context, identity, name, provider)
}
extern "system" fn x_async_schedule(_: This, b: *mut AsyncBlock, delay: u32) -> HRESULT {
    XAsyncSchedule(b, delay)
}
extern "system" fn x_async_complete(_: This, b: *mut AsyncBlock, hr: HRESULT, size: usize) {
    XAsyncComplete(b, hr, size)
}
extern "system" fn x_async_get_result(
    _: This,
    b: *mut AsyncBlock,
    identity: *const c_void,
    size: usize,
    buffer: *mut c_void,
    used: *mut usize,
) -> HRESULT {
    XAsyncGetResult(b, identity, size, buffer, used)
}
extern "system" fn x_task_queue_create(
    _: This,
    work: u32,
    completion: u32,
    out: *mut *const Queue,
) -> HRESULT {
    XTaskQueueCreate(work, completion, out)
}
extern "system" fn x_task_queue_create_composite(
    _: This,
    work: *const c_void,
    completion: *const c_void,
    out: *mut *const Queue,
) -> HRESULT {
    XTaskQueueCreateComposite(work, completion, out)
}
extern "system" fn x_task_queue_get_port(
    _: This,
    q: *const Queue,
    port: u32,
    out: *mut *const c_void,
) -> HRESULT {
    XTaskQueueGetPort(q, port, out)
}
extern "system" fn x_task_queue_duplicate_handle(_: This, q: *const Queue, out: *mut *const Queue) -> HRESULT {
    XTaskQueueDuplicateHandle(q, out)
}
extern "system" fn x_task_queue_dispatch(_: This, q: *const Queue, port: u32, timeout: u32) -> bool {
    XTaskQueueDispatch(q, port, timeout)
}
extern "system" fn x_task_queue_close_handle(_: This, q: *const Queue) {
    XTaskQueueCloseHandle(q)
}
extern "system" fn x_task_queue_submit_callback(
    _: This,
    q: *const Queue,
    port: u32,
    context: *mut c_void,
    callback: Option<XTaskQueueCallback>,
) -> HRESULT {
    XTaskQueueSubmitDelayedCallback(q, port, 0, context, callback)
}
extern "system" fn x_task_queue_submit_delayed_callback(
    _: This,
    q: *const Queue,
    port: u32,
    delay: u32,
    context: *mut c_void,
    callback: Option<XTaskQueueCallback>,
) -> HRESULT {
    XTaskQueueSubmitDelayedCallback(q, port, delay, context, callback)
}
extern "system" fn x_task_queue_terminate(
    _: This,
    q: *const Queue,
    wait: u8,
    context: *mut c_void,
    callback: Option<XTaskQueueTerminatedCallback>,
) -> HRESULT {
    XTaskQueueTerminate(q, wait != 0, context, callback)
}
extern "system" fn x_task_queue_register_monitor(
    _: This,
    q: *const Queue,
    context: *mut c_void,
    callback: Option<XTaskQueueMonitorCallback>,
    token: *mut u64,
) -> HRESULT {
    XTaskQueueRegisterMonitor(q, context, callback, token)
}
extern "system" fn x_task_queue_unregister_monitor(_: This, q: *const Queue, token: u64) {
    XTaskQueueUnregisterMonitor(q, token)
}
extern "system" fn x_task_queue_get_current_process_task_queue(_: This, out: *mut *const Queue) -> bool {
    XTaskQueueGetCurrentProcessTaskQueue(out)
}
extern "system" fn x_task_queue_set_current_process_task_queue(_: This, q: *const Queue) {
    XTaskQueueSetCurrentProcessTaskQueue(q)
}
extern "system" fn check_thread_not_time_critical(_: This) {}

static TASK_QUEUE_METHODS: Methods<31> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    x_async_get_status as *const (),
    x_async_get_result_size as *const (),
    x_async_cancel as *const (),
    x_async_run as *const (),
    x_async_begin as *const (),
    missing::<8> as *const (),
    x_async_schedule as *const (),
    x_async_complete as *const (),
    x_async_get_result as *const (),
    x_task_queue_create as *const (),
    x_task_queue_create_composite as *const (),
    x_task_queue_get_port as *const (),
    x_task_queue_duplicate_handle as *const (),
    x_task_queue_dispatch as *const (),
    x_task_queue_close_handle as *const (),
    x_task_queue_submit_callback as *const (),
    x_task_queue_submit_delayed_callback as *const (),
    missing::<20> as *const (),
    missing::<21> as *const (),
    x_task_queue_terminate as *const (),
    x_task_queue_register_monitor as *const (),
    x_task_queue_unregister_monitor as *const (),
    x_task_queue_get_current_process_task_queue as *const (),
    x_task_queue_set_current_process_task_queue as *const (),
    missing::<27> as *const (),
    missing::<28> as *const (),
    check_thread_not_time_critical as *const (),
    missing::<30> as *const (),
]);

#[cfg(test)]
mod tests;
