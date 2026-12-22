// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod image;
mod references;

use iced_x86::{Decoder, DecoderOptions, Mnemonic};

use image::{FunctionAt, Mapped};
use references::Ranges;

#[derive(Debug, Clone, Copy)]
pub enum Sites {
    Searched(u32),
    Listed(&'static [u32]),
}

#[derive(Debug, Clone, Copy)]
pub struct Moved {
    pub rva: u32,
    pub len: u32,
    pub room: u32,
    pub sites: Sites,
    pub extra: &'static [u32],
    pub fields: &'static [(u32, i32)],
    pub subtracting: &'static [(u32, i32)],
}

#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("the image's headers cannot be read")]
    Headers,
    #[error("range {0} (title+{1:#x}) has {2} references in this image, not {3}")]
    Sites(usize, u32, u32, u32),
    #[error("an absolute pointer at title+{0:#x} points into range {1}")]
    Pointer(u32, usize),
    #[error("the operand at title+{0:#x} may address range {1} from the image base")]
    ImageRelative(u32, usize),
    #[error("the instruction at title+{0:#x} named for range {1} has no RIP-relative operand")]
    Extra(u32, usize),
    #[error("the instruction at title+{0:#x} does not address range {1}")]
    Listed(u32, usize),
    #[error("no room near the image for {0:#x} bytes")]
    NoRoom(usize),
    #[error("the block of ours is out of reach of the reference at title+{0:#x}")]
    Reach(u32),
    #[error("the code at title+{0:#x} cannot be made writable")]
    Protect(u32),
}

#[derive(Clone, Copy)]
struct Reference {
    field: u32,
    range: usize,
    subtracts: bool,
}

pub unsafe fn move_data(base: usize, moved: &[Moved]) -> Result<Vec<usize>, MoveError> {
    let image = unsafe { Mapped::read(base) }.ok_or(MoveError::Headers)?;
    let [_, ..] = moved else { return Ok(Vec::new()) };
    let to_aim = checked_references(&image, base, moved)?;
    let (block, total, homes) = homes_near(base, moved)?;
    let shifts: Vec<i64> = homes.iter().zip(moved).map(|(&home, m)| home as i64 - (base + m.rva as usize) as i64).collect();
    let writes = to_aim
        .iter()
        .map(|r| {
            let old = i64::from(image.u32(r.field).unwrap_or(0) as i32);
            let shift = if r.subtracts { -shifts[r.range] } else { shifts[r.range] };
            i32::try_from(old + shift).map(|new| (r.field, new)).map_err(|_| MoveError::Reach(r.field))
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (m, &home) in moved.iter().zip(&homes) {
        unsafe { std::ptr::copy_nonoverlapping((base + m.rva as usize) as *const u8, home as *mut u8, m.len as usize) };
    }
    unsafe { write_fields(&image, base, &writes) }?;
    tracing::debug!(
        ranges = moved.len(),
        references = writes.len(),
        block = format_args!("{block:#x}"),
        bytes = total,
        "title data: moved"
    );
    Ok(homes)
}

fn checked_references(image: &Mapped, base: usize, moved: &[Moved]) -> Result<Vec<Reference>, MoveError> {
    let ranges = Ranges::new(moved.iter().map(|m| (m.rva, m.len)));
    let pointing_in = image.pointer_sites().into_iter().find_map(|site| {
        let rva = u32::try_from(image.u64(site).unwrap_or(0).wrapping_sub(base as u64)).ok()?;
        ranges.holding(i64::from(rva)).map(|range| MoveError::Pointer(site, range))
    });
    if let Some(error) = pointing_in {
        return Err(error);
    }
    let found = match moved.iter().any(|m| matches!(m.sites, Sites::Searched(_))) {
        true => references::find(image, &ranges, moved.len())?,
        false => vec![Vec::new(); moved.len()],
    };
    let mut to_aim: Vec<Reference> = Vec::new();
    for (range, (m, found)) in moved.iter().zip(found).enumerate() {
        let sites = match m.sites {
            Sites::Searched(expected) if found.len() as u32 == expected => found,
            Sites::Searched(expected) => return Err(MoveError::Sites(range, m.rva, found.len() as u32, expected)),
            Sites::Listed(instructions) => {
                let aimed = |&at: &u32| {
                    let (field, target) = references::displacement_of(image, at)?;
                    (ranges.holding(target) == Some(range)).then_some(field)
                };
                instructions.iter().map(|at| aimed(at).ok_or(MoveError::Listed(*at, range))).collect::<Result<_, _>>()?
            }
        };
        to_aim.extend(sites.into_iter().map(|field| Reference { field, range, subtracts: false }));
        let holding = |&(field, value): &(u32, i32)| match image.u32(field) {
            Some(held) if held as i32 == value => Ok(field),
            _ => Err(MoveError::Extra(field, range)),
        };
        let extra = m.extra.iter().map(|&at| match references::displacement_of(image, at) {
            Some((field, _)) => Ok(field),
            None => Err(MoveError::Extra(at, range)),
        });
        for field in extra.chain(m.fields.iter().map(holding)) {
            to_aim.push(Reference { field: field?, range, subtracts: false });
        }
        for field in m.subtracting.iter().map(holding) {
            to_aim.push(Reference { field: field?, range, subtracts: true });
        }
    }
    Ok(to_aim)
}

fn homes_near(base: usize, moved: &[Moved]) -> Result<(usize, usize, Vec<usize>), MoveError> {
    let lowest = moved.iter().map(|m| m.rva).min().unwrap_or(0);
    let highest = moved.iter().max_by_key(|m| m.rva).map_or(0, |m| m.rva + m.len);
    let mut offsets = Vec::with_capacity(moved.len());
    let mut total = 0;
    for m in moved {
        let skew = (m.rva % 64) as usize;
        offsets.push(total + skew);
        total += (skew + m.room.max(m.len) as usize).next_multiple_of(64);
    }
    let block = crate::tls::alloc_near_bytes(base + lowest as usize, (highest - lowest) as usize, total)
        .map_err(|_| MoveError::NoRoom(total))? as usize;
    Ok((block, total, offsets.into_iter().map(|o| block + o).collect()))
}

unsafe fn write_fields(image: &Mapped, base: usize, writes: &[(u32, i32)]) -> Result<(), MoveError> {
    for section in &image.sections {
        let inside = |&&(field, _): &&(u32, i32)| section.start <= field && field < section.end;
        let poke = || {
            for &(field, value) in writes.iter().filter(inside) {
                unsafe { ((base + field as usize) as *mut i32).write_unaligned(value) };
            }
        };
        let len = (section.end - section.start) as usize;
        unsafe { crate::tls::while_writable(base + section.start as usize, len, poke) }
            .map_err(|_| MoveError::Protect(section.start))?;
    }
    Ok(())
}

pub unsafe fn function_ends(base: usize, starts: &[u32]) -> Vec<Option<u32>> {
    let Some(image) = (unsafe { Mapped::read(base) }) else {
        return vec![None; starts.len()];
    };
    starts
        .iter()
        .map(|&start| match image.function_at(start) {
            FunctionAt::Listed(end) => Some(end),
            FunctionAt::Inside => None,
            FunctionAt::Unlisted { next } => {
                let limit = next.unwrap_or(u32::MAX).min(start.saturating_add(256));
                end_of_leaf(&image, start, limit)
            }
        })
        .collect()
}

fn end_of_leaf(image: &Mapped, start: u32, limit: u32) -> Option<u32> {
    Decoder::with_ip(64, image.bytes(start, limit), u64::from(start), DecoderOptions::NONE)
        .into_iter()
        .map_while(|instruction| (!instruction.is_invalid()).then_some(instruction))
        .find(|instruction| instruction.mnemonic() == Mnemonic::Ret)
        .map(|ret| ret.next_ip() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: u32 = 0x1000;
    const ARRAY: u32 = 0x2000;
    const FROM_BASE: i32 = ARRAY as i32 - 0x40;

    fn small_image() -> usize {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        const HEADER: usize = 0x80;
        const OPTIONAL: usize = HEADER + 24;
        const SECTION: usize = OPTIONAL + 0xF0;
        let base = unsafe { VirtualAlloc(std::ptr::null(), 0x4000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
        assert_ne!(base, 0);
        let image = unsafe { std::slice::from_raw_parts_mut(base as *mut u8, 0x4000) };
        let mut put = |at: usize, bytes: &[u8]| image[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(0x3C, &(HEADER as u32).to_le_bytes());
        put(HEADER, b"PE\0\0");
        put(HEADER + 6, &1u16.to_le_bytes());
        put(HEADER + 20, &0xF0u16.to_le_bytes());
        put(OPTIONAL, &0x20Bu16.to_le_bytes());
        put(OPTIONAL + 56, &0x4000u32.to_le_bytes());
        put(SECTION + 8, &0x1000u32.to_le_bytes());
        put(SECTION + 12, &CODE.to_le_bytes());
        put(SECTION + 36, &0x6000_0020u32.to_le_bytes());
        let code = CODE as usize;
        put(code, &[0x48, 0x8D, 0x0D]);
        put(code + 3, &(ARRAY as i32 - (CODE as i32 + 7)).to_le_bytes());
        put(code + 7, &[0x8B, 0x84, 0x11]);
        put(code + 10, &FROM_BASE.to_le_bytes());
        put(code + 14, &[0x48, 0x8D, 0x84, 0x10]);
        put(code + 18, &(-FROM_BASE).to_le_bytes());
        put(code + 22, &[0xC3]);
        put(ARRAY as usize, &[0x5A; 0x40]);
        base
    }

    fn field(base: usize, rva: u32) -> i64 {
        i64::from(unsafe { ((base + rva as usize) as *const i32).read_unaligned() })
    }

    const MOVED: Moved = Moved {
        rva: ARRAY,
        len: 0x40,
        room: 0x2_0000,
        sites: Sites::Searched(1),
        extra: &[],
        fields: &[(CODE + 10, FROM_BASE)],
        subtracting: &[(CODE + 18, -FROM_BASE)],
    };

    #[test]
    fn a_moved_range_is_followed_by_what_adds_and_what_subtracts_its_place() {
        for sites in [Sites::Searched(1), Sites::Listed(&[CODE])] {
            let base = small_image();
            let homes = unsafe { move_data(base, &[Moved { sites, ..MOVED }]) }.unwrap();
            let shift = homes[0] as i64 - (base + ARRAY as usize) as i64;
            assert_ne!(shift, 0);
            assert_eq!(field(base, CODE + 3), i64::from(ARRAY) - i64::from(CODE + 7) + shift);
            assert_eq!(field(base, CODE + 10), i64::from(FROM_BASE) + shift);
            assert_eq!(field(base, CODE + 18), -(i64::from(FROM_BASE) + shift));
            let home = unsafe { std::slice::from_raw_parts(homes[0] as *const u8, 0x2_0000) };
            assert!(home[..0x40].iter().all(|&b| b == 0x5A));
            assert!(home[0x40..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn a_listed_instruction_that_does_not_address_the_range_moves_nothing() {
        let base = small_image();
        let before = unsafe { std::slice::from_raw_parts(base as *const u8, 0x4000) }.to_vec();
        let elsewhere = Moved { rva: ARRAY + 0x40, ..MOVED };
        for wrong in [
            Moved { sites: Sites::Listed(&[CODE + 7]), ..MOVED },
            Moved { sites: Sites::Listed(&[CODE, CODE + 22]), ..MOVED },
            Moved { sites: Sites::Listed(&[CODE]), ..elsewhere },
        ] {
            assert!(matches!(unsafe { move_data(base, &[wrong]) }, Err(MoveError::Listed(..))));
        }
        assert_eq!(unsafe { std::slice::from_raw_parts(base as *const u8, 0x4000) }, before);
    }

    #[test]
    fn a_field_that_does_not_hold_the_named_value_moves_nothing() {
        let base = small_image();
        let before = unsafe { std::slice::from_raw_parts(base as *const u8, 0x4000) }.to_vec();
        for wrong in [
            Moved { subtracting: &[(CODE + 18, FROM_BASE)], ..MOVED },
            Moved { fields: &[(CODE + 10, FROM_BASE + 1)], ..MOVED },
            Moved { sites: Sites::Searched(2), ..MOVED },
        ] {
            assert!(unsafe { move_data(base, &[wrong]) }.is_err());
        }
        assert_eq!(unsafe { std::slice::from_raw_parts(base as *const u8, 0x4000) }, before);
    }
}
