// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use coroq_hle::diag::views_met;
use coroq_hle::memory::pager;
use coroq_hle::modules::storage::dstorage::watch::{self as storage, Flow as Reads};
use coroq_hle::textures::mips;

use super::title_has;
use super::trees::read_into;

#[cfg(test)]
mod fake;
mod flow;
mod gates;
mod said;
mod stops;

use flow::Flow;
use gates::{Memory, Title};
use said::{list, or_unread};
use stops::{LOOK, Seen, Stops, Threads, reads_standing};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_POPULATION_WATCH";
const LOOKS: u32 = 10;

const GATES: usize = 0x310_A850;
const GATES_BYTES: [u8; 31] = [
    0x48, 0x83, 0xEC, 0x28, 0xB9, 0x14, 0x00, 0x00, 0x00, 0xBA, 0x14, 0x00, 0x00, 0x00, 0x41, 0xB0, 0x01, 0x41, 0xB1, 0x01,
    0xE8, 0xC7, 0x1F, 0x7A, 0xFD, 0x84, 0xC0, 0x74, 0x62, 0x80, 0x3D,
];
const KINDS: usize = 0xA5_56D0;
const KINDS_BYTES: [u8; 24] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x35, 0xC1, 0x98, 0x83, 0x08, 0xE8, 0x40, 0x4B, 0x6A, 0x02, 0x31, 0xC9, 0x3D, 0x89,
    0x13, 0x00, 0x00, 0x72,
];
const PLACES: usize = 0x8A_C850;
const PLACES_BYTES: [u8; 20] = [
    0x45, 0x84, 0xC0, 0x0F, 0x84, 0x9C, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x05, 0xB0, 0x66, 0x07, 0x0A, 0x44, 0x8B, 0x50, 0x38,
];
const SHARES: usize = 0x1D_83E0;
const SHARES_BYTES: [u8; 32] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xE8, 0x45, 0x00, 0x00, 0x00, 0x89, 0xC6, 0xE8, 0x2E, 0x00, 0x00, 0x00, 0x89, 0xC7,
    0xE8, 0x07, 0x04, 0xF5, 0xFF, 0x01, 0xF8, 0x89, 0xF1, 0xC4, 0xE1, 0xFA,
];

struct Own;

impl Memory for Own {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        read_into(at, into)
    }
}

fn requested(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

fn ms(time: Duration) -> String {
    format!("{:.1}", time.as_secs_f64() * 1e3)
}

fn reads_said(flows: &[Reads]) -> String {
    flows
        .iter()
        .map(|r| {
            let kind = format!("{}x{}", r.class, r.capacity);
            format!(
                " reads{kind}={}/{}/{} sent{kind}={}/{}/{}/{}",
                r.waiting,
                r.running,
                ms(r.oldest),
                r.batches,
                r.reads,
                ms(r.apart),
                ms(r.longest_apart)
            )
        })
        .collect()
}

fn settings(title: &Title<'_, Own>, flow: &Flow<'_, Own>) -> String {
    let shares = title.shares();
    let mb = |bytes: u32| f64::from(bytes) / f64::from(1 << 20);
    format!(
        "setting_mb={} share={} taken_mb={} mips_budgets_mb={} job_most={}",
        or_unread(shares.map(|s| mb(s.of_setting))),
        or_unread(shares.map(|s| s.share)),
        or_unread(shares.map(|s| mb(s.taken))),
        or_unread(title.mips_budgets().map(|budgets| list(budgets.map(|bytes| (bytes >> 20).to_string())))),
        or_unread(flow.job_most().map(|most| list(most.map(|count| count.to_string())))),
    )
}

fn say_stop(seen: Seen, flow: &Flow<'_, Own>, threads: &mut Threads) {
    let said = match seen {
        Seen::Nothing => return,
        Seen::Stopped { stop, met, before } => format!("number={stop} met={met} before={before}"),
        Seen::Over { stop, looks } => format!("number={stop} over_ms={}", ms(LOOK * looks)),
    };
    tracing::info!("population stop: {said} {flow}{}", reads_standing(&storage::now()));
    threads.say();
}

fn watch(base: usize) {
    let (title, flow) = (Title { memory: &Own, base }, Flow { memory: &Own, base });
    let (mut told, mut before) = (String::new(), mips::changes());
    let (mut stops, mut threads) = (Stops::default(), Threads::default());
    loop {
        for _ in 0..LOOKS {
            std::thread::sleep(LOOK);
            say_stop(stops.look(views_met::total()), &flow, &mut threads);
        }
        let now = settings(&title, &flow);
        if now != told {
            tracing::info!("population settings: {now}");
            told = now;
        }
        let changes = mips::changes();
        let [kept, read] = [0, 1].map(|k| changes[k].wrapping_sub(before[k]));
        before = changes;
        tracing::info!(
            "population watch: {title} {flow} mip_changes={kept}/{read} warm_mb={}{}",
            pager::warm_bytes() >> 20,
            reads_said(&storage::since_last())
        );
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        return;
    }
    let known: [(usize, &[u8]); 4] =
        [(GATES, &GATES_BYTES), (KINDS, &KINDS_BYTES), (PLACES, &PLACES_BYTES), (SHARES, &SHARES_BYTES)];
    let same = match blake3_hex.eq_ignore_ascii_case(IMAGE) {
        true => unsafe { title_has(base, &known) },
        false => Err("no addresses for this build of the title".to_owned()),
    };
    if let Err(why) = same {
        tracing::warn!("population watch: {why}: nothing is read ({SWITCH})");
        return;
    }
    storage::start();
    match std::thread::Builder::new().name("coroq-population".into()).spawn(move || watch(base)) {
        Ok(_) => tracing::info!("population watch: one line a second, the title's memory is only read ({SWITCH}=1)"),
        Err(e) => tracing::warn!("population watch: no thread to read the title's memory: {e}"),
    }
}

#[cfg(test)]
mod tests;
