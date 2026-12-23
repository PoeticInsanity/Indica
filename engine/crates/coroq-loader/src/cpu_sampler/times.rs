// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use super::report::{Symbols, primary_start, short_module};
use super::{Module, find_module};

const MOST_BYTES: usize = 1 << 30;

pub(super) struct Times {
    out: BufWriter<File>,
    told: HashMap<usize, usize>,
    named: HashSet<u64>,
    unnamed: HashSet<u64>,
    line: Vec<u8>,
    written: usize,
}

impl Times {
    pub(super) fn create(path: &Path) -> Option<Times> {
        match File::create(path) {
            Ok(file) => {
                tracing::info!(file = %path.display(), "cpu sampler: every look goes there too, with its time and its thread (COROQ_CPU_SAMPLER_TIMES)");
                Some(Times {
                    out: BufWriter::with_capacity(1 << 20, file),
                    told: HashMap::new(),
                    named: HashSet::new(),
                    unnamed: HashSet::new(),
                    line: Vec::new(),
                    written: 0,
                })
            }
            Err(e) => {
                tracing::warn!(error = %e, "cpu sampler: {} cannot be written (COROQ_CPU_SAMPLER_TIMES)", path.display());
                None
            }
        }
    }

    pub(super) fn look(&mut self, tsc: u64, thread: u32, modules: &[Module], frames: &[u64]) {
        self.line.clear();
        let _ = write!(self.line, "look,{tsc},{thread}");
        for (depth, &frame) in frames.iter().enumerate() {
            let at = if depth == 0 { frame } else { frame.saturating_sub(1) };
            let Some(module) = find_module(modules, at) else {
                self.line.extend_from_slice(b",?");
                continue;
            };
            let next = self.told.len();
            let number = *self.told.entry(module.base).or_insert(next);
            if number == next {
                let row = format!("module,{number},{}\n", short_module(&module.path));
                self.line.splice(0..0, row.into_bytes());
            }
            let start = primary_start(modules, at).unwrap_or(at);
            if !self.named.contains(&start) {
                self.unnamed.insert(start);
            }
            let _ = write!(self.line, ",{number}:{:x}", start as usize - module.base);
        }
        self.put();
    }

    fn put(&mut self) {
        self.line.push(b'\n');
        if self.written + self.line.len() <= MOST_BYTES {
            self.written += self.line.len();
            let _ = self.out.write_all(&self.line);
        } else if self.written < MOST_BYTES {
            self.written = MOST_BYTES;
            tracing::warn!("cpu sampler: the file of looks has reached {} MiB, nothing more goes there", MOST_BYTES >> 20);
        }
    }

    pub(super) fn names(&mut self, modules: &[Module], symbols: &mut Symbols) {
        for start in std::mem::take(&mut self.unnamed) {
            let known = find_module(modules, start).and_then(|m| Some((self.told.get(&m.base)?, m.base)));
            if let Some((&number, base)) = known {
                self.line.clear();
                let _ = write!(self.line, "name,{number}:{:x},{}", start as usize - base, symbols.name_at(modules, start));
                self.put();
            }
            self.named.insert(start);
        }
        let _ = self.out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline(never)]
    fn known() -> u64 {
        known as *const () as u64
    }

    #[test]
    fn a_look_is_written_with_its_time_its_thread_and_the_functions_it_was_in() {
        let path = std::env::temp_dir().join(format!("coroq-looks-{}.csv", std::process::id()));
        let own = unsafe { windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) } as usize;
        let modules = [unsafe { super::super::module_table(own) }.unwrap()];
        let mut times = Times::create(&path).unwrap();
        let start = known();
        let mut symbols = Symbols::open();
        times.look(77, 5, &modules, &[start, start + 1, 16]);
        times.names(&modules, &mut symbols);
        times.look(99, 6, &modules, &[start]);
        times.names(&modules, &mut symbols);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let (module, at) = (short_module(&modules[0].path), format!("0:{:x}", start as usize - own));
        let name = symbols.name_at(&modules, start);
        assert_eq!(text, format!("module,0,{module}\nlook,77,5,{at},{at},?\nname,{at},{name}\nlook,99,6,{at}\n"));
        assert!(!name.is_empty());
    }
}
