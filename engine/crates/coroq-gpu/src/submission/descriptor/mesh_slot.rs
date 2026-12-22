use super::{Heap, SHADER_HEAPS};

pub(crate) fn shows(owner: usize, serial: u64, slot: u32, buffer: usize) -> Option<bool> {
    let heaps = SHADER_HEAPS.ranges.try_read().ok()?;
    let &(_, _, address) = heaps.iter().take(16).find(|&&(_, _, at)| at == owner)?;
    let heap = unsafe { &*(address as *const Heap) };
    let host = heap.host.get()?;
    if host.serial() != serial {
        return None;
    }
    host.slot_shows_now(slot, buffer)
}
