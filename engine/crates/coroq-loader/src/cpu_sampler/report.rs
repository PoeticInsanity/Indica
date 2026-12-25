// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGEHLP_LINEW64, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_FAIL_CRITICAL_ERRORS,
    SYMFLAG_EXPORT, SYMOPT_LOAD_LINES, SYMOPT_NO_PROMPTS, SYMOPT_UNDNAME, SymAddrIncludeInlineTrace, SymCleanup, SymFromAddrW,
    SymFromInlineContextW, SymGetLineFromAddrW64, SymGetLineFromInlineContextW, SymInitializeW, SymLoadModuleExW,
    SymQueryInlineTrace, SymSetOptions,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};

use super::{Module, PHASES, Samples, Weight, find_module, function_entry, tsc};

const TOP: usize = 30;
const TOP_IN_GROUP: usize = 12;
const GROUPS_DETAILED: usize = 14;
const NAME_CHARS: usize = 150;

struct Place {
    module: u32,
    functions: Vec<u32>,
    line: String,
}

pub(crate) struct Symbols {
    process: HANDLE,
    loaded: HashSet<usize>,
    places: HashMap<(u64, bool), Rc<Place>>,
    names: Vec<String>,
    ids: HashMap<String, u32>,
    modules: Vec<String>,
    module_ids: HashMap<String, u32>,
}

impl Symbols {
    pub(crate) fn open() -> Symbols {
        let mut symbols = Symbols {
            process: null_mut(),
            loaded: HashSet::new(),
            places: HashMap::new(),
            names: Vec::new(),
            ids: HashMap::new(),
            modules: Vec::new(),
            module_ids: HashMap::new(),
        };
        let dir: Vec<u16> = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.as_os_str().encode_wide().chain([0]).collect()))
            .unwrap_or_else(|| vec![0]);
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, GetCurrentProcessId());
            if process.is_null() {
                return symbols;
            }
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES | SYMOPT_FAIL_CRITICAL_ERRORS | SYMOPT_NO_PROMPTS);
            if SymInitializeW(process, dir.as_ptr(), 0) == 0 {
                CloseHandle(process);
                return symbols;
            }
            symbols.process = process;
        }
        symbols
    }

    fn load(&mut self, modules: &[Module]) {
        if self.process.is_null() {
            return;
        }
        for m in modules {
            if self.loaded.insert(m.base) {
                let path: Vec<u16> = m.path.encode_utf16().chain([0]).collect();
                let size = (m.end - m.base) as u32;
                unsafe { SymLoadModuleExW(self.process, null_mut(), path.as_ptr(), null(), m.base as u64, size, null(), 0) };
            }
        }
    }

    fn function_id(&mut self, name: String) -> u32 {
        if let Some(&id) = self.ids.get(&name) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(name.clone());
        self.ids.insert(name, id);
        id
    }

    fn module_id(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.module_ids.get(name) {
            return id;
        }
        let id = self.modules.len() as u32;
        self.modules.push(name.to_owned());
        self.module_ids.insert(name.to_owned(), id);
        id
    }

    fn place(&mut self, modules: &[Module], address: u64, leaf: bool) -> Rc<Place> {
        if let Some(p) = self.places.get(&(address, leaf)) {
            return p.clone();
        }
        let at = if leaf { address } else { address.saturating_sub(1) };
        let module = find_module(modules, at);
        let module_name = module.map_or("(no module)", |m| short_module(&m.path)).to_owned();
        let module_id = self.module_id(&module_name);
        let own = module.is_some_and(|m| m.base == std::ptr::addr_of!(__ImageBase) as usize);
        let start = primary_start(modules, at);
        let mut functions = Vec::new();
        let mut line = String::new();
        if !self.process.is_null() && module.is_some() {
            let inlined = unsafe { SymAddrIncludeInlineTrace(self.process, at) };
            let (mut context, mut index) = (0u32, 0u32);
            if inlined > 0 && unsafe { SymQueryInlineTrace(self.process, at, 0, at, at, &mut context, &mut index) } != 0 {
                for i in 0..inlined {
                    if let Some((name, _, _)) = self.symbol(at, Some(context + i)) {
                        functions.push(shown(own, &module_name, name));
                    }
                    if i == 0 {
                        line = self.line(at, Some(context));
                    }
                }
            }
            if line.is_empty() {
                line = self.line(at, None);
            }
        }
        let physical = match self.symbol(at, None) {
            Some((name, symbol_at, export)) if !export || start.is_none_or(|s| symbol_at >= s) => shown(own, &module_name, name),
            _ => match (module, start) {
                (Some(m), Some(s)) => format!("{module_name}!sub_{:x}", s as usize - m.base),
                (Some(m), None) => format!("{module_name}!+{:x}", at as usize - m.base),
                (None, _) => "(code outside any module)".to_owned(),
            },
        };
        let mut ids: Vec<u32> = functions.into_iter().map(|n| self.function_id(n)).collect();
        let physical = self.function_id(physical);
        if ids.last() != Some(&physical) {
            ids.push(physical);
        }
        let place = Rc::new(Place { module: module_id, functions: ids, line });
        self.places.insert((address, leaf), place.clone());
        place
    }

    pub(super) fn name_at(&mut self, modules: &[Module], start: u64) -> &str {
        let place = self.place(modules, start, true);
        place.functions.last().map_or("", |&id| &self.names[id as usize])
    }

    fn symbol(&self, at: u64, inline: Option<u32>) -> Option<(String, u64, bool)> {
        if self.process.is_null() {
            return None;
        }
        const ROOM: usize = 1024;
        #[repr(C)]
        struct Record {
            info: SYMBOL_INFOW,
            room: [u16; ROOM],
        }
        let mut record: Record = unsafe { std::mem::zeroed() };
        record.info.SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
        record.info.MaxNameLen = ROOM as u32;
        let mut displacement = 0u64;
        let found = unsafe {
            match inline {
                Some(context) => SymFromInlineContextW(self.process, at, context, &mut displacement, &mut record.info),
                None => SymFromAddrW(self.process, at, &mut displacement, &mut record.info),
            }
        };
        if found == 0 {
            return None;
        }
        let len = (record.info.NameLen as usize).min(ROOM);
        let name = unsafe {
            let start = (&raw const record).cast::<u8>().add(std::mem::offset_of!(SYMBOL_INFOW, Name)).cast::<u16>();
            String::from_utf16_lossy(std::slice::from_raw_parts(start, len))
        };
        let export = record.info.Flags & SYMFLAG_EXPORT != 0;
        Some((name, at.wrapping_sub(displacement), export))
    }

    fn line(&self, at: u64, inline: Option<u32>) -> String {
        let mut line = IMAGEHLP_LINEW64 { SizeOfStruct: size_of::<IMAGEHLP_LINEW64>() as u32, ..Default::default() };
        let mut column = 0u32;
        let found = unsafe {
            match inline {
                Some(context) => SymGetLineFromInlineContextW(self.process, at, context, 0, &mut column, &mut line),
                None => SymGetLineFromAddrW64(self.process, at, &mut column, &mut line),
            }
        };
        if found == 0 || line.FileName.is_null() {
            return String::new();
        }
        let file = unsafe {
            let len = (0..4096).take_while(|&i| *line.FileName.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(line.FileName, len))
        };
        format!("{}:{}", short_path(&file), line.LineNumber)
    }
}

impl Drop for Symbols {
    fn drop(&mut self) {
        if !self.process.is_null() {
            unsafe {
                SymCleanup(self.process);
                CloseHandle(self.process);
            }
        }
    }
}

fn shown(own: bool, module: &str, name: String) -> String {
    if own { name } else { format!("{module}!{name}") }
}

unsafe extern "C" {
    static __ImageBase: u8;
}

pub(super) fn primary_start(modules: &[Module], at: u64) -> Option<u64> {
    let (base, mut entry) = function_entry(modules, at)?;
    for _ in 0..32 {
        let e = unsafe { &*entry };
        let info = (base + u64::from(unsafe { e.Anonymous.UnwindInfoAddress })) as *const u8;
        let (flags, codes) = unsafe { (*info >> 3, *info.add(2) as usize) };
        if flags & 0x4 == 0 {
            return Some(base + u64::from(e.BeginAddress));
        }
        let chained = unsafe { info.add(4 + ((codes + 1) & !1) * 2) } as *const IMAGE_RUNTIME_FUNCTION_ENTRY;
        entry = chained;
    }
    None
}

pub(crate) fn short_module(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let lower = file.to_ascii_lowercase();
    let own = std::env::current_exe()
        .ok()
        .and_then(|e| e.file_name().map(|f| f.to_string_lossy().to_ascii_lowercase()));
    if lower.ends_with(".exe") && own.is_some_and(|o| o != lower) {
        return "title.exe";
    }
    file
}

fn short_path(path: &str) -> &str {
    for root in ["crates", "apps", "library"] {
        let found = [format!("\\{root}\\"), format!("/{root}/")].iter().filter_map(|r| path.rfind(r.as_str())).max();
        if let Some(at) = found {
            return &path[at + 1..];
        }
    }
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

struct Stack {
    group: u16,
    phase: u8,
    leaf: Rc<Place>,
    leaf_address: u64,
    chain: Vec<u32>,
    weight: Weight,
    blocked: bool,
}

pub(crate) fn text(s: &Samples, sym: &mut Symbols) -> (String, String) {
    sym.load(&s.modules);
    let mut stacks = Vec::with_capacity(s.stacks.len() + s.blocked.len());
    let all = s.stacks.iter().map(|e| (e, false)).chain(s.blocked.iter().map(|e| (e, true)));
    for ((key, &weight), blocked) in all {
        let (meta, frames) = (key[0], &key[1..]);
        let mut chain = Vec::with_capacity(frames.len() * 2);
        let mut leaf = None;
        for (i, &f) in frames.iter().enumerate() {
            let place = sym.place(&s.modules, f, i == 0);
            chain.extend_from_slice(&place.functions);
            if i == 0 {
                leaf = Some(place);
            }
        }
        let Some(leaf) = leaf else { continue };
        let (group, phase) = ((meta >> 8) as u16, (meta & 0xFF) as u8);
        stacks.push(Stack { group, phase, leaf, leaf_address: frames[0], chain, weight, blocked });
    }
    let seconds = s.started.0.elapsed().as_secs_f64().max(1e-3);
    let tsc_hz = (tsc().wrapping_sub(s.started.1) as f64 / seconds).max(1.0);

    let mut out = String::new();
    let _ = writeln!(out, "Indica CPU samples (COROQ_CPU_SAMPLER)");
    let _ = writeln!(
        out,
        "{} Hz, {:.0} s sampled, {} distinct stacks running and {} blocked, {} thread names, cycle counter {:.3} GHz",
        s.hz,
        seconds,
        s.stacks.len(),
        s.blocked.len(),
        s.groups.len(),
        tsc_hz / 1e9
    );
    let _ = writeln!(
        out,
        "Figures are processor time: ms/s = milliseconds of one core per second of wall time (divide by the fps for ms per frame);\n\
         % = share of the section's sampled running time. self = the innermost function (inlined ones included); incl = anywhere on the stack.\n\
         Each look at a thread weighs the cycles it spent since the previous look. Threads that spent under 2 % of the interval are not\n\
         suspended (short runs). Threads found blocked in a system call are filed apart (blocked): their cycles went to work done before\n\
         they blocked, which the look cannot see; the function tables count running looks only.\n\
         coroq-image-<hash>.dll are the loader's copies of the title's images; sub_<offset> is a function's start in its module.\n"
    );
    let phases: Vec<u8> = (1..PHASES as u8).filter(|&p| s.wall[p as usize].as_secs_f64() > 0.0).collect();
    for &p in &phases {
        section(&mut out, s, sym, &stacks, tsc_hz, &format!("zone {p}, measured flight"), &|q| q == p, true);
    }
    if phases.len() > 1 {
        section(&mut out, s, sym, &stacks, tsc_hz, "all measured flights", &|q| q != 0, true);
    }
    section(&mut out, s, sym, &stacks, tsc_hz, "outside measured flights", &|q| q == 0, phases.is_empty());

    let mut raw = String::new();
    let _ = writeln!(raw, "# tsc_hz {tsc_hz:.0}");
    for (p, w) in s.wall.iter().enumerate().filter(|(_, w)| !w.is_zero()) {
        let _ = writeln!(raw, "W {p} {:.3}", w.as_secs_f64());
    }
    for (i, name) in sym.names.iter().enumerate() {
        let _ = writeln!(raw, "N {i} {name}");
    }
    for st in &stacks {
        let group = s.groups.get(st.group as usize).map_or("?", String::as_str).replace(' ', "_");
        let _ = write!(raw, "S {} {} {} {} {group}", st.weight.cycles, st.weight.samples, u8::from(st.blocked), st.phase);
        for f in &st.chain {
            let _ = write!(raw, " {f}");
        }
        raw.push('\n');
    }
    raw.push_str(&instructions(&stacks, &s.modules, &s.groups));
    (out, raw)
}

fn instructions(stacks: &[Stack], modules: &[Module], groups: &[String]) -> String {
    let mut held: HashMap<(u64, u8, u16), (Weight, &Place)> = HashMap::new();
    for st in stacks.iter().filter(|st| !st.blocked) {
        let (w, _) = held.entry((st.leaf_address, st.phase, st.group)).or_insert((Weight::default(), &st.leaf));
        w.cycles += st.weight.cycles;
        w.samples += st.weight.samples;
    }
    let mut rows: Vec<_> = held.into_iter().collect();
    rows.sort_unstable_by_key(|&(at, (w, _))| (std::cmp::Reverse(w.cycles), at));
    let mut out = String::new();
    for ((at, phase, group), (w, place)) in rows {
        let Some(m) = find_module(modules, at) else { continue };
        let group = groups.get(group as usize).map_or("?", String::as_str).replace(' ', "_");
        let _ = write!(out, "I {} {} {phase} {group} {}+{:x}", w.cycles, w.samples, short_module(&m.path), at as usize - m.base);
        for f in &place.functions {
            let _ = write!(out, " {f}");
        }
        out.push('\n');
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn section(out: &mut String, s: &Samples, sym: &Symbols, stacks: &[Stack], tsc_hz: f64, title: &str, keep: &dyn Fn(u8) -> bool, detailed: bool) {
    let wall: f64 = (0..PHASES).filter(|&p| keep(p as u8)).map(|p| s.wall[p].as_secs_f64()).sum();
    let wall = wall.max(1e-3);
    let ms = |cycles: u64| cycles as f64 / tsc_hz / wall * 1000.0;
    let chosen: Vec<&Stack> = stacks.iter().filter(|st| keep(st.phase) && !st.blocked).collect();
    let waits: Vec<&Stack> = stacks.iter().filter(|st| keep(st.phase) && st.blocked).collect();
    let total: u64 = chosen.iter().map(|st| st.weight.cycles).sum();
    let samples: u64 = chosen.iter().map(|st| u64::from(st.weight.samples)).sum();
    let share = |cycles: u64| if total == 0 { 0.0 } else { cycles as f64 * 100.0 / total as f64 };
    let (rounds, took) = (0..PHASES)
        .filter(|&p| keep(p as u8))
        .fold((0u64, 0f64), |(n, t), p| (n + s.rounds[p].0, t + s.rounds[p].1.as_secs_f64()));
    let _ = writeln!(out, "==================================================================================================");
    let _ = writeln!(
        out,
        "{title}: {wall:.1} s of wall time, {samples} samples, {:.0} ms/s sampled ({:.1} cores busy); sampler round {:.0} us on average",
        ms(total),
        ms(total) / 1000.0,
        if rounds == 0 { 0.0 } else { took / rounds as f64 * 1e6 }
    );
    let _ = writeln!(out, "==================================================================================================\n");

    let mut by_module: HashMap<u32, u64> = HashMap::new();
    for st in &chosen {
        *by_module.entry(st.leaf.module).or_default() += st.weight.cycles;
    }
    let _ = writeln!(out, "Modules (where the sampled instruction was)");
    for (module, cycles) in sorted(by_module).into_iter().take(16) {
        let _ = writeln!(out, "  {:>6.1} %  {:>7.1} ms/s  {}", share(cycles), ms(cycles), sym.modules[module as usize]);
    }

    let mut by_group: HashMap<u16, Weight> = HashMap::new();
    for st in &chosen {
        let w = by_group.entry(st.group).or_default();
        w.cycles += st.weight.cycles;
        w.samples += st.weight.samples;
    }
    let mut blocked_by_group: HashMap<u16, u64> = HashMap::new();
    for st in &waits {
        *blocked_by_group.entry(st.group).or_default() += st.weight.cycles;
    }
    let mut idle_by_group: HashMap<u16, u64> = HashMap::new();
    for (&(g, p), &c) in &s.idle {
        if keep(p) {
            *idle_by_group.entry(g).or_default() += c;
        }
    }
    let mut groups: Vec<(u16, Weight)> = by_group.into_iter().collect();
    groups.sort_by_key(|a| std::cmp::Reverse(a.1.cycles));
    let _ = writeln!(out, "\nThreads (by name, numbers folded)");
    let _ = writeln!(out, "  {:>6}  {:>7}  {:>8}  {:>12}  {:>12}  name", "%", "ms/s", "samples", "blocked", "short runs");
    for (g, w) in groups.iter().take(40) {
        let idle = idle_by_group.get(g).copied().unwrap_or(0);
        let blocked = blocked_by_group.get(g).copied().unwrap_or(0);
        let _ = writeln!(
            out,
            "  {:>6.1}  {:>7.1}  {:>8}  {:>7.1} ms/s  {:>7.1} ms/s  {}",
            share(w.cycles),
            ms(w.cycles),
            w.samples,
            ms(blocked),
            ms(idle),
            s.groups.get(*g as usize).map_or("?", String::as_str)
        );
    }

    let top_functions = |filter: &dyn Fn(&Stack) -> bool, n: usize, out: &mut String, label: &str| {
        let mut own: HashMap<u32, u64> = HashMap::new();
        let mut incl: HashMap<u32, u64> = HashMap::new();
        let mut seen: Vec<u32> = Vec::new();
        let mut sub_total = 0u64;
        for st in chosen.iter().filter(|st| filter(st)) {
            sub_total += st.weight.cycles;
            if let Some(&f) = st.leaf.functions.first() {
                *own.entry(f).or_default() += st.weight.cycles;
            }
            seen.clear();
            for &f in &st.chain {
                if !seen.contains(&f) {
                    seen.push(f);
                    *incl.entry(f).or_default() += st.weight.cycles;
                }
            }
        }
        let pct = |c: u64| if sub_total == 0 { 0.0 } else { c as f64 * 100.0 / sub_total as f64 };
        let _ = writeln!(out, "  {label}: by self");
        let _ = writeln!(out, "    {:>6}  {:>7}  {:>6}  function", "self %", "ms/s", "incl %");
        for (f, c) in sorted(own.clone()).into_iter().take(n) {
            let _ = writeln!(
                out,
                "    {:>6.1}  {:>7.1}  {:>6.1}  {}",
                pct(c),
                ms(c),
                pct(incl.get(&f).copied().unwrap_or(0)),
                clip(&sym.names[f as usize])
            );
        }
        let _ = writeln!(out, "  {label}: by inclusive");
        let _ = writeln!(out, "    {:>6}  {:>7}  {:>6}  function", "incl %", "ms/s", "self %");
        for (f, c) in sorted(incl).into_iter().take(n) {
            let _ = writeln!(
                out,
                "    {:>6.1}  {:>7.1}  {:>6.1}  {}",
                pct(c),
                ms(c),
                pct(own.get(&f).copied().unwrap_or(0)),
                clip(&sym.names[f as usize])
            );
        }
    };

    let _ = writeln!(out, "\nFunctions, all threads");
    top_functions(&|_| true, TOP, out, "all threads");

    if detailed {
        for (g, w) in groups.iter().take(GROUPS_DETAILED) {
            if share(w.cycles) < 1.5 {
                break;
            }
            let name = s.groups.get(*g as usize).map_or("?", String::as_str);
            let _ = writeln!(out, "\nThread \"{name}\" ({:.1} %, {:.1} ms/s)", share(w.cycles), ms(w.cycles));
            top_functions(&|st| st.group == *g, TOP_IN_GROUP, out, name);
        }

        let mut by_address: HashMap<u64, (u64, Rc<Place>)> = HashMap::new();
        for st in &chosen {
            let e = by_address.entry(st.leaf_address).or_insert_with(|| (0, st.leaf.clone()));
            e.0 += st.weight.cycles;
        }
        let mut addresses: Vec<(u64, (u64, Rc<Place>))> = by_address.into_iter().collect();
        addresses.sort_by_key(|a| std::cmp::Reverse(a.1.0));

        let mut lines: HashMap<u32, HashMap<&str, u64>> = HashMap::new();
        let mut own_total: HashMap<u32, u64> = HashMap::new();
        for (_, (cycles, place)) in &addresses {
            let Some(&f) = place.functions.first() else { continue };
            if place.line.is_empty() {
                continue;
            }
            *lines.entry(f).or_default().entry(place.line.as_str()).or_default() += cycles;
            *own_total.entry(f).or_default() += cycles;
        }
        let _ = writeln!(out, "\nHottest lines of the engine's heaviest functions (self)");
        for (f, c) in sorted(own_total).into_iter().take(12) {
            let _ = writeln!(out, "  {:>6.2} %  {}", share(c), clip(&sym.names[f as usize]));
            let mut by_line: Vec<(&str, u64)> = lines.remove(&f).unwrap_or_default().into_iter().collect();
            by_line.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
            for (line, lc) in by_line.into_iter().take(8) {
                let _ = writeln!(out, "      {:>6.2} %  {line}", share(lc));
            }
        }

        let _ = writeln!(out, "\nHottest instructions");
        for (address, (cycles, place)) in addresses.into_iter().take(TOP) {
            let module = find_module(&s.modules, address).map_or(0, |m| address as usize - m.base);
            let f = place.functions.first().map_or("?", |&f| sym.names[f as usize].as_str());
            let _ = writeln!(
                out,
                "  {:>6.2} %  {}+{module:#x}  {}  {}",
                share(cycles),
                sym.modules[place.module as usize],
                clip(f),
                place.line
            );
        }

        let mut own: HashMap<u32, u64> = HashMap::new();
        for st in &chosen {
            if let Some(&f) = st.leaf.functions.first() {
                *own.entry(f).or_default() += st.weight.cycles;
            }
        }
        let _ = writeln!(out, "\nCallers of the hottest functions (self, then up to three callers)");
        for (f, c) in sorted(own).into_iter().take(15) {
            let mut paths: HashMap<[u32; 3], u64> = HashMap::new();
            for st in chosen.iter().filter(|st| st.chain.first() == Some(&f)) {
                let mut callers = [u32::MAX; 3];
                let mut chain = st.chain.iter().copied().skip(1).filter(|&x| x != f);
                for slot in &mut callers {
                    let Some(x) = chain.next() else { break };
                    *slot = x;
                }
                *paths.entry(callers).or_default() += st.weight.cycles;
            }
            let _ = writeln!(out, "  {:>6.1} %  {}", share(c), clip(&sym.names[f as usize]));
            for (path, pc) in sorted(paths).into_iter().take(4) {
                let names: Vec<&str> =
                    path.iter().filter(|&&x| x != u32::MAX).map(|&x| sym.names[x as usize].as_str()).collect();
                let _ = writeln!(out, "      {:>6.1} %  <- {}", share(pc), clip(&names.join("  <-  ")));
            }
        }

        let plumbing = |name: &str| {
            ["ntdll.dll!", "KERNELBASE.dll!", "KERNEL32.DLL!", "win32u.dll!", "std::", "core::", "alloc::", "parking_lot"]
                .iter()
                .any(|p| name.starts_with(p))
        };
        let mut blocked_groups: Vec<(u16, u64)> = blocked_by_group.iter().map(|(&g, &c)| (g, c)).collect();
        blocked_groups.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
        let _ = writeln!(out, "\nWhere threads were found blocked (the cycles they spent before blocking, by the wait's caller)");
        for (g, c) in blocked_groups.into_iter().take(10) {
            let name = s.groups.get(g as usize).map_or("?", String::as_str);
            let _ = writeln!(out, "  \"{name}\": {:.1} ms/s", ms(c));
            let mut sites: HashMap<[u32; 2], u64> = HashMap::new();
            for st in waits.iter().filter(|st| st.group == g) {
                let mut own = st.chain.iter().copied().filter(|&f| !plumbing(&sym.names[f as usize]));
                let site = [own.next().unwrap_or(u32::MAX), own.next().unwrap_or(u32::MAX)];
                *sites.entry(site).or_default() += st.weight.cycles;
            }
            for (site, sc) in sorted(sites).into_iter().take(6) {
                let names: Vec<&str> =
                    site.iter().filter(|&&x| x != u32::MAX).map(|&x| sym.names[x as usize].as_str()).collect();
                let _ = writeln!(out, "    {:>7.1} ms/s  {}", ms(sc), clip(&names.join("  <-  ")));
            }
        }
    }
    let _ = writeln!(out);
}

fn sorted<K: Copy>(map: HashMap<K, u64>) -> Vec<(K, u64)> {
    let mut v: Vec<(K, u64)> = map.into_iter().collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.1));
    v
}

fn clip(name: &str) -> String {
    if name.chars().count() <= NAME_CHARS * 2 {
        return name.to_owned();
    }
    let head: String = name.chars().take(NAME_CHARS * 2).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_instruction_is_told_once_a_zone_and_a_thread_with_the_functions_it_is_in() {
        let module = |base: usize, path: &str| Module { base, end: base + 0x1000, table: null(), count: 0, path: path.into() };
        let modules = [module(0x10000, "D:\\images\\title.dll"), module(0x40000, "driver.dll")];
        let place = |functions: &[u32]| Rc::new(Place { module: 0, functions: functions.to_vec(), line: String::new() });
        let (title, driver) = (place(&[4, 9]), place(&[7]));
        let look = |at: u64, phase: u8, group: u16, cycles: u64, blocked: bool| Stack {
            group,
            phase,
            leaf: if at < 0x40000 { title.clone() } else { driver.clone() },
            leaf_address: at,
            chain: Vec::new(),
            weight: Weight { cycles, samples: 1 },
            blocked,
        };
        let stacks = [
            look(0x10123, 2, 0, 50, false),
            look(0x10123, 2, 0, 30, false),
            look(0x10123, 2, 1, 20, false),
            look(0x10123, 6, 0, 500, false),
            look(0x40008, 2, 0, 60, false),
            look(0x40008, 2, 0, 9_000, true),
            look(0x90000, 2, 0, 700, false),
        ];
        assert_eq!(
            instructions(&stacks, &modules, &["game thread".into(), "render".into()]),
            "I 500 1 6 game_thread title.dll+123 4 9\n\
             I 80 2 2 game_thread title.dll+123 4 9\n\
             I 60 1 2 game_thread driver.dll+8 7\n\
             I 20 1 2 render title.dll+123 4 9\n"
        );
    }
}
