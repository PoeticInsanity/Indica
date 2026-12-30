// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::{HostList, KeptByList};
use crate::memory::shadow::Shadow;

#[derive(Clone, Copy)]
pub(super) enum Asker {
    Vertex,
    Index,
    RootCbv,
    ViewBias,
    Constants,
    Indirect,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    TableView,
    RootSrv,
}

impl Asker {
    #[cfg(feature = "diagnostics")]
    pub(super) fn words(self) -> &'static str {
        match self {
            Asker::Vertex => "a vertex buffer",
            Asker::Index => "an index buffer",
            Asker::RootCbv => "a root constant view",
            Asker::RootSrv => "a root shader resource view",
            Asker::ViewBias => "a root view's bias",
            Asker::Constants => "a table's constant view",
            Asker::Indirect => "indirect arguments or count",
            Asker::TableView => "a table's buffer view",
        }
    }
}

pub(super) enum ReadCopy<'l> {
    HeldByList(ManuallyDrop<Arc<Shadow>>, PhantomData<&'l HostList>),
    Counted(Arc<Shadow>),
}

impl<'l> ReadCopy<'l> {
    pub(super) fn held(list: &'l HostList, copy: &Arc<Shadow>) -> Self {
        if !counted_once() || !copy.fed() && !copy.only_held() {
            return ReadCopy::Counted(copy.clone());
        }
        if !copy.fed() {
            list.hold_copy(copy);
            list.follows_a_read(copy);
        }
        ReadCopy::HeldByList(ManuallyDrop::new(unsafe { std::ptr::read(copy) }), PhantomData)
    }

    pub(super) fn kept(&self) -> Option<KeptByList<'_, ID3D12Resource>> {
        match self {
            ReadCopy::HeldByList(copy, _) => Some(KeptByList::new(&copy.buffer)),
            ReadCopy::Counted(_) => None,
        }
    }
}

impl Deref for ReadCopy<'_> {
    type Target = Arc<Shadow>;

    fn deref(&self) -> &Arc<Shadow> {
        match self {
            ReadCopy::HeldByList(copy, _) => copy,
            ReadCopy::Counted(copy) => copy,
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static COUNTED_BY_EACH_DRAW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn counted_once() -> bool {
    #[cfg(test)]
    if COUNTED_BY_EACH_DRAW.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_SHARED_COUNTED_ONCE").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::submission",
            on,
            "draws: what all lists share, the buffers of indirect draws and the slots of root views, is counted {} \
             (COROQ_SHARED_COUNTED_ONCE{})",
            if on { "once a list, slots 16 at a time" } else { "by each draw" },
            if on { "=0: by each draw, as before" } else { "=0" }
        );
        on
    })
}

const MEMO_LINES: usize = 64;

#[derive(Default)]
pub(super) struct Memo {
    slots: Vec<Option<(u64, u64, Arc<Shadow>)>>,
    filled: usize,
    seq: u64,
    frame: u64,
}

impl Memo {
    pub(super) fn clear(&mut self) {
        if self.filled > 0 {
            self.slots.iter_mut().for_each(|s| *s = None);
            self.filled = 0;
        }
    }

    #[track_caller]
    pub(super) fn find(&mut self, address: u64, len: u64, asker: Asker) -> Option<&Arc<Shadow>> {
        #[cfg(feature = "diagnostics")]
        use crate::submission::descriptor::host::drawstat;
        #[cfg(not(feature = "diagnostics"))]
        let _ = asker;
        if let Some(fed) = crate::memory::fed_heap::copy_holding(address, len) {
            #[cfg(feature = "diagnostics")]
            {
                drawstat::add(drawstat::RESOLVED_FED, 1);
                let stamp = crate::submission::descriptor::stage::buffer_seq();
                let fresh = crate::memory::shadow::find(address, len);
                resolved_check::compare(
                    asker.words(),
                    "the fed heap",
                    address,
                    len,
                    stamp,
                    None,
                    Some((fed, address, len)),
                    fresh.as_ref().map(|f| (f, address, len)),
                );
            }
            return Some(fed);
        }
        let seq = crate::submission::descriptor::stage::buffer_seq();
        let frame = crate::submission::frame::current();
        if seq != self.seq || frame != self.frame {
            self.clear();
            self.seq = seq;
            self.frame = frame;
        }
        if self.slots.is_empty() {
            self.slots.resize_with(MEMO_LINES, || None);
        }
        let h = (address ^ address >> 17 ^ len.rotate_left(29)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let i = (h >> 58) as usize % MEMO_LINES;
        let known = self.slots[i].as_ref().is_some_and(|slot| (slot.0, slot.1) == (address, len));
        if !known {
            #[cfg(feature = "diagnostics")]
            drawstat::add(
                match asker {
                    Asker::RootSrv => drawstat::FIND_ROOT_SRV,
                    asker => drawstat::FINDS + asker as usize,
                },
                1,
            );
            let found = crate::memory::shadow::find(address, len)?;
            self.filled += usize::from(self.slots[i].is_none());
            self.slots[i] = Some((address, len, found));
        }
        let shadow = self.slots[i].as_ref().map(|slot| &slot.2)?;
        if known {
            #[cfg(feature = "diagnostics")]
            {
                drawstat::add(drawstat::RESOLVED_MEMO, 1);
                let fresh = crate::memory::shadow::find(address, len);
                resolved_check::compare(
                    asker.words(),
                    "the draw state's memo",
                    address,
                    len,
                    self.seq,
                    None,
                    Some((shadow, address, len)),
                    fresh.as_ref().map(|f| (f, address, len)),
                );
            }
            shadow.used_again();
        }
        Some(shadow)
    }
}

#[cfg(feature = "diagnostics")]
pub(super) mod resolved_check {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use crate::submission::descriptor::host::drawstat;
    use crate::memory::shadow::Shadow;

    #[allow(clippy::too_many_arguments)]
    pub(in crate::submission::draw) fn compare(
        asker: &str,
        cache: &str,
        address: u64,
        len: u64,
        stamp: u64,
        range: Option<(u64, u64)>,
        kept: Option<(&Arc<Shadow>, u64, u64)>,
        fresh: Option<(&Arc<Shadow>, u64, u64)>,
    ) {
        drawstat::add(drawstat::CHECK_COMPARED, 1);
        let same = match (kept, fresh) {
            (Some(k), Some(f)) => Arc::ptr_eq(k.0, f.0) && k.1 == f.1 && k.2 == f.2,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let now = if range.is_some() {
            crate::submission::descriptor::stage::seq()
        } else {
            crate::submission::descriptor::stage::buffer_seq()
        };
        let told = match range {
            Some(range) => crate::submission::descriptor::stage::met_since(stamp, range),
            None => now != stamp,
        };
        drawstat::add(if told { drawstat::CHECK_DIFFERENT_TOLD } else { drawstat::CHECK_DIFFERENT }, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            let copy = |c: Option<(&Arc<Shadow>, u64, u64)>| match c {
                Some((s, a, l)) => {
                    let (start, bytes) = s.span();
                    format!("copy {} of {start:#x}+{bytes:#x} ({}), read {a:#x}+{l:#x}", s.id(), s.placement())
                }
                None => "none".into(),
            };
            tracing::warn!(
                address = format_args!("{address:#x}"),
                len,
                stamp,
                now,
                told,
                "bind path check: {cache} kept for {asker} another host copy than a find gives now: kept {}, found {} \
                 (the first 16 are said)",
                copy(kept),
                copy(fresh),
            );
        }
    }
}
