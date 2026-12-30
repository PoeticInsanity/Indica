// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::cpu_as;
use crate::platform::thread_policy::cores_by_speed;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_FEW_CORES_LISTS";
const MOST: usize = 0;
const ANY: usize = 1;
const UNDER: &str = "COROQ_LISTS_UNDER_GIB";
const LEAST_GIB: u64 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Choice {
    lists: bool,
    cores: Option<usize>,
    under: u64,
}

impl Choice {
    fn of(asked: Option<&str>, by_speed: Option<&[usize]>, under: Option<&str>) -> Choice {
        let cores = by_speed.map(counted);
        let under = under.and_then(|under| under.trim().parse().ok()).unwrap_or(LEAST_GIB);
        let lists = match asked.and_then(|asked| asked.trim().parse().ok()).unwrap_or(MOST) {
            ANY => true,
            most => cores.is_some_and(|cores| cores <= most),
        };
        Choice { lists, cores, under }
    }

    fn line(self, direct: bool) -> String {
        let form = if direct { "given to them directly" } else { "read through lists" };
        let cores = self.cores.map_or_else(|| "an unknown number of".to_owned(), |cores| cores.to_string());
        format!(
            "shader form: the views of the title's programs are {form}; this PC counts as {cores} cores, two slower \
             ones for one; under {} GiB of memory they go through lists ({UNDER}, {LEAST_GIB} unless said; {SWITCH}: up \
             to how many cores they do so whatever the memory, {MOST} unless said, {ANY} on any PC; \
             COROQ_PROMOTE_BINDINGS goes before both)",
            self.under
        )
    }
}

fn counted(by_speed: &[usize]) -> usize {
    by_speed.first().map_or(0, |fast| fast + by_speed[1..].iter().sum::<usize>() / 2)
}

static CHOSEN: OnceLock<Choice> = OnceLock::new();

pub fn choose() {
    let by_speed = cpu_as::by_speed().or_else(cores_by_speed);
    let asked = |name| std::env::var(name).ok();
    let choice = Choice::of(asked(SWITCH).as_deref(), by_speed.as_deref(), asked(UNDER).as_deref());
    coroq_shader::emit::set_host_lists(choice.lists);
    coroq_shader::emit::set_lists_under_gib(choice.under);
    coroq_shader::emit::ask_before_the_bindings(crate::pipeline::settle_the_generation);
    let _ = CHOSEN.set(choice);
}

pub fn report() {
    if let Some(choice) = CHOSEN.get() {
        tracing::info!("{}", choice.line(coroq_shader::emit::promote_bindings_for_this_pc(true)));
    }
}

pub fn this_pc() -> Option<String> {
    let cores: Vec<String> = cores_by_speed()?.iter().map(usize::to_string).collect();
    Some(format!("{} {}", coroq_shader::emit::system_ram_gib()?, cores.join("+")))
}
