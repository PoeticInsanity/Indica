// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_FAST_READ").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: the builder's descriptions and packed index records are read {} (COROQ_RT_FAST_READ)",
            if on {
                "in place, a faulting copy read again through the kernel"
            } else {
                "as other title memory"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[track_caller]
pub(crate) fn read_into(at: u64, dst: &mut [u8]) -> bool {
    if on()
        && at >= 0x1_0000
        && !dst.is_empty()
        && !crate::memory::regions::touches_taken(at as usize, dst.len())
        && crate::memory::safe_copy::copy_known(at as *const u8, dst.as_mut_ptr(), dst.len())
    {
        return true;
    }
    crate::host::read_into(at as *const u8, dst)
}

#[track_caller]
pub(crate) fn read<T: Copy + Default>(at: u64) -> Option<T> {
    if at == 0 {
        return None;
    }
    let mut v = T::default();
    let bytes = unsafe { std::slice::from_raw_parts_mut((&raw mut v).cast::<u8>(), size_of::<T>()) };
    read_into(at, bytes).then_some(v)
}

pub(super) struct Records {
    at: u64,
    words: Option<Vec<u64>>,
}

const RECORD_WORDS: u64 = 10;

impl Records {
    pub(super) fn read(at: u64, count: u64) -> Self {
        let mut words = vec![0u64; (count * RECORD_WORDS) as usize];
        let bytes = unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 8) };
        let read = at != 0 && !bytes.is_empty() && read_into(at, bytes);
        Records { at, words: read.then_some(words) }
    }

    pub(super) fn u64(&self, i: u64, off: u64) -> Option<u64> {
        match &self.words {
            Some(w) => w.get((i * RECORD_WORDS + off / 8) as usize).copied(),
            None => read::<u64>(self.at + i * RECORD_WORDS * 8 + off),
        }
    }

    pub(super) fn u32(&self, i: u64, off: u64) -> Option<u32> {
        match &self.words {
            Some(_) => self.u64(i, off & !7).map(|v| (v >> (8 * (off & 4))) as u32),
            None => read::<u32>(self.at + i * RECORD_WORDS * 8 + off),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_come_from_the_one_read() {
        let mut words = vec![0u64; 20];
        words[0] = 0x1111_2222_3333_4444;
        words[6] = 0x0000_0007_0000_0005;
        words[10 + 5] = 0xabcd;
        let r = Records { at: 0, words: Some(words) };
        assert_eq!(r.u64(0, 0), Some(0x1111_2222_3333_4444));
        assert_eq!(r.u32(0, 0x30), Some(5));
        assert_eq!(r.u32(0, 0x34), Some(7));
        assert_eq!(r.u64(1, 0x28), Some(0xabcd));
        assert_eq!(r.u64(2, 0), None);
        assert!(wanted(None) && !wanted(Some("0")));
    }
}
