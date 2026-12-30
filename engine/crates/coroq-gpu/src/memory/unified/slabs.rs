// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device3, ID3D12Heap, ID3D12Resource};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEM_REPLACE_PLACEHOLDER, MapViewOfFile3, PAGE_READWRITE, SEC_COMMIT,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::memory::streamed::card_pieces::{give, take_range};

pub(crate) const GRAIN: usize = 64 << 10;
pub(super) const SLAB: usize = 8 << 20;
const GRAINS: u32 = (SLAB / GRAIN) as u32;
const SPARE: usize = 2;
const SMALL_PAGE: usize = 4 << 10;
const SEC_64K_PAGES: u32 = 0x8_0000;
const WAIT: Duration = if cfg!(test) { Duration::from_secs(10) } else { Duration::from_millis(12) };
const HELD_BACK: Duration = Duration::from_secs(5);

pub(super) struct Section(HANDLE);

unsafe impl Send for Section {}
unsafe impl Sync for Section {}

impl Section {
    pub(super) fn new(len: usize) -> Option<Section> {
        type Make = unsafe extern "system" fn(
            HANDLE,
            *const c_void,
            u32,
            u32,
            u32,
            u64,
            *const u16,
            *mut c_void,
            u32,
        ) -> HANDLE;
        static MAKE: OnceLock<Option<Make>> = OnceLock::new();
        let make = *MAKE.get_or_init(|| {
            let found = unsafe { crate::platform::proc_address("kernelbase.dll", c"CreateFileMapping2") };
            found.map(|at| unsafe { std::mem::transmute::<*const c_void, Make>(at) })
        });
        let (none, unnamed) = (std::ptr::null(), std::ptr::null());
        let large = make.map_or(std::ptr::null_mut(), |make| unsafe {
            let how = SEC_COMMIT | SEC_64K_PAGES;
            make(
                INVALID_HANDLE_VALUE,
                none,
                FILE_MAP_ALL_ACCESS,
                PAGE_READWRITE,
                how,
                len as u64,
                unnamed,
                std::ptr::null_mut(),
                0,
            )
        });
        let handle = if large.is_null() {
            let (high, low) = ((len as u64 >> 32) as u32, len as u32);
            unsafe {
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE | SEC_COMMIT,
                    high,
                    low,
                    unnamed,
                )
            }
        } else {
            large
        };
        (!handle.is_null()).then_some(Section(handle))
    }

    fn view(&self, place: usize, offset: usize, len: usize) -> usize {
        let how = if place == 0 { 0 } else { MEM_REPLACE_PLACEHOLDER };
        let place = place as *const c_void;
        let view = unsafe {
            MapViewOfFile3(
                self.0,
                GetCurrentProcess(),
                place,
                offset as u64,
                len,
                how,
                PAGE_READWRITE,
                std::ptr::null_mut(),
                0,
            )
        };
        view.Value as usize
    }

    pub(super) fn seen(&self, offset: usize, len: usize) -> Option<View> {
        let at = self.view(0, offset, len);
        (at != 0).then_some(View(at))
    }

    pub(super) fn number(&self) -> usize {
        self.0 as usize
    }

    pub(super) fn kept(self) -> HANDLE {
        std::mem::ManuallyDrop::new(self).0
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct Slab {
    heap: ID3D12Heap,
    _whole: View,
    section: Section,
}

pub(super) struct View(usize);

impl View {
    #[cfg(test)]
    pub(super) fn of(section: usize, len: usize) -> Option<View> {
        std::mem::ManuallyDrop::new(Section(section as HANDLE)).seen(0, len)
    }

    pub(super) fn at(&self) -> usize {
        self.0
    }

    pub(super) fn opened(&self, len: u64) -> windows::core::Result<ID3D12Heap> {
        let host = crate::host::host().ok_or_else(windows::core::Error::empty)?;
        let device: ID3D12Device3 = host.device.cast()?;
        let heap: ID3D12Heap = unsafe { device.OpenExistingHeapFromAddress(self.0 as *const c_void)? };
        if unsafe { heap.GetDesc() }.SizeInBytes < len {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        Ok(heap)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        super::unmapped(self.0, 0);
    }
}

impl Slab {
    fn new() -> Option<Slab> {
        let section = Section::new(SLAB)?;
        let whole = section.seen(0, SLAB)?;
        for page in (0..SLAB).step_by(SMALL_PAGE) {
            unsafe { ((whole.at() + page) as *mut u8).write_volatile(0) };
        }
        match whole.opened(SLAB as u64) {
            Ok(heap) => Some(Slab { heap, _whole: whole, section }),
            Err(error) => {
                tracing::warn!(%error, len = SLAB, "unified memory: the host would not open memory of the PC for the card");
                None
            }
        }
    }
}

struct Slabs {
    held: Vec<(Arc<Slab>, BTreeMap<u32, u32>)>,
    wanted: bool,
    held_back: Option<Instant>,
}

static SLABS: Mutex<Slabs> = Mutex::new(Slabs { held: Vec::new(), wanted: false, held_back: None });
static MADE: Condvar = Condvar::new();
static WANTED: Condvar = Condvar::new();

const EVER: usize = 0;
const LONGEST_US: usize = 1;
const WAITED_US: usize = 2;
const NO_ROOM: usize = 3;
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn slabs() -> MutexGuard<'static, Slabs> {
    SLABS.lock().unwrap_or_else(|e| e.into_inner())
}

fn best_fit<'a>(held: impl Iterator<Item = &'a BTreeMap<u32, u32>>, grains: u32) -> Option<(usize, u32)> {
    let mut best: Option<(u32, usize, u32)> = None;
    for (i, free) in held.enumerate() {
        for (&first, &n) in free {
            if n == grains {
                return Some((i, first));
            }
            if n > grains && best.is_none_or(|best| n < best.0) {
                best = Some((n, i, first));
            }
        }
    }
    best.map(|(_, i, first)| (i, first))
}

impl Slabs {
    fn take(&mut self, grains: u32) -> Option<Span> {
        let (i, first) = best_fit(self.held.iter().map(|(_, free)| free), grains)?;
        let (slab, free) = &mut self.held[i];
        take_range(free, first, grains);
        Some(Span { slab: slab.clone(), first, grains })
    }

    fn empty(&self) -> usize {
        self.held.iter().filter(|(_, free)| free.get(&0) == Some(&GRAINS)).count()
    }

    fn want(&mut self) {
        if !self.wanted && self.held_back.is_none_or(|until| Instant::now() >= until) {
            self.wanted = true;
            WANTED.notify_one();
        }
    }
}

fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        if let Err(error) = std::thread::Builder::new().name("coroq-unified".to_owned()).spawn(make) {
            tracing::warn!(%error, "unified memory: the thread that opens it could not start; the title's memory is copied for the card");
        }
    });
}

fn make() {
    let mut slabs = slabs();
    loop {
        while !slabs.wanted {
            slabs = WANTED.wait(slabs).unwrap_or_else(|e| e.into_inner());
        }
        drop(slabs);
        let began = Instant::now();
        let made = Slab::new();
        let spent = began.elapsed().as_micros() as u64;
        slabs = self::slabs();
        match made {
            Some(slab) => {
                COUNT[EVER].fetch_add(1, Relaxed);
                COUNT[LONGEST_US].fetch_max(spent, Relaxed);
                slabs.held.push((Arc::new(slab), BTreeMap::from([(0, GRAINS)])));
                slabs.held_back = None;
                slabs.wanted = slabs.empty() < SPARE;
            }
            None => {
                slabs.held_back = Some(Instant::now() + HELD_BACK);
                slabs.wanted = false;
            }
        }
        MADE.notify_all();
    }
}

pub(super) fn room(len: usize) -> Option<Arc<Span>> {
    debug_assert!(len.is_multiple_of(GRAIN) && (GRAIN..=SLAB).contains(&len));
    start();
    let began = Instant::now();
    let grains = (len / GRAIN) as u32;
    let mut slabs = slabs();
    loop {
        if let Some(span) = slabs.take(grains) {
            if slabs.empty() == 0 {
                slabs.want();
            }
            COUNT[WAITED_US].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
            return Some(Arc::new(span));
        }
        slabs.want();
        let left = WAIT.saturating_sub(began.elapsed());
        if left.is_zero() || !slabs.wanted {
            COUNT[NO_ROOM].fetch_add(1, Relaxed);
            return None;
        }
        slabs = MADE.wait_timeout(slabs, left).unwrap_or_else(|e| e.into_inner()).0;
    }
}

pub(crate) struct Span {
    slab: Arc<Slab>,
    first: u32,
    grains: u32,
}

impl Span {
    fn offset(&self) -> usize {
        self.first as usize * GRAIN
    }

    pub(crate) fn len(&self) -> usize {
        self.grains as usize * GRAIN
    }

    pub(super) fn ours(&self) -> Option<View> {
        self.slab.section.seen(self.offset(), self.len())
    }

    pub(super) fn shown_at(&self, place: usize) -> bool {
        self.slab.section.view(place, self.offset(), self.len()) == place
    }

    pub(crate) fn buffer(&self) -> windows::core::Result<ID3D12Resource> {
        crate::memory::hybrid::direct_reads::buffer_in(&self.slab.heap, self.offset() as u64, self.len())
    }

    #[cfg(test)]
    pub(super) fn leaves_the_card_and_returns(&self, host: &crate::host::Host) {
        use windows::Win32::Graphics::Direct3D12::ID3D12Pageable;
        let heap = [Some(self.slab.heap.cast::<ID3D12Pageable>().expect("pageable"))];
        unsafe { host.device.Evict(&heap) }.expect("evicted");
        unsafe { host.device.MakeResident(&heap) }.expect("resident again");
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let mut slabs = slabs();
        let Some(i) = slabs.held.iter().position(|(slab, _)| Arc::ptr_eq(slab, &self.slab)) else { return };
        give(&mut slabs.held[i].1, self.first, self.grains);
        let gone =
            (slabs.held[i].1.get(&0) == Some(&GRAINS) && slabs.empty() > SPARE).then(|| slabs.held.swap_remove(i));
        drop(slabs);
        if let Some(gone) = gone {
            crate::host::let_go_apart(gone);
        }
    }
}

pub(super) struct Figures {
    pub(super) slabs: usize,
    pub(super) free_mb: u64,
    pub(super) ever: u64,
    pub(super) longest_us: u64,
    pub(super) waited_us: u64,
    pub(super) no_room: u64,
}

pub(super) fn figures() -> Figures {
    let slabs = slabs();
    let free: u64 = slabs.held.iter().flat_map(|(_, free)| free.values()).map(|&n| u64::from(n)).sum();
    let [ever, longest_us, waited_us, no_room] = COUNT.each_ref().map(|n| n.load(Relaxed));
    Figures { slabs: slabs.held.len(), free_mb: free * GRAIN as u64 >> 20, ever, longest_us, waited_us, no_room }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::memory::unified::tests::nothing_stays_engaged;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn a_slab_given_back_leaves_nothing_engaged() {
        const NAME: &str = "a_slab_given_back_leaves_nothing_engaged";
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), NAME, true);
            return;
        }
        crate::host::install_warp();
        nothing_stays_engaged(16, SLAB, || drop(Slab::new().expect("a slab")));
    }

    #[test]
    fn the_smallest_hole_that_fits_is_taken() {
        let held = [BTreeMap::from([(0, 128)]), BTreeMap::from([(3, 5), (40, 9)]), BTreeMap::from([(7, 6)])];
        let of = |grains| best_fit(held.iter(), grains);
        assert_eq!(
            [1, 5, 6, 7, 10, 128, 129].map(of),
            [Some((1, 3)), Some((1, 3)), Some((2, 7)), Some((1, 40)), Some((0, 0)), Some((0, 0)), None]
        );
        assert_eq!(best_fit(held[..0].iter(), 1), None);
    }
}
