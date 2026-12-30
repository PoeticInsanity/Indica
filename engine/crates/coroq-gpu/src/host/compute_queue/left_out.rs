// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::panic::Location;
use std::sync::atomic::{AtomicU8, Ordering};

use super::deferred_record::{Chunk, Command};
use super::*;
use crate::host::middle::Word;

const RUNS: u8 = 0;
const APART: u8 = 1 << 6;
const OVER: u8 = 1 << 7;

#[derive(Default)]
pub(super) struct LeftOut(AtomicU8);

impl LeftOut {
    pub(super) fn forget(&self) {
        self.0.store(RUNS, Ordering::Relaxed);
    }

    pub(super) fn leaves_nothing(&self) -> bool {
        self.0.load(Ordering::Relaxed) == RUNS
    }

    #[inline]
    pub(super) fn is_over(&self) -> bool {
        self.0.load(Ordering::Relaxed) & OVER != 0
    }

    fn ends_apart(&self) -> bool {
        self.0.swap(RUNS, Ordering::Relaxed) & APART != 0
    }

    #[inline]
    pub(super) fn before(&self, chunk: &mut Chunk, command: &Command) {
        if self.is_over() && command.can_be_left_out() {
            chunk.put(becomes(self.ends_apart(), None));
        }
    }

    #[inline]
    pub(super) fn before_direct(&self, list: &ID3D12GraphicsCommandList7) {
        if self.is_over() && !self.ends_apart() {
            issue(list, None);
        }
    }
}

fn becomes(apart: bool, word: Option<Word>) -> Command {
    if apart { Command::Apart(word) } else { Command::LeftOut(word) }
}

impl<T> Recording<T> {
    #[track_caller]
    pub(crate) fn leaves_out(&self, word: Word, kind: u64) {
        let apart = self.goes_apart(kind);
        let asked = 1 + word.place() | if apart { APART } else { RUNS };
        let before = self.left_out.0.swap(asked, Ordering::Relaxed);
        if before & !OVER != asked {
            self.left_out_becomes(apart, Some(word));
        }
    }

    #[inline]
    pub(crate) fn leaves_out_to_here(&self) {
        self.left_out.0.fetch_or(OVER, Ordering::Relaxed);
    }

    #[inline]
    #[track_caller]
    pub(super) fn leaves_nothing_out(&self) {
        if self.left_out.is_over() {
            let apart = self.left_out.ends_apart();
            self.left_out_becomes(apart, None);
        }
    }

    #[track_caller]
    fn left_out_becomes(&self, apart: bool, word: Option<Word>) {
        self.spend(crate::host::arc::commands::STATE);
        if self.capture_wide(|_| becomes(apart, word)) || apart && word.is_none() {
            return;
        }
        self.left_out.0.fetch_and(!APART, Ordering::Relaxed);
        let _kept = self.keep_contents();
        issue(self.seven(Location::caller()), word);
    }
}

pub(super) fn issue(list: &ID3D12GraphicsCommandList7, word: Option<Word>) {
    #[cfg(test)]
    tests::is_issued(list, word);
    unsafe {
        match word {
            Some(word) => list.SetPredication(word.buffer(), word.offset(), D3D12_PREDICATION_OP_NOT_EQUAL_ZERO),
            None => list.SetPredication(None, 0, D3D12_PREDICATION_OP_EQUAL_ZERO),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::again;
    use super::super::rate::tests::{Lists, buffer, lists};
    use super::*;
    use crate::submission::barriers::{ACCESS_COPY_DEST, GlobalBarrier, SYNC_COPY};
    use std::sync::atomic::AtomicU64;

    static ISSUED: std::sync::Mutex<Vec<(usize, Option<u8>)>> = std::sync::Mutex::new(Vec::new());

    pub(in crate::host::compute_queue) fn place_of(list: &impl windows::core::Interface) -> usize {
        list.cast::<windows::core::IUnknown>().expect("an object").as_raw() as usize
    }

    pub(super) fn is_issued(list: &ID3D12GraphicsCommandList7, word: Option<Word>) {
        let place = place_of(list);
        ISSUED.lock().unwrap_or_else(|e| e.into_inner()).push((place, word.map(Word::place)));
    }

    pub(in crate::host::compute_queue) fn issued_on(place: usize) -> Vec<Option<u8>> {
        let mut issued = ISSUED.lock().unwrap_or_else(|e| e.into_inner());
        issued.extract_if(.., |(list, _)| *list == place).map(|(_, word)| word).collect()
    }

    const WORDS: [u64; 2] = [0, 1];
    const NUMBERS: [u32; 8] = [11, 12, 13, 14, 15, 16, 17, 18];

    struct Copies {
        lists: Lists,
        from: ID3D12Resource,
        to: ID3D12Resource,
        words: [Word; 2],
        kind: u64,
    }

    fn uploaded<T: Copy>(device: &ID3D12Device, values: &[T]) -> ID3D12Resource {
        let upload = buffer(device, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        let mut at = std::ptr::null_mut();
        unsafe {
            upload.Map(0, None, Some(&mut at)).expect("mapped");
            at.cast::<T>().copy_from_nonoverlapping(values.as_ptr(), values.len());
            upload.Unmap(0, None);
        }
        upload
    }

    fn copies(device: &ID3D12Device, deferred: bool) -> Copies {
        static KIND: AtomicU64 = AtomicU64::new(1);
        Copies {
            lists: lists(device, deferred),
            from: uploaded(device, &NUMBERS),
            to: buffer(device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST),
            words: Word::two_for_test(uploaded(device, &WORDS)),
            kind: KIND.fetch_add(1, Ordering::Relaxed),
        }
    }

    impl Copies {
        fn copy(&self, n: u64) {
            self.lists.list.copy_buffer(&self.to, 4 * n, &self.from, 4 * n, 4);
        }

        fn left_out(&self, word: usize, n: u64) {
            self.lists.list.leaves_out(self.words[word], self.kind);
            self.copy(n);
            self.lists.list.leaves_out_to_here();
        }

        fn close(&self) {
            self.lists.list.leaves_nothing_out();
            unsafe { self.lists.list.lifecycle().Close() }.expect("closed");
        }

        fn issued(&self) -> Vec<Option<u8>> {
            issued_on(self.lists.place)
        }

        fn closes_in_packets(&self) {
            assert!(self.lists.list.close_deferred(None, false) && self.lists.list.join());
        }

        fn closes_in_packets_played_elsewhere(&self) {
            let (closed, played) = std::sync::mpsc::channel();
            assert!(self.lists.list.close_deferred(Some(Box::new(move || drop(closed.send(())))), false));
            played.recv_timeout(std::time::Duration::from_secs(60)).expect("closed by a thread that records");
            assert!(self.lists.list.join());
        }

        fn opens_again(&self) {
            self.lists.list.clear();
            self.lists.open_again();
        }

        fn goes_a_first_time(&self) {
            self.left_out(0, 1);
            self.closes_in_packets();
            assert!(!self.lists.list.was_written_past() && self.lists.list.written_again().is_none());
            assert_eq!(self.issued(), [Some(0), None], "as before until it is known to be kept whole");
            self.opens_again();
        }

        fn wait(&self) {
            self.lists.list7.global_barrier(GlobalBarrier { sync: [SYNC_COPY; 2], access: [ACCESS_COPY_DEST; 2] });
        }

        fn read_after(&self, device: &ID3D12Device, list: ID3D12CommandList) -> Vec<u32> {
            unsafe {
                let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("queue");
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
                queue.ExecuteCommandLists(&[Some(list)]);
                queue.Signal(&fence, 1).expect("signal");
                fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).expect("done");
                let mut at = std::ptr::null_mut();
                self.to.Map(0, None, Some(&mut at)).expect("mapped");
                let read = std::slice::from_raw_parts(at.cast::<u32>(), NUMBERS.len()).to_vec();
                self.to.Unmap(0, None);
                read
            }
        }
    }

    #[test]
    fn a_run_of_draws_is_left_out_with_one_word() {
        let device = crate::host::software_device();
        for deferred in [false, true] {
            let l = copies(&device, deferred);
            l.copy(0);
            l.left_out(0, 1);
            l.lists.list.topology(4);
            l.left_out(0, 2);
            l.copy(3);
            l.copy(4);
            l.left_out(1, 5);
            l.left_out(0, 6);
            let _own: &ID3D12GraphicsCommandList = &l.lists.list;
            l.left_out(0, 7);
            l.close();
            let once_more: &[Option<u8>] = if deferred { &[] } else { &[Some(0), None] };
            let after = [Some(1), Some(0), None, Some(0), None];
            let issued = [&[Some(0), None], once_more, &after].concat();
            assert_eq!(l.issued(), issued, "deferred {deferred}");
            l.lists.list.clear();
            l.lists.open_again();
            l.copy(0);
            l.close();
            assert_eq!(l.issued(), [None; 0], "deferred {deferred}: a list starts with nothing left out");
        }
    }

    #[test]
    fn a_word_is_told_of_its_list_whichever_thread_plays_it() {
        let device = crate::host::software_device();
        again::FORCED.set(Some(again::Asked::All));
        for elsewhere in [false, true] {
            let l = copies(&device, true);
            l.left_out(0, 1);
            if elsewhere { l.closes_in_packets_played_elsewhere() } else { l.closes_in_packets() }
            assert_eq!(l.issued(), [Some(0), None], "elsewhere {elsewhere}");
        }
        again::FORCED.set(None);
    }

    #[test]
    fn what_is_left_out_is_what_was_asked_for_and_nothing_after_it() {
        let device = crate::host::software_device();
        for deferred in [false, true] {
            let l = copies(&device, deferred);
            l.left_out(1, 0);
            l.left_out(1, 1);
            l.copy(2);
            l.left_out(0, 3);
            l.left_out(1, 4);
            l.left_out(0, 5);
            l.left_out(1, 6);
            unsafe { l.lists.list.CopyBufferRegion(&l.to, 28, &l.from, 28, 4) };
            l.close();
            let read = l.read_after(&device, l.lists.list.direct_list());
            assert_eq!(read, [0, 0, 13, 14, 0, 16, 0, 18], "deferred {deferred}");
        }
    }

    #[test]
    fn a_list_written_a_second_time_holds_neither_what_is_left_out_nor_its_waits_and_the_first_asks_for_nothing() {
        let device = crate::host::software_device();
        again::FORCED.set(Some(again::Asked::All));
        let l = copies(&device, true);
        l.goes_a_first_time();
        l.copy(0);
        l.wait();
        l.left_out(0, 1);
        l.wait();
        l.left_out(0, 2);
        l.wait();
        l.copy(3);
        l.left_out(1, 4);
        l.wait();
        l.left_out(0, 5);
        l.copy(6);
        l.left_out(1, 7);
        l.closes_in_packets();
        assert!(!l.lists.list.was_written_past());
        let second = lists(&device, false);
        let list = second.list.lifecycle();
        let told = l.lists.list.written_again_onto(&list.cast().expect("list 7"));
        unsafe { list.Close() }.expect("closed");
        assert_eq!(issued_on(second.place), [Some(1), None, Some(1), None], "only what may yet be drawn again stands behind a word");
        assert_eq!((told.absent, told.waits_gone), (3, 2));
        assert_eq!(l.read_after(&device, second.list.direct_list()), [11, 0, 0, 14, 0, 0, 17, 0], "the second");
        assert_eq!(l.read_after(&device, l.lists.list.direct_list()), NUMBERS, "the first");
        again::FORCED.set(None);
    }

    #[test]
    fn a_kind_of_list_with_few_launches_to_leave_out_goes_again_as_it_is_where_only_dense_ones_are_asked_for() {
        let device = crate::host::software_device();
        for (asked, is_written_again) in [(again::Asked::Dense, false), (again::Asked::All, true)] {
            again::FORCED.set(Some(asked));
            let l = copies(&device, true);
            l.goes_a_first_time();
            again::holds_few(l.kind);
            l.copy(0);
            l.left_out(0, 1);
            l.closes_in_packets();
            assert!(!l.lists.list.was_written_past());
            assert_eq!(l.issued().is_empty(), is_written_again, "{asked:?}: the title's own list holds a word or none");
            assert!(is_written_again || l.lists.list.written_again().is_none(), "{asked:?}");
        }
        again::FORCED.set(None);
    }

    #[test]
    fn a_list_with_a_part_written_past_its_packets_goes_again_as_it_is_from_the_next_time_on() {
        let device = crate::host::software_device();
        again::FORCED.set(Some(again::Asked::All));
        let l = copies(&device, true);
        l.goes_a_first_time();
        l.copy(0);
        l.left_out(0, 1);
        drop(l.lists.list.native_section());
        l.left_out(1, 2);
        l.closes_in_packets();
        assert!(l.lists.list.was_written_past() && l.lists.list.written_again().is_none());
        assert_eq!(l.read_after(&device, l.lists.list.direct_list())[..3], [11, 12, 0], "the first, then as before");
        l.opens_again();
        l.left_out(1, 3);
        l.closes_in_packets();
        assert!(!l.lists.list.was_written_past() && l.lists.list.written_again().is_none(), "known from the start");
        assert_eq!(l.read_after(&device, l.lists.list.direct_list())[3], 0);
        again::FORCED.set(None);
    }
}
