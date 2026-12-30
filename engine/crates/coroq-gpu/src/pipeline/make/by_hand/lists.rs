// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;

use coroq_shader::RootType;
use coroq_shader::emit::{
    EVERY_ENTRY, HostShader, SLOT_SHIFTS, SLOT_TABLES, StaticSampler, USER_PROMOTED_SRV_SHIFTS, UserData, stage_root_cap,
};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMPARISON_FUNC_NEVER, D3D12_FILTER_MIN_MAG_MIP_POINT, D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
    D3D12_TEXTURE_ADDRESS_MODE_BORDER,
};

use super::super::super::shader_replace::lists_interface;
use crate::submission::descriptor::host::{title_end, view_heap_size};

const GROUP_BASE_WORDS: u32 = 4;

pub(super) const NOTHING_OUTSIDE: StaticSampler = StaticSampler {
    filter: D3D12_FILTER_MIN_MAG_MIP_POINT.0 as u32,
    address: [D3D12_TEXTURE_ADDRESS_MODE_BORDER.0 as u32; 3],
    mip_lod_bias: 0.0,
    max_anisotropy: 1,
    comparison: D3D12_COMPARISON_FUNC_NEVER.0 as u32,
    border: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK.0 as u32,
    min_lod: 0.0,
    max_lod: 12.0,
};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Lists {
    constants: Vec<(u8, u8, u32)>,
    buffers: Vec<(u8, u8, u32, u32)>,
    views: Vec<(u8, u8, u32, u8)>,
    stores: Vec<(u8, u8, u32, u8)>,
    shifts: Option<u32>,
    last_view: Option<u32>,
    sampler: Option<usize>,
}

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().map(|line| line.split_whitespace().collect()).filter(|words: &Vec<&str>| !words.is_empty())
}

fn shape(word: &str) -> Option<u8> {
    const UNSIGNED: u8 = 0x80;
    Some(match word {
        "tex1d" => 1,
        "tex2d" => 2,
        "tex2du" => 2 | UNSIGNED,
        "tex3d" => 4,
        "tex3du" => 4 | UNSIGNED,
        "texcube" => 5,
        "tex2darray" => 7,
        "tex2darrayu" => 7 | UNSIGNED,
        "buf" => 10,
        "bufu" => 10 | UNSIGNED,
        "raw" => 11,
        _ => return None,
    })
}

impl Lists {
    pub(super) fn read([constants, buffers, views, stores]: [&str; 4]) -> Option<Lists> {
        let (mut shifts, mut last_view, mut sampler) = (None, None, None);
        let mut its_words = |row: &[&str]| match row {
            ["shift", word] => {
                shifts = word.parse().ok();
                true
            }
            ["heap", last] => {
                last_view = last.parse().ok();
                last_view.is_some()
            }
            ["sampler", register] => {
                sampler = register.parse().ok();
                sampler.is_some()
            }
            _ => false,
        };
        let buffers: Vec<_> = rows(buffers).filter(|row| !its_words(row)).collect();
        let views: Vec<_> = rows(views).filter(|row| !its_words(row)).collect();
        let shaped = |row: Vec<&str>| match row[..] {
            [register, table, entry, kind] => {
                Some((register.parse().ok()?, table.parse().ok()?, entry.parse().ok()?, shape(kind)?))
            }
            _ => None,
        };
        Some(Lists {
            constants: rows(constants)
                .map(|row| match row[..] {
                    [register, table, entry] => Some((register.parse().ok()?, table.parse().ok()?, entry.parse().ok()?)),
                    _ => None,
                })
                .collect::<Option<_>>()?,
            buffers: buffers
                .into_iter()
                .map(|row| match row[..] {
                    [register, table, entry, bytes] => {
                        Some((register.parse().ok()?, table.parse().ok()?, entry.parse().ok()?, bytes.parse().ok()?))
                    }
                    _ => None,
                })
                .collect::<Option<_>>()?,
            views: views.into_iter().map(shaped).collect::<Option<_>>()?,
            stores: rows(stores).map(shaped).collect::<Option<_>>()?,
            shifts,
            last_view,
            sampler,
        })
    }

    pub(super) fn bind(&self, host: &mut HostShader) -> Result<(), String> {
        if !lists_interface(host) {
            return Err("the title's program does not translate in the lists' form".to_owned());
        }
        let end = title_end(view_heap_size());
        if let Some(last) = self.last_view.filter(|&last| last != end) {
            return Err(format!("it picks views up to {last}, the title's end at {end}"));
        }
        if let Some(register) = self.sampler {
            let next = host.static_samplers.len();
            if register != next {
                return Err(format!("its sampler is s{register}, after the title's comes s{next}"));
            }
            host.static_samplers.push(NOTHING_OUTSIDE);
        }
        host.root_srvs.retain(|&slot| slot != SLOT_TABLES && (slot != SLOT_SHIFTS || self.last_view.is_some()));
        host.root_cbvs.extend(self.constants.iter().map(|constant| constant.0));
        host.root_srvs.extend(self.buffers.iter().map(|buffer| buffer.0));
        host.promoted_cbvs.clone_from(&self.constants);
        host.promoted_srvs.clone_from(&self.buffers);
        host.promoted_table_srvs.clone_from(&self.views);
        host.promoted_table_srvs.sort_unstable_by_key(|view| view.0);
        host.promoted_table_uavs.clone_from(&self.stores);
        if let Some(index) = self.shifts {
            if host.user_data.iter().any(|word| word.index == index) {
                return Err(format!("the title uses word {index}, the one of its shifts"));
            }
            let root = RootType::Other(USER_PROMOTED_SRV_SHIFTS);
            host.user_data.push(UserData { index, slot: 0, root, dword: 0 });
            host.user_data.sort_by_key(|word| word.index);
        }
        let over = (host.root_dwords() + GROUP_BASE_WORDS).saturating_sub(stage_root_cap(host.stage));
        if over != 0 {
            host.promoted_bundle = u8::try_from(over + 1)
                .ok()
                .filter(|&views| usize::from(views) <= host.promoted_table_srvs.len())
                .ok_or_else(|| format!("it takes {over} words more than a root signature holds"))?;
        }
        let tables: BTreeSet<_> = host.user_data.iter().filter(|word| word.root == RootType::Table).map(|word| word.slot).collect();
        host.slot_views = tables.into_iter().map(|slot| (slot, EVERY_ENTRY)).collect();
        host.half_views.clear();
        host.half_accesses = 0;
        host.lds_meetings = [0; 2];
        Ok(())
    }
}
