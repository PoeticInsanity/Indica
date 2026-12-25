// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::sync::OnceLock;

use super::layout::Page;
use super::{Buffers, Gathered, Part, asked};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_ALIAS_POOL_DUMP").is_ok_and(|v| v.trim() == "1"))
}

fn runs(numbers: impl Iterator<Item = Option<usize>>) -> String {
    let mut runs: Vec<(Option<usize>, usize)> = Vec::new();
    for number in numbers {
        match runs.last_mut() {
            Some((first, count)) if first.map(|first| first + *count) == number => *count += 1,
            _ => runs.push((number, 1)),
        }
    }
    let text = |&(first, count): &(Option<usize>, usize)| match first {
        None => format!("~{count}"),
        Some(first) if count == 1 => first.to_string(),
        Some(first) => format!("{first}-{}", first + count - 1),
    };
    if runs.is_empty() { "-".to_owned() } else { runs.iter().map(text).collect::<Vec<_>>().join(",") }
}

type Map = Option<Vec<Option<Page>>>;

fn lines(there: &Gathered, first: usize, maps: &[Map]) -> Vec<String> {
    let pages: BTreeSet<Page> = there.all.iter().flatten().copied().collect();
    let pages: Vec<Page> = pages.into_iter().collect();
    let number = |page: Page| pages.binary_search(&page).ok();
    there
        .ones
        .iter()
        .enumerate()
        .map(|(i, one)| {
            let (d, console, blocks) = (&one.desc, &there.console[i], &there.under[i].blocks);
            let last = blocks.last().map_or(0, |&last| last + 1);
            let under = (0..last).map(|k| blocks.binary_search(&k).ok().and_then(|at| number(console.on_pages[at].0)));
            let tiles = maps[i].as_ref().map_or_else(
                || "whole".to_owned(),
                |map| runs(map.iter().map(|page| page.and_then(number))),
            );
            format!(
                "{:#x}+{:#x} d{} {}x{}x{}x{} f{} s{} l{} {:#x} {}/{} h{} {} {tiles}",
                one.address - first,
                console.bytes,
                d.Dimension.0,
                d.Width,
                d.Height,
                d.DepthOrArraySize,
                d.MipLevels,
                d.Format.0,
                d.SampleDesc.Count,
                d.Layout.0,
                d.Flags.0,
                one.size,
                one.alignment,
                one.heap,
                runs(under),
            )
        })
        .collect()
}

pub(crate) fn laid_out(there: &Gathered, range: (usize, usize)) {
    let Some(device) = crate::host::host().and_then(|host| host.device10()) else { return };
    let page = |part: Option<Part>| part.map(|part| part.page);
    let maps: Vec<Map> = asked(device, there, Buffers::Apart)
        .0
        .into_iter()
        .map(|one| one.whole.is_none().then(|| one.parts.into_iter().map(page).collect()))
        .collect();
    tracing::info!(
        "alias pool members: {} of {:#x}+{:#x}, {} (COROQ_ALIAS_POOL_DUMP)",
        there.ones.len(),
        range.0,
        range.1 - range.0,
        if there.one_heap { "one heap for every kind" } else { "a heap for each kind" }
    );
    for (n, line) in lines(there, range.0, &maps).iter().enumerate() {
        tracing::info!("alias pool member {n}: {line}");
    }
}

pub(crate) fn kept_out(offset: usize, why: &str) {
    if on() {
        tracing::info!("alias pool member at {offset:#x}: kept out, {why}");
    }
}

pub(crate) fn let_in(member: usize) {
    if on() {
        tracing::info!("alias pool member {member} let in");
    }
}

#[cfg(test)]
mod tests;
