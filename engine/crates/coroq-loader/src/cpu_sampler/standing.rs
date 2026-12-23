// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};

use super::{Context16, DEPTH, Module, Thread, modules_held, open_thread, sample};
use crate::crash::locate;

pub struct Standing {
    pub id: u32,
    pub name: String,
    pub outside: Vec<String>,
    pub title: Vec<usize>,
}

#[derive(Default)]
pub struct TitleThreads {
    held: HashSet<usize>,
    modules: Vec<Module>,
}

impl TitleThreads {
    pub fn look(&mut self) -> Vec<Standing> {
        let Some(title) = crate::threads::title_bounds() else {
            return Vec::new();
        };
        self.read_modules();
        self.standing_in(title)
    }

    fn read_modules(&mut self) {
        if let Some(modules) = modules_held(&mut self.held) {
            self.modules = modules;
        }
    }

    fn standing_in(&self, title: (usize, usize)) -> Vec<Standing> {
        let (process, me) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
        let mut context = Context16(unsafe { std::mem::zeroed() });
        let ids = crate::threads::thread_ids_of(process).unwrap_or_default();
        ids.into_iter().filter(|&id| id != me).filter_map(|id| self.standing_of(id, title, &mut context)).collect()
    }

    fn standing_of(&self, id: u32, (base, size): (usize, usize), context: &mut Context16) -> Option<Standing> {
        let (handle, teb) = open_thread(id)?;
        let mut frames = [0u64; DEPTH];
        let depth = unsafe { sample(&Thread { id, handle, teb, group: 0, cycles: 0 }, &self.modules, context, &mut frames) };
        let name = crate::stacks::read_thread_name(handle);
        unsafe { CloseHandle(handle) };
        let in_title = |&pc: &u64| (pc as usize).checked_sub(base).filter(|&rva| rva < size);
        let frames = &frames[..depth];
        let first = frames.iter().position(|pc| in_title(pc).is_some())?;
        Some(Standing {
            id,
            name,
            outside: frames[..first].iter().map(|&pc| locate(pc as usize)).collect(),
            title: frames[first..].iter().filter_map(in_title).collect(),
        })
    }
}

#[cfg(test)]
mod tests;
