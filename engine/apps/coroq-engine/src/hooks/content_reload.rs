// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_CONTENT_RELOAD";

const UNLOAD: usize = 0x1EB_80E0;
const UNLOAD_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const COUNTS_DOWN: usize = 0x1EB_813D;
const COUNTS_DOWN_BYTES: [u8; 73] = [
    0x44, 0x8B, 0x0C, 0x11, 0x4D, 0x89, 0xCA, 0x4D, 0x21, 0xC2, 0x4D, 0x39, 0xC2, 0x74, 0x3A, 0x4C, 0x8B, 0x9E, 0xA0,
    0x00, 0x00, 0x00, 0x44, 0x89, 0xD3, 0xC1, 0xEB, 0x05, 0x45, 0x8B, 0x1C, 0x9B, 0x45, 0x0F, 0xA3, 0xCB, 0x73, 0x22,
    0x45, 0x89, 0xD2, 0x4C, 0x0F, 0xAF, 0x96, 0x88, 0x00, 0x00, 0x00, 0x4C, 0x8B, 0x5E, 0x70, 0x43, 0xFF, 0x4C, 0x13,
    0x1C, 0x75, 0x0D, 0x45, 0x89, 0xE2, 0x41, 0xFF, 0xC4, 0x46, 0x89, 0x0C, 0x97, 0xEB, 0x01, 0xCC,
];
const LOAD: usize = 0x1DE_E6C0;
const LOAD_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const COUNTS_UP: usize = 0x1DE_E963;
const COUNTS_UP_BYTES: [u8; 24] = [
    0x41, 0x89, 0x8C, 0x24, 0x00, 0x01, 0x00, 0x00, 0x48, 0x0F, 0xAF, 0x85, 0x88, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x4D,
    0x70, 0xFF, 0x44, 0x01, 0x1C,
];
const OPENS_AT_ONE: usize = 0x1F6_F33C;
const OPENS_AT_ONE_BYTES: [u8; 7] = [0xC7, 0x40, 0x1C, 0x01, 0x00, 0x00, 0x00];
const UNMOUNT: usize = 0x275_93F0;
const UNMOUNT_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
const DEVICE_OF: usize = 0x96_8480;
const FINDS_PARENT: usize = 0xFC_237C;
const FINDS_PARENT_BYTES: [u8; 37] = [
    0x48, 0x8D, 0x0D, 0x38, 0xAE, 0x7C, 0x05, 0xB2, 0x01, 0x48, 0x8B, 0x46, 0x38, 0x48, 0x85, 0xC0, 0x48, 0x0F, 0x45,
    0xC8, 0x80, 0x7E, 0x47, 0x00, 0x49, 0x0F, 0x48, 0xCE, 0xE8, 0xE3, 0x60, 0x9A, 0xFF, 0x48, 0x89, 0x46, 0x10,
];
const CLOSES_IN_PARENT: usize = 0x56D_D558;
const CLOSES_IN_PARENT_BYTES: [u8; 44] = [
    0x48, 0x8B, 0x4E, 0x10, 0x48, 0x85, 0xC9, 0x74, 0x23, 0x48, 0x8B, 0x56, 0x18, 0x48, 0x83, 0xFA, 0xFF, 0x74, 0x09,
    0x48, 0x8B, 0x01, 0xFF, 0x90, 0x90, 0x00, 0x00, 0x00, 0x8B, 0x7E, 0x4C, 0x48, 0x85, 0xFF, 0x75, 0x43, 0x48, 0xC7,
    0x46, 0x10, 0x00, 0x00, 0x00, 0x00,
];
const ARCHIVE: usize = 0x62F_D890;

const NO_ENTRY: u32 = 0x3F_FFFF;
const ENTRIES: usize = 0x70;
const STRIDE: usize = 0x88;
const IN_USE: usize = 0xA0;
const DEVICE: usize = 0x08;
const COUNT: usize = 0x1C;
const PARENT: usize = 0x10;
const PATH: usize = 0x38;
const PATH_IS_INLINE: usize = 0x47;
const PASSES: usize = 8;

static BASE: AtomicUsize = AtomicUsize::new(0);
static UNLOAD_BODY: AtomicUsize = AtomicUsize::new(0);
static LOAD_BODY: AtomicUsize = AtomicUsize::new(0);
static UNMOUNT_BODY: AtomicUsize = AtomicUsize::new(0);
static OPEN: StillOpen = StillOpen(Mutex::new(Vec::new()));

#[repr(C)]
struct Handles {
    first: *const u32,
    count: u32,
}

impl Handles {
    fn all(&self) -> &[u32] {
        if self.count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(self.first, self.count as usize) } }
    }
}

struct Title {
    archive: usize,
    unload: usize,
    load: usize,
    unmount: usize,
    device_of: usize,
    refusals: fn() -> u64,
}

impl Title {
    fn placed() -> Self {
        let base = BASE.load(Ordering::Acquire);
        Title {
            archive: base + ARCHIVE,
            unload: UNLOAD_BODY.load(Ordering::Acquire),
            load: LOAD_BODY.load(Ordering::Acquire),
            unmount: UNMOUNT_BODY.load(Ordering::Acquire),
            device_of: base + DEVICE_OF,
            refusals: || coroq_loader::refused_releases().unwrap_or(0),
        }
    }

    fn unload(&self, manager: usize, archives: &Handles) {
        let unload: extern "system" fn(usize, &Handles) = unsafe { std::mem::transmute(self.unload) };
        unload(manager, archives);
    }

    fn load(&self, manager: usize, names: usize) {
        let load: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(self.load) };
        load(manager, names);
    }

    fn unmount(&self, pack: usize, prefix: usize) {
        let unmount: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(self.unmount) };
        unmount(pack, prefix);
    }

    fn device_of(&self, path: usize) -> usize {
        let device_of: extern "system" fn(usize, u32) -> usize = unsafe { std::mem::transmute(self.device_of) };
        device_of(path, 1)
    }
}

fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_volatile() }
}

fn write<T>(at: usize, value: T) {
    unsafe { (at as *mut T).write_volatile(value) };
}

fn entry(manager: usize, handle: u32) -> Option<usize> {
    let index = handle & NO_ENTRY;
    if index == NO_ENTRY {
        return None;
    }
    let word = read::<u32>(read::<usize>(manager + IN_USE) + 4 * (index as usize / 32));
    (word >> (index % 32) & 1 != 0)
        .then(|| read::<usize>(manager + ENTRIES) + index as usize * read::<usize>(manager + STRIDE))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Archive {
    manager: usize,
    handle: u32,
    name: u64,
    device: usize,
    parent_gone: bool,
}

impl Archive {
    fn left_open(title: &Title, manager: usize, handle: u32) -> Option<Self> {
        let entry = entry(manager, handle).filter(|entry| read::<u32>(entry + COUNT) == 0)?;
        let (name, device) = (read(entry), read::<usize>(entry + DEVICE));
        (device != 0 && read::<usize>(device) == title.archive).then_some(Archive {
            manager,
            handle,
            name,
            device,
            parent_gone: false,
        })
    }

    fn is(&self, other: &Self) -> bool {
        Archive { parent_gone: other.parent_gone, ..*self } == *other
    }

    fn entry(&self) -> Option<usize> {
        entry(self.manager, self.handle)
            .filter(|entry| read::<u64>(*entry) == self.name && read::<usize>(entry + DEVICE) == self.device)
    }

    fn unused(&self) -> Option<usize> {
        self.entry().filter(|entry| read::<u32>(entry + COUNT) == 0)
    }

    fn parent_is_mounted(&self, title: &Title) -> bool {
        let inline = read::<i8>(self.device + PATH_IS_INLINE) < 0;
        let path = if inline { self.device + PATH } else { read(self.device + PATH) };
        path != 0 && title.device_of(path) == read::<usize>(self.device + PARENT)
    }

    fn closed(&self, title: &Title) -> bool {
        apart_from_lost_parents(&[*self], || {
            let mut before = u64::MAX;
            for _ in 0..PASSES {
                let Some(entry) = self.unused() else { break };
                let refusals = (title.refusals)();
                write(entry + COUNT, 1u32);
                title.unload(self.manager, &Handles { first: &self.handle, count: 1 });
                let refused = (title.refusals)().wrapping_sub(refusals);
                if refused == 0 || refused >= before {
                    break;
                }
                before = refused;
            }
        });
        self.entry().is_none()
    }
}

fn apart_from_lost_parents(archives: &[Archive], run: impl FnOnce()) {
    let lost: Vec<(Archive, usize)> = archives
        .iter()
        .filter(|archive| archive.parent_gone && archive.entry().is_some())
        .map(|archive| (*archive, read(archive.device + PARENT)))
        .collect();
    for (archive, _) in &lost {
        write(archive.device + PARENT, 0usize);
    }
    run();
    for (archive, parent) in lost.iter().filter(|(archive, _)| archive.entry().is_some()) {
        write(archive.device + PARENT, *parent);
    }
}

struct StillOpen(Mutex<Vec<Archive>>);

impl StillOpen {
    fn list(&self) -> MutexGuard<'_, Vec<Archive>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> Vec<Archive> {
        self.list().clone()
    }

    fn forget_the_closed(&self) {
        self.list().retain(|archive| archive.entry().is_some() && (archive.parent_gone || archive.unused().is_some()));
    }

    fn unload(&self, title: &Title, manager: usize, archives: &Handles) {
        let named = |archive: &Archive| archives.all().iter().any(|handle| (handle ^ archive.handle) & NO_ENTRY == 0);
        let known: Vec<Archive> =
            self.known().into_iter().filter(|archive| archive.manager == manager && named(archive)).collect();
        let refusals = (title.refusals)();
        apart_from_lost_parents(&known, || title.unload(manager, archives));
        if (title.refusals)() != refusals {
            let left: Vec<Archive> = archives
                .all()
                .iter()
                .filter_map(|handle| Archive::left_open(title, manager, *handle))
                .map(|archive| known.iter().find(|known| archive.is(known)).copied().unwrap_or(archive))
                .collect();
            let open: Vec<Archive> = left.iter().filter(|archive| !archive.closed(title)).copied().collect();
            if open.len() < left.len() {
                tracing::info!(
                    archives = left.len() - open.len(),
                    "content reload: what the title refused to remove went at another pass: this content is gone whole"
                );
            }
            if !open.is_empty() {
                tracing::warn!(
                    archives = open.len(),
                    "content reload: objects of the content that the title unloads are still in use: its archives stay \
                     open, and are unloaded again before the next load"
                );
            }
            let mut list = self.list();
            list.retain(|known| !open.iter().any(|archive| archive.is(known)));
            list.extend(open);
        }
        self.forget_the_closed();
    }

    fn load(&self, title: &Title, manager: usize, names: usize) {
        let (closed, open): (Vec<Archive>, Vec<Archive>) = self
            .known()
            .into_iter()
            .filter(|archive| archive.manager == manager && archive.unused().is_some())
            .partition(|archive| (archive.parent_gone || archive.parent_is_mounted(title)) && archive.closed(title));
        self.forget_the_closed();
        if !closed.is_empty() {
            tracing::info!(
                archives = closed.len(),
                "content reload: content that had stayed open is gone: its next load finds all its files"
            );
        }
        title.load(manager, names);
        let incomplete = open.iter().filter(|archive| archive.entry().is_some() && archive.unused().is_none()).count();
        if incomplete != 0 {
            tracing::warn!(
                archives = incomplete,
                "content reload: the title loads content again while objects of its last unload are still in use: the \
                 files which that unload removed stay missing"
            );
            self.forget_the_closed();
        }
    }

    fn unmount(&self, title: &Title, pack: usize, prefix: usize) {
        let mounted: Vec<Archive> = self
            .known()
            .into_iter()
            .filter(|archive| !archive.parent_gone && archive.entry().is_some() && archive.parent_is_mounted(title))
            .collect();
        title.unmount(pack, prefix);
        let lost: Vec<Archive> = mounted
            .into_iter()
            .filter(|archive| archive.entry().is_some() && !archive.parent_is_mounted(title))
            .collect();
        for known in self.list().iter_mut().filter(|known| lost.iter().any(|archive| archive.is(known))) {
            known.parent_gone = true;
        }
    }
}

extern "system" fn unload(manager: usize, archives: &Handles) {
    OPEN.unload(&Title::placed(), manager, archives);
}

extern "system" fn load(manager: usize, names: usize) {
    OPEN.load(&Title::placed(), manager, names);
}

extern "system" fn unmount(pack: usize, prefix: usize) {
    OPEN.unmount(&Title::placed(), pack, prefix);
}

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

const KNOWN: [(usize, &[u8]); 8] = [
    (UNLOAD, &UNLOAD_ENTRY),
    (COUNTS_DOWN, &COUNTS_DOWN_BYTES),
    (LOAD, &LOAD_ENTRY),
    (COUNTS_UP, &COUNTS_UP_BYTES),
    (OPENS_AT_ONE, &OPENS_AT_ONE_BYTES),
    (UNMOUNT, &UNMOUNT_ENTRY),
    (FINDS_PARENT, &FINDS_PARENT_BYTES),
    (CLOSES_IN_PARENT, &CLOSES_IN_PARENT_BYTES),
];

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN) }?;
    BASE.store(base, Ordering::Release);
    let hooks: [(usize, &[u8], usize, &AtomicUsize); 3] = [
        (UNLOAD, &UNLOAD_ENTRY, unload as *const () as usize, &UNLOAD_BODY),
        (UNMOUNT, &UNMOUNT_ENTRY, unmount as *const () as usize, &UNMOUNT_BODY),
        (LOAD, &LOAD_ENTRY, load as *const () as usize, &LOAD_BODY),
    ];
    for (rva, entry, hook, body) in hooks {
        unsafe { coroq_loader::detour(base + rva, entry, &[], hook, body) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "content loaded again after an unfinished unload lacks the files which that unload removed";
    if coroq_loader::refused_releases().is_none() {
        return;
    }
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("content reload: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("content reload: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "content reload: content that the title could not unload whole is unloaded again, at once and before the \
             next load, at title+{UNLOAD:#x} and title+{LOAD:#x} ({SWITCH}=0: as before)"
        ),
        Err(e) => tracing::warn!("content reload: not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::super::title_image::{self, aims_at};
    use super::*;

    const UNLOADS_ONE: usize = 0x23D_9EE0;
    const FORGETS: usize = 0x23D_90A0;
    const LOOKS_UP: usize = 0xD3_47E0;
    const REMOVES: usize = 0x81_0BB0;
    const TAKES_MEMORY: usize = 0x4D9_C140;
    const GIVES_MEMORY_BACK: usize = 0x4D9_C130;
    const EMPTIES_CACHE: usize = 0x28C_CB40;
    const DROPS_TEXT: usize = 0x3C_9020;
    const DESTROYS: usize = 0x56D_D500;
    const TELLS_ITS_NUMBER: usize = 0x55B_25C0;
    const CODE: [(usize, usize); 14] = [
        (UNLOAD, 0x799),
        (FORGETS, 0xE4),
        (0x23D_9510, 0x85C),
        (0x23D_9D70, 0x7E),
        (UNLOADS_ONE, 0x25),
        (LOOKS_UP, 0x64),
        (0x4D9_EDA0, 0x49),
        (0x4E7_0190, 0x84),
        (DESTROYS, 0x2B),
        (0x56D_D530, 0xBC),
        (0x56D_D5F0, 0x2B),
        (0x222_6EC0, 0x87),
        (0x4EA_5B80, 0x15),
        (TELLS_ITS_NUMBER, 5),
    ];
    const REGISTRY: usize = 0x764_B240;
    const REGISTERING: usize = 0x1_6989;
    const MANAGER: usize = 0x8FD_CE30;
    const DEVICES: usize = 0x98D_4B30;
    const CACHE: usize = 0x9E5_8218;
    const FILES: usize = 0xABC_C598;
    const FILE_COUNT: usize = 0xABC_C5C0;

    const ARCHIVE_OBJECTS: u32 = 100;
    const MODULE: u32 = 0xD;
    const SLOT: u32 = 2;
    const HANDLE: u32 = MODULE << 22 | SLOT;
    const NAME: u64 = 0x1234_5678_9ABC;
    const NUMBER: u16 = 7;
    const FILE_HANDLE: usize = 0x55;

    thread_local! {
        static BASE_HERE: Cell<usize> = const { Cell::new(0) };
        static BUSY: RefCell<HashMap<u32, u32>> = RefCell::new(HashMap::new());
        static REFUSALS: Cell<u64> = const { Cell::new(0) };
        static MOUNTED: Cell<usize> = const { Cell::new(0) };
        static CLOSED_IN_PARENT: Cell<usize> = const { Cell::new(0) };
        static OPENED: Cell<usize> = const { Cell::new(0) };
    }

    fn room(bytes: usize) -> usize {
        Box::leak(vec![0u64; bytes.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as usize
    }

    extern "system" fn takes_memory(_: usize, bytes: usize) -> usize {
        room(bytes)
    }

    extern "system" fn device_of(_: usize, _: u32) -> usize {
        MOUNTED.get()
    }

    extern "system" fn closes(_: usize, file: usize) -> usize {
        assert_eq!(file, FILE_HANDLE);
        CLOSED_IN_PARENT.set(CLOSED_IN_PARENT.get() + 1);
        0
    }

    extern "system" fn removes(object: u32) {
        let base = BASE_HERE.get();
        let busy = BUSY.with_borrow_mut(|busy| match busy.get_mut(&object) {
            Some(left) if *left != 0 => {
                *left -= 1;
                true
            }
            _ => false,
        });
        if busy || object >= ARCHIVE_OBJECTS && !files(base).is_empty() {
            REFUSALS.set(REFUSALS.get() + 1);
        } else if object < ARCHIVE_OBJECTS {
            write(read::<usize>(base + FILES) + 4 * object as usize, u32::MAX);
        } else {
            let forgets: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(base + FORGETS) };
            forgets(read(base + MANAGER), object - ARCHIVE_OBJECTS);
        }
    }

    fn files(base: usize) -> Vec<u32> {
        let table: usize = read(base + FILES);
        (0..read::<u32>(base + FILE_COUNT)).filter(|file| read::<u32>(table + 4 * *file as usize) != u32::MAX).collect()
    }

    fn found(base: usize) -> u32 {
        let looks_up: extern "system" fn(usize, &mut u32, u64) -> usize = unsafe { std::mem::transmute(base + LOOKS_UP) };
        let mut handle = 0;
        looks_up(read(base + MANAGER), &mut handle, NAME);
        handle
    }

    fn open(base: usize, parent: usize) {
        let manager: usize = read(base + MANAGER);
        let device = room(0x60);
        write(device, read::<usize>(base + ARCHIVE));
        write(device + 0x0C, NUMBER);
        write(device + PARENT, parent);
        write(device + 0x18, FILE_HANDLE);
        title_image::write(device + PATH, b"pack:/a.rpf\0");
        write(device + PATH_IS_INLINE, 0x80u8);
        let entry = read::<usize>(manager + ENTRIES) + SLOT as usize * read::<usize>(manager + STRIDE);
        unsafe { std::ptr::write_bytes(entry as *mut u8, 0, 0x30) };
        write(entry, NAME);
        write(entry + DEVICE, device);
        write(entry + COUNT, 1u32);
        write(read::<usize>(manager + IN_USE), 1u32 << SLOT);
        write(read::<usize>(manager + 0xE8) + 4 * NUMBER as usize, HANDLE);
        let (nodes, bucket) = (read::<usize>(manager + 0x38), read::<usize>(manager + 0x48));
        write(nodes, NAME);
        write(nodes + 8, SLOT);
        write(nodes + 0x0C, u32::MAX);
        write(bucket, 0u32);
        for file in 0..read::<u32>(base + FILE_COUNT) {
            write(read::<usize>(base + FILES) + 4 * file as usize, u32::from(NUMBER) << 16 | file);
        }
        OPENED.set(OPENED.get() + 1);
    }

    extern "system" fn loads(manager: usize, parent: usize) {
        let base = BASE_HERE.get();
        match found(base) {
            NO_ENTRY => open(base, parent),
            handle => {
                let entry = entry(manager, handle).expect("found");
                write(entry + COUNT, read::<u32>(entry + COUNT) + 1);
            }
        }
    }

    extern "system" fn unmounts(_: usize, to: usize) {
        MOUNTED.set(to);
    }

    fn a_mount() -> usize {
        let (class, mount) = (room(0x98), room(8));
        write(class + 0x90, closes as *const () as usize);
        write(mount, class);
        mount
    }

    fn jump(at: usize, to: usize) {
        let mut code = [0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0];
        code[2..10].copy_from_slice(&to.to_le_bytes());
        title_image::write(at, &code);
    }

    struct World {
        base: usize,
        manager: usize,
        mount: usize,
        title: Title,
        open: StillOpen,
    }

    fn a_title(files: u32) -> Option<World> {
        let image = title_image::record(title_image::BUILD)?;
        let stood_in = [REMOVES, TAKES_MEMORY, GIVES_MEMORY_BACK, EMPTIES_CACHE, DROPS_TEXT];
        let data = [REGISTRY, MANAGER, DEVICES, CACHE, FILES, ARCHIVE];
        let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
        let code = CODE.iter().flat_map(|&(rva, len)| [page(rva), page(rva + len - 1)]);
        let pages: Vec<_> = code.chain(stood_in.map(page)).chain(data.map(page)).collect();
        let base = title_image::with_pages(0xABC_D000, &pages);
        for (rva, len) in CODE {
            title_image::write(base + rva, image.at(rva, len)?);
        }
        jump(base + REMOVES, removes as *const () as usize);
        jump(base + TAKES_MEMORY, takes_memory as *const () as usize);
        for nothing_to_do in [GIVES_MEMORY_BACK, EMPTIES_CACHE, DROPS_TEXT] {
            title_image::write(base + nothing_to_do, &[0xC3]);
        }
        write(base + REGISTRY, room(REGISTERING + 1));
        let devices = room(0x40);
        write(devices + 0x10, room(8 * 1000));
        write(base + DEVICES, devices);
        write(base + FILES, room(4 * files as usize));
        write(base + FILE_COUNT, files);
        let class = room(0x30);
        write(class, base + DESTROYS);
        write(class + 0x28, base + TELLS_ITS_NUMBER);
        write(base + ARCHIVE, class);
        let manager = room(0x100);
        write(manager + 0x08, ARCHIVE_OBJECTS);
        write(manager + 0x0C, MODULE);
        write(manager + 0x50, 1u32);
        write(manager + STRIDE, 0x30usize);
        for (field, bytes) in [(0x38, 0x10), (0x48, 4), (ENTRIES, 4 * 0x30), (IN_USE, 4), (0xE8, 4 * 0x10)] {
            write(manager + field, room(bytes));
        }
        write(base + MANAGER, manager);
        BASE_HERE.set(base);
        let mount = a_mount();
        MOUNTED.set(mount);
        open(base, mount);
        let title = Title {
            archive: class,
            unload: base + UNLOAD,
            load: loads as *const () as usize,
            unmount: unmounts as *const () as usize,
            device_of: device_of as *const () as usize,
            refusals: || REFUSALS.get(),
        };
        Some(World { base, manager, mount, title, open: StillOpen(Mutex::new(Vec::new())) })
    }

    impl World {
        fn busy(&self, object: u32, times: u32) {
            BUSY.with_borrow_mut(|busy| busy.insert(object, times));
        }

        fn unload(&self) {
            write(read::<usize>(self.base + REGISTRY) + REGISTERING, 0u8);
            self.open.unload(&self.title, self.manager, &Handles { first: &HANDLE, count: 1 });
            assert_eq!(read::<u8>(read::<usize>(self.base + REGISTRY) + REGISTERING), 1);
        }

        fn load(&self, parent: usize) {
            self.open.load(&self.title, self.manager, parent);
        }

        fn count(&self) -> Option<u32> {
            entry(self.manager, HANDLE).map(|entry| read(entry + COUNT))
        }
    }

    const ALWAYS: u32 = u32::MAX;

    #[test]
    fn an_object_refused_for_what_goes_after_it_goes_at_the_next_pass() {
        let Some(world) = a_title(5) else { return };
        world.busy(1, 1);
        world.busy(3, 2);
        world.unload();
        assert_eq!((REFUSALS.get(), CLOSED_IN_PARENT.get()), (3 + 2, 1));
        assert_eq!((world.count(), files(world.base), found(world.base)), (None, vec![], NO_ENTRY));
        assert!(world.open.known().is_empty());
        world.load(world.mount);
        assert_eq!((OPENED.get(), world.count(), files(world.base).len()), (2, Some(1), 5));
    }

    #[test]
    fn content_left_open_is_unloaded_again_before_its_next_load() {
        let Some(world) = a_title(5) else { return };
        world.busy(3, ALWAYS);
        world.unload();
        assert_eq!((REFUSALS.get(), CLOSED_IN_PARENT.get()), (2 * 3, 0));
        assert_eq!((world.count(), files(world.base), found(world.base)), (Some(0), vec![3], HANDLE));
        assert_eq!(world.open.known().len(), 1);
        world.busy(3, 0);
        world.load(world.mount);
        assert_eq!((OPENED.get(), CLOSED_IN_PARENT.get()), (2, 1));
        assert_eq!((world.count(), files(world.base).len()), (Some(1), 5));
        assert!(world.open.known().is_empty());
    }

    #[test]
    fn content_still_in_use_is_loaded_as_before_and_goes_with_a_later_unload() {
        let Some(world) = a_title(5) else { return };
        world.busy(3, ALWAYS);
        world.unload();
        world.load(world.mount);
        assert_eq!((OPENED.get(), world.count(), files(world.base)), (1, Some(1), vec![3]));
        assert!(world.open.known().is_empty());
        world.busy(3, 0);
        world.unload();
        assert_eq!((world.count(), CLOSED_IN_PARENT.get()), (None, 1));
        world.load(world.mount);
        assert_eq!((OPENED.get(), files(world.base).len()), (2, 5));
    }

    #[test]
    fn an_unload_without_a_refusal_is_the_title_s_alone() {
        let Some(world) = a_title(5) else { return };
        world.unload();
        assert_eq!((REFUSALS.get(), CLOSED_IN_PARENT.get(), world.count()), (0, 1, None));
        world.load(world.mount);
        world.load(world.mount);
        world.unload();
        assert_eq!((world.count(), OPENED.get()), (Some(1), 2));
        world.open.unload(&world.title, world.manager, &Handles { first: std::ptr::null(), count: 0 });
        assert_eq!(world.count(), Some(1));
    }

    #[test]
    fn an_archive_whose_pack_is_gone_never_calls_it() {
        let Some(world) = a_title(5) else { return };
        world.busy(3, ALWAYS);
        world.unload();
        world.open.unmount(&world.title, 0, world.mount);
        assert!(!world.open.known()[0].parent_gone);
        world.open.unmount(&world.title, 0, a_mount());
        assert!(world.open.known()[0].parent_gone);
        let device = world.open.known()[0].device;
        world.load(MOUNTED.get());
        assert_eq!((OPENED.get(), world.count(), files(world.base)), (1, Some(1), vec![3]));
        assert_eq!(read::<usize>(device + PARENT), world.mount);
        world.unload();
        assert_eq!((world.count(), read::<usize>(device + PARENT)), (Some(0), world.mount));
        world.busy(3, 0);
        world.load(MOUNTED.get());
        assert_eq!((OPENED.get(), world.count(), files(world.base).len()), (2, Some(1), 5));
        assert_eq!(CLOSED_IN_PARENT.get(), 0);
        assert!(world.open.known().is_empty());
        world.unload();
        assert_eq!((CLOSED_IN_PARENT.get(), world.count()), (1, None));
    }

    #[test]
    fn an_archive_whose_parent_is_not_the_mounted_one_is_left_alone() {
        let Some(world) = a_title(5) else { return };
        world.busy(3, ALWAYS);
        world.unload();
        let refusals = REFUSALS.get();
        world.busy(3, 0);
        MOUNTED.set(a_mount());
        world.load(MOUNTED.get());
        assert_eq!((REFUSALS.get(), OPENED.get(), world.count(), files(world.base)), (refusals, 1, Some(1), vec![3]));
        assert_eq!(CLOSED_IN_PARENT.get(), 0);
    }

    #[test]
    fn the_hooks_go_in_the_title_and_its_own_unload_passes_through() {
        let Some(world) = a_title(5) else { return };
        let image = title_image::record(title_image::BUILD).expect("read a moment ago");
        let page = |rva: usize| (world.base + (rva & !0xFFF)) as *const _;
        for (rva, bytes) in KNOWN {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_EXECUTE_READWRITE, VirtualAlloc};
            assert!(!unsafe { VirtualAlloc(page(rva), 0x1000, MEM_COMMIT, PAGE_EXECUTE_READWRITE) }.is_null());
            title_image::write(world.base + rva, image.at(rva, bytes.len()).expect("in the image"));
        }
        title_image::write(world.base + COUNTS_UP, &[0x90]);
        assert!(unsafe { place(world.base) }.is_err());
        assert_eq!(read::<[u8; 6]>(world.base + UNLOAD), UNLOAD_ENTRY);
        title_image::write(world.base + COUNTS_UP, &COUNTS_UP_BYTES);
        unsafe { place(world.base) }.expect("placed");
        for (rva, body) in [(UNLOAD, &UNLOAD_BODY), (LOAD, &LOAD_BODY), (UNMOUNT, &UNMOUNT_BODY)] {
            assert_eq!(read::<u8>(world.base + rva), 0xE9);
            assert_ne!(body.load(Ordering::Relaxed), 0);
        }
        let unloads_one: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(world.base + UNLOADS_ONE) };
        unloads_one(world.manager, HANDLE);
        assert_eq!((world.count(), CLOSED_IN_PARENT.get(), files(world.base)), (None, 1, vec![]));
        assert!(unsafe { place(world.base) }.is_err());
    }

    #[test]
    fn the_title_holds_the_code_that_was_read() {
        for (rva, bytes) in KNOWN {
            title_image::assert_holds(rva, bytes);
        }
        assert_eq!(aims_at(FINDS_PARENT, &FINDS_PARENT_BYTES, 29, 0), DEVICE_OF);
        let makes_an_archive = [0x48, 0x8D, 0x05, 0x32, 0xB6, 0x33, 0x05];
        title_image::assert_holds(0xFC_2257, &makes_an_archive);
        assert_eq!(aims_at(0xFC_2257, &makes_an_archive, 3, 0), ARCHIVE);
        for (rva, call, to) in [
            (0x23D_9EFA, [0xE8, 0xE1, 0xE1, 0xAD, 0xFF], UNLOAD),
            (0x1DE_E8B3, [0xE8, 0x28, 0x5F, 0xF4, 0xFE], LOOKS_UP),
            (0x275_8166, [0xE8, 0x85, 0x12, 0x00, 0x00], UNMOUNT),
            (0x275_8027, [0xE8, 0xC4, 0x13, 0x00, 0x00], UNMOUNT),
        ] {
            title_image::assert_holds(rva, &call);
            assert_eq!(aims_at(rva, &call, 1, 0), to);
        }
        assert_eq!(title_image::BUILD, IMAGE);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }
}
