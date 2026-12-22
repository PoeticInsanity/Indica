// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use super::{OWNED_SENDS, OWNED_UPLOADS, OWNED_WAITING, OwnedSend, Shadow, Upload, no_upload};

pub(crate) static SUPERSEDED: AtomicU64 = AtomicU64::new(0);

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TAKEN_UPLOAD_UNLOCKED").ok().as_deref().map(str::trim) != Some("0");
        tracing::info!(
            on,
            "taken buffers: {} (COROQ_TAKEN_UPLOAD_UNLOCKED)",
            if on {
                "the bytes a write lock's close sends up are read with the uploads' lock let go"
            } else {
                "off, the bytes a write lock's close sends up are read under the uploads' lock"
            }
        );
        on
    })
}

fn objects_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_OBJECT_UPLOAD_UNLOCKED")
            .ok()
            .as_deref()
            .map(str::trim)
            != Some("0");
        tracing::info!(
            on,
            "buffer objects: {} (COROQ_OBJECT_UPLOAD_UNLOCKED)",
            if on {
                "the bytes a write lock's close sends up are read with the uploads' lock let go"
            } else {
                "off, the bytes a write lock's close sends up are read under the uploads' lock"
            }
        );
        on
    })
}

pub(super) fn reads_unlocked(shadow: &Shadow, why: Upload) -> bool {
    matches!(why, Upload::Written)
        && shadow.readback.is_none()
        && if shadow.uploaded.is_some() {
            objects_on()
        } else {
            shadow.taken && on()
        }
}

fn sends() -> std::sync::MutexGuard<'static, super::Sends> {
    crate::diag::lock_waits::lock(crate::diag::lock_waits::Lock::OwnedUploads, &OWNED_SENDS)
}

pub(super) fn newest(newest: &AtomicU64, seq: u64) -> bool {
    if newest.load(Ordering::Relaxed) > seq {
        return false;
    }
    newest.store(seq, Ordering::Relaxed);
    true
}

fn cut<T>(
    shadow: &Shadow,
    len: u64,
    cut: impl FnOnce(&mut super::Sends) -> T,
) -> Option<(crate::memory::staging::Piece, T)> {
    let mut made: Option<crate::memory::staging::Made> = None;
    loop {
        let mut sends = sends();
        match sends.staging.cut_from(len, &mut made) {
            Ok(piece) => {
                let cut = cut(&mut sends);
                drop(sends);
                return Some((piece, cut));
            }
            Err(want) => {
                drop(sends);
                drop(made.take());
                match want.make() {
                    Some(m) => made = Some(m),
                    None => {
                        no_upload(shadow);
                        return None;
                    }
                }
            }
        }
    }
}

pub(super) fn send(shadow: &Arc<Shadow>) -> bool {
    let cut = cut(shadow, shadow.len, |sends| {
        sends.seq += 1;
        super::object_direct::reading(shadow);
        sends.seq
    });
    let Some((piece, seq)) = cut else { return false };
    let len = shadow.len;
    let mut all_read = true;
    let into = unsafe { std::slice::from_raw_parts_mut(piece.data, len as usize) };
    #[cfg(feature = "diagnostics")]
    let beside = shadow.uploaded.is_some().then(|| {
        let mut beside = vec![0u8; len as usize];
        if !crate::host::read_title(shadow.start as *const u8, &mut beside) {
            beside.fill(0);
            all_read = false;
        }
        into.copy_from_slice(&beside);
        beside
    });
    #[cfg(feature = "diagnostics")]
    let read = beside.is_some();
    #[cfg(not(feature = "diagnostics"))]
    let read = false;
    if !read && !crate::host::read_title(shadow.start as *const u8, into) {
        into.fill(0);
        all_read = false;
    }
    #[cfg(test)]
    pause_after_read();
    let mut sends = sends();
    super::object_direct::read(shadow);
    if !newest(&shadow.newest_upload, seq) {
        sends.staging.taken(piece.arena, 0);
        drop(sends);
        SUPERSEDED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    match &shadow.uploaded {
        Some(object) => {
            #[cfg(feature = "diagnostics")]
            crate::memory::buffer_objects::sent(
                object,
                crate::memory::buffer_objects::Sent::Close,
                beside.as_deref().unwrap_or_default(),
            );
            #[cfg(not(feature = "diagnostics"))]
            crate::memory::buffer_objects::sent(
                object,
                crate::memory::buffer_objects::Sent::Close,
                into,
            );
        }
        None => {
            let i = Upload::Written as usize * 2;
            OWNED_UPLOADS[i].fetch_add(1, Ordering::Relaxed);
            OWNED_UPLOADS[i + 1].fetch_add(len, Ordering::Relaxed);
        }
    }
    let crate::memory::staging::Piece { buffer: upload, offset, arena, .. } = piece;
    let dst_at = shadow.base_offset();
    sends.sends.push(OwnedSend { copy: shadow.clone(), upload, dst_at, offset, len, parts: Vec::new(), arena });
    super::object_direct::queued(shadow);
    OWNED_WAITING.store(true, Ordering::Release);
    all_read
}

pub(super) fn send_pieces(shadow: &Arc<Shadow>, pieces: &[(usize, usize)], bytes: u64) -> bool {
    if let Some(all_read) = super::object_direct::pieces_written(shadow, pieces, bytes) {
        return all_read;
    }
    let Some((piece, ())) = cut(shadow, bytes, |_| ()) else { return false };
    let into = unsafe { std::slice::from_raw_parts_mut(piece.data, bytes as usize) };
    let parts = super::object_pages::parts(pieces, shadow.start as usize);
    let mut at = 0;
    let all_read = pieces.iter().all(|&(from, to)| {
        let run = &mut into[at..at + (to - from)];
        at += to - from;
        crate::host::read_title(from as *const u8, run)
    });
    let crate::memory::staging::Piece { buffer: upload, offset, arena, .. } = piece;
    let mut sends = sends();
    if !all_read {
        sends.staging.taken(arena, 0);
        return false;
    }
    let dst_at = shadow.base_offset();
    sends.sends.push(OwnedSend { copy: shadow.clone(), upload, dst_at, offset, len: bytes, parts, arena });
    super::object_direct::queued(shadow);
    OWNED_WAITING.store(true, Ordering::Release);
    drop(sends);
    if let Some(object) = &shadow.uploaded {
        crate::memory::buffer_objects::sent_pieces(object, bytes);
    }
    true
}

#[cfg(test)]
thread_local! {
    pub(super) static PAUSE: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

#[cfg(test)]
pub(super) static PAUSES: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(super) fn pause_after_read() {
    let pause = PAUSE.get();
    if !pause.is_zero() {
        PAUSES.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(pause);
    }
}
