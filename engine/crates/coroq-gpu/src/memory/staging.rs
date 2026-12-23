// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::host;

const ARENA: u64 = 16 << 20;
const IDLE_MS: u64 = 5_000;
const KEEP: usize = 2;

fn keep() -> usize {
    if crate::memory::card_budget::shared_pressed() { 0 } else { KEEP }
}

const PEAK_WINDOW_MS: u64 = 300_000;

fn keep_peak_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STAGING_KEEP_PEAK").is_ok_and(|v| v.trim() == "1");
        tracing::info!(
            on,
            "upload arenas: {} (COROQ_STAGING_KEEP_PEAK)",
            if on {
                format!("each user keeps as many as were busy at once over the last 5 minutes, at least {KEEP}")
            } else {
                format!("an idle arena goes past the {KEEP} each user keeps, as before")
            }
        );
        on
    })
}

struct Peak {
    this: usize,
    before: usize,
    since: Option<u64>,
}

impl Peak {
    const fn new() -> Peak {
        Peak { this: 0, before: 0, since: None }
    }

    fn note(&mut self, busy: usize, now: u64) -> usize {
        let since = *self.since.get_or_insert(now);
        if now.saturating_sub(since) >= PEAK_WINDOW_MS {
            self.before = self.this;
            self.this = 0;
            self.since = Some(now);
        }
        self.this = self.this.max(busy);
        self.this.max(self.before)
    }
}

pub(crate) fn sweep(now: u64) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let enabled = ON.get_or_init(|| {
        std::env::var("COROQ_UPLOAD_IDLE_SWEEP")
            .ok()
            .is_none_or(|v| v.trim() != "0")
    });
    if *enabled && let_go_on() {
        super::fed_heap::sweep_uploads(now);
        super::shadow::sweep_uploads(now);
    }
}

static ARENAS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];
const ARENA_PIECE_MOST: u64 = 4 << 20;

pub(crate) struct Piece {
    pub(crate) buffer: ID3D12Resource,
    pub(crate) offset: u64,
    pub(crate) data: *mut u8,
    pub(crate) arena: Option<usize>,
}

struct Arena {
    buffer: ID3D12Resource,
    data: *mut u8,
    used: u64,
    waiting: u32,
    sent_in: u64,
    cut_ms: u64,
    off_card: bool,
}

impl Arena {
    fn read(&self, finished: u64) -> bool {
        self.waiting == 0 && self.sent_in <= finished
    }
}

pub(crate) struct Staging {
    arenas: Vec<Option<Arena>>,
    current: Option<usize>,
    name: &'static str,
    made: fn(bool, u64),
    looked_ms: u64,
    peak: Peak,
}

unsafe impl Send for Staging {}

impl Staging {
    pub(crate) const fn new(name: &'static str, made: fn(bool, u64)) -> Staging {
        Staging { arenas: Vec::new(), current: None, name, made, looked_ms: 0, peak: Peak::new() }
    }

    pub(crate) fn cut(&mut self, len: u64) -> Result<Piece, Want> {
        let (name, made) = (self.name, self.made);
        let want = |own| Want { len, own, name, made };
        if len > ARENA_PIECE_MOST {
            return Err(want(true));
        }
        let piece = len.max(1).next_multiple_of(16);
        self.sweep_idle(crate::host::now_ms());
        let off_card = crate::host::gpu_upload::has_left();
        if self.current.is_none_or(|i| self.arena(i).used + piece > ARENA || self.arena(i).off_card != off_card) {
            let finished = crate::host::finished();
            let current = self.current;
            let free = self.arenas.iter().enumerate().position(|(i, a)| {
                a.as_ref().is_some_and(|a| Some(i) != current && a.off_card == off_card && a.read(finished))
            });
            let Some(i) = free else {
                return Err(want(false));
            };
            self.arena(i).used = 0;
            self.current = Some(i);
        }
        Ok(self.cut_current(piece))
    }

    fn arena(&mut self, i: usize) -> &mut Arena {
        self.arenas[i].as_mut().expect("a held arena")
    }

    fn kept(&mut self, now: u64) -> usize {
        let keep = keep();
        if keep == 0 || !keep_peak_on() {
            return keep;
        }
        let (finished, current) = (crate::host::finished(), self.current);
        let busy = self
            .arenas
            .iter()
            .enumerate()
            .filter(|(i, a)| a.as_ref().is_some_and(|a| Some(*i) == current || a.waiting != 0 || a.sent_in > finished))
            .count();
        keep.max(self.peak.note(busy, now))
    }

    fn release_left(&mut self, off_card: bool, finished: u64, mut retire: impl FnMut(Arena)) {
        for i in 0..self.arenas.len() {
            if let Some(arena) = self.arenas[i].take_if(|a| a.off_card != off_card && a.read(finished)) {
                self.current = self.current.filter(|&current| current != i);
                retire(arena);
            }
        }
    }

    pub(super) fn sweep_idle(&mut self, now: u64) {
        if crate::host::gpu_upload::may_leave() {
            self.release_left(crate::host::gpu_upload::has_left(), crate::host::finished(), gone);
        }
        if now < self.looked_ms + 1_000 {
            return;
        }
        let keep = self.kept(now);
        if self.arenas.len() <= keep {
            return;
        }
        self.looked_ms = now;
        if let_go_on() {
            self.release_idle(now, crate::host::finished(), keep, gone);
        }
    }

    fn release_idle(&mut self, now: u64, finished: u64, keep: usize, mut retire: impl FnMut(Arena)) {
        let looks: Vec<Option<(u32, u64, u64)>> = self
            .arenas
            .iter()
            .map(|a| a.as_ref().map(|a| (a.waiting, a.sent_in, a.cut_ms)))
            .collect();
        for i in idle(&looks, self.current, finished, now, keep) {
            if let Some(arena) = self.arenas[i].take() {
                retire(arena);
            }
        }
    }

    pub(crate) fn cut_with(&mut self, len: u64, made: Made) -> Result<Piece, Made> {
        if made.own {
            if made.len < len {
                return Err(made);
            }
            return Ok(Piece { buffer: made.buffer, offset: 0, data: made.data, arena: None });
        }
        if len > ARENA_PIECE_MOST {
            return Err(made);
        }
        let arena = Arena {
            off_card: off_the_card(&made.buffer),
            buffer: made.buffer,
            data: made.data,
            used: 0,
            waiting: 0,
            sent_in: 0,
            cut_ms: crate::host::now_ms(),
        };
        let at = match self.arenas.iter().position(Option::is_none) {
            Some(at) => {
                self.arenas[at] = Some(arena);
                at
            }
            None => {
                self.arenas.push(Some(arena));
                self.arenas.len() - 1
            }
        };
        ARENAS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ARENAS[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if keep_peak_on() {
            let held = self.arenas.iter().flatten().count();
            self.peak.note(held, crate::host::now_ms());
        }
        let piece = len.max(1).next_multiple_of(16);
        let off_card = crate::host::gpu_upload::has_left();
        if self.current.is_none_or(|i| self.arena(i).used + piece > ARENA || self.arena(i).off_card != off_card) {
            self.current = Some(at);
        }
        Ok(self.cut_current(piece))
    }

    pub(crate) fn cut_from(&mut self, len: u64, made: &mut Option<Made>) -> Result<Piece, Want> {
        match made.take().map(|m| self.cut_with(len, m)) {
            Some(Ok(piece)) => Ok(piece),
            Some(Err(m)) => {
                *made = Some(m);
                self.cut(len)
            }
            None => self.cut(len),
        }
    }

    fn cut_current(&mut self, piece: u64) -> Piece {
        let i = self.current.expect("an arena with room is current");
        let a = self.arena(i);
        let at = a.used;
        a.used += piece;
        a.waiting += 1;
        a.cut_ms = crate::host::now_ms();
        Piece { buffer: a.buffer.clone(), offset: at, data: unsafe { a.data.add(at as usize) }, arena: Some(i) }
    }

    #[cfg(test)]
    pub(crate) fn off_card(&self) -> Vec<Option<bool>> {
        self.arenas.iter().map(|a| a.as_ref().map(|a| a.off_card)).collect()
    }

    pub(crate) fn taken(&mut self, arena: Option<usize>, number: u64) {
        if let Some(Some(a)) = arena.map(|i| self.arenas.get_mut(i).and_then(Option::as_mut)) {
            a.waiting = a.waiting.saturating_sub(1);
            a.sent_in = a.sent_in.max(number);
        }
    }
}

fn gone(arena: Arena) {
    ARENAS[0].fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    ARENAS[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    crate::host::retire(arena.buffer);
}

fn off_the_card(buffer: &ID3D12Resource) -> bool {
    use windows::Win32::Graphics::Direct3D12::D3D12_HEAP_PROPERTIES;
    if !crate::host::gpu_upload::may_leave() {
        return false;
    }
    let mut heap = D3D12_HEAP_PROPERTIES::default();
    unsafe { buffer.GetHeapProperties(Some(&mut heap), None) }.is_ok() && crate::host::gpu_upload::made_off_the_card(&heap)
}

fn idle(arenas: &[Option<(u32, u64, u64)>], current: Option<usize>, finished: u64, now: u64, keep: usize) -> Vec<usize> {
    let held = arenas.iter().flatten().count();
    let mut idle: Vec<(u64, usize)> = arenas
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let &(waiting, sent_in, cut_ms) = a.as_ref()?;
            (Some(i) != current && waiting == 0 && sent_in <= finished && now.saturating_sub(cut_ms) >= IDLE_MS)
                .then_some((cut_ms, i))
        })
        .collect();
    idle.sort_unstable();
    idle.truncate(held.saturating_sub(keep));
    let mut go: Vec<usize> = idle.into_iter().map(|(_, i)| i).collect();
    go.sort_unstable();
    go
}

pub(crate) fn let_go_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::memory::commit::margin_caps_on()
            && std::env::var("COROQ_UPLOAD_ARENAS_LET_GO").ok().is_none_or(|v| v.trim() != "0");
        crate::memory::commit::say_cap(
            "upload arenas",
            &if on {
                format!("an arena idle {} s goes, {KEEP} kept by each user (COROQ_UPLOAD_ARENAS_LET_GO=0: kept)", IDLE_MS / 1000)
            } else {
                "kept for the run".to_owned()
            },
        );
        on
    })
}

pub(crate) fn line() {
    let [held, made, let_go] = ARENAS.each_ref().map(|c| c.load(std::sync::atomic::Ordering::Relaxed));
    tracing::info!(
        "upload arenas: {held} held ({} MB of upload memory), {made} made and {let_go} let go since the start \
         (COROQ_UPLOAD_ARENAS_LET_GO {}: an arena idle {} s goes, {KEEP} kept by each user)",
        (held * ARENA) >> 20,
        if let_go_on() { "on" } else { "off, kept for the run (or COROQ_COMMIT_MARGIN_CAPS=0)" },
        IDLE_MS / 1000,
    );
}

pub(crate) struct Want {
    len: u64,
    own: bool,
    name: &'static str,
    made: fn(bool, u64),
}

impl Want {
    pub(crate) fn make(self) -> Option<Made> {
        let host = host()?;
        let bytes = if self.own { self.len } else { ARENA };
        let (buffer, data) = host.upload_buffer(crate::memory::host_pools::Pool::Upload, bytes)?;
        if !self.own {
            let name = self.name;
            crate::host::name(&buffer, || name.into());
        }
        (self.made)(!self.own, bytes);
        Some(Made { buffer, data, own: self.own, len: bytes })
    }
}

pub(crate) struct Made {
    buffer: ID3D12Resource,
    data: *mut u8,
    own: bool,
    len: u64,
}
