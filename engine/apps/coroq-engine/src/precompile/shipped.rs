// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

use coroq_hle::modules::graphics::d3d12x::offline::{Again, Counts, Scope};

pub(crate) fn scope_line(scope: Scope, left: usize, total: usize) -> String {
    format!("precompile scope {} {} {total}", scope.word(), left.min(total))
}

pub(crate) fn count_lines(
    left: usize,
    level: Option<(Scope, usize)>,
    waiting: Option<usize>,
    manifest: Option<Counts>,
    renewed: Option<Again>,
) -> String {
    let mut lines = vec![format!("precompile-check {left}")];
    lines.extend(level.map(|(scope, total)| scope_line(scope, left, total)));
    lines.extend(waiting.map(|waiting| format!("precompile-waiting {waiting}")));
    lines.extend(manifest.map(|m| format!("precompile-manifest {} {} {}", m.total, m.buildable, m.waiting)));
    lines.extend(renewed.map(|r| format!("precompile-renewed {} {} {}", r.left, r.work_ms, r.longest_ms)));
    lines.join("\n")
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("{name}=\"");
    let (at, _) = tag.match_indices(&pattern).find(|&(at, _)| tag[..at].ends_with(|c: char| c.is_ascii_whitespace()))?;
    let value = &tag[at + pattern.len()..];
    value.find('"').map(|end| &value[..end])
}

pub(crate) fn title_executable(config: &str) -> Option<&str> {
    let mut rest = config;
    while let Some(at) = rest.find("<Executable") {
        let tag = &rest[at..];
        let end = tag.find('>')?;
        if tag["<Executable".len()..].starts_with(|c: char| c.is_ascii_whitespace())
            && let Some(name) = attribute(&tag[..end], "Name").filter(|n| !n.is_empty())
        {
            return Some(name);
        }
        rest = &tag[end..];
    }
    None
}

pub(crate) fn refusal<B: PartialEq + Default + fmt::Display>(
    console: &str,
    made_on: &str,
    made_for: &B,
    installed: Result<B, String>,
) -> Option<String> {
    if made_on != console {
        return Some(format!("it lists the pipelines of {made_on}, not {console}"));
    }
    if *made_for == B::default() {
        return Some("the title build it was made from is not known".to_owned());
    }
    match installed {
        Err(why) => Some(format!("the installed title's build is not known: {why}")),
        Ok(installed) if installed != *made_for => {
            Some(format!("made from the title build {made_for}, the installed one is {installed}"))
        }
        Ok(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNT: &str = include_str!("../../../../../launcher/src/launcher/testdata/case-prep-count.txt");

    #[test]
    fn a_count_says_what_can_be_made_now_and_what_waits_for_the_game() {
        let manifest = Counts { total: 104_400, buildable: 104_345, waiting: 55 };
        assert_eq!(COUNT.replace('\r', "").trim_end(), count_lines(10, Some((Scope::Essential, 9_509)), Some(54), Some(manifest), None));
        assert_eq!(count_lines(0, None, None, None, None), "precompile-check 0");
        let again = Again { left: 60, work_ms: 412_000, longest_ms: 21_500 };
        assert_eq!(count_lines(64, None, None, None, Some(again)), "precompile-check 64\nprecompile-renewed 60 412000 21500");
        assert_eq!(scope_line(Scope::Needed, 3, 9), "precompile scope needed 3 9");
        assert_eq!(scope_line(Scope::Essential, 12, 9), "precompile scope essential 9 9");
    }
}
