// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use super::run;
use crate::overlay::limiter;

const EVERY: Duration = Duration::from_millis(500);

static STARTED: OnceLock<()> = OnceLock::new();

pub(super) fn start(dir: PathBuf) {
    STARTED.get_or_init(|| {
        if let Err(e) = std::thread::Builder::new().name("coroq-bench-pipelines".into()).spawn(move || watch(&dir)) {
            tracing::warn!(error = %e, "benchmark pipelines: no thread, no pipelines.jsonl");
        }
    });
}

fn watch(dir: &Path) {
    let events = dir.join("scenario.jsonl");
    let out = dir.join("pipelines.jsonl");
    let (mut offset, mut partial) = (0u64, String::new());
    let passes = super::plan(dir).0;
    let mut zone = 0usize;
    line(&out, "start", "", 0, zone, None);
    loop {
        std::thread::sleep(EVERY);
        for text in super::new_lines(&events, &mut offset, &mut partial) {
            let Some(e) = run::event(&text) else { continue };
            if e.kind == "pass" {
                zone = e.name.parse::<usize>().ok().and_then(|n| passes.get(n.wrapping_sub(1))).map_or(0, |p| p.zone);
            }
            let sample = super::super::panel::system::latest();
            line(&out, &e.kind, &e.name, e.ns, zone, sample.as_deref());
            if (e.kind == "finish" && e.name == "session") || e.kind == "error" {
                tracing::info!("benchmark pipelines: pipelines.jsonl written to the session's end");
                return;
            }
        }
    }
}

fn line(
    out: &Path,
    kind: &str,
    name: &str,
    ns: i64,
    zone: usize,
    sample: Option<&super::super::panel::system::Sample>,
) {
    let fields = crate::pipeline::bench_fields();
    let mut text = format!(
        "{{\"event\":\"{}\",\"name\":\"{}\",\"ns\":{ns},\"zone\":{zone},{}",
        clean(kind),
        clean(name),
        fields
    );
    if let Some(([rw, rh, ow, oh], moved)) = crate::presentation::upscale::dlss::last_sizes() {
        text.push_str(&format!(",\"render\":[{rw},{rh}],\"output\":[{ow},{oh}],\"render_moved\":{moved}"));
    }
    if let Some([pictures, rested]) = crate::diag::rested_frames::paced() {
        text.push_str(&format!(",\"paced\":[{pictures},{rested}]"));
    }
    if let Some(limit) = limiter::benchmark(sample.and_then(|s| s.limit)) {
        text.push_str(&format!(",\"limiter_index\":{}", limit.index()));
    }
    if let Some(s) = sample {
        use super::super::panel::system::Upscaler;
        let console = if s.console == crate::device::console::Console::SeriesS {
            "series-s"
        } else {
            "series-x"
        };
        text.push_str(&format!(",\"console_active\":\"{console}\""));
        if let Some([w, h]) = s.output {
            text.push_str(&format!(",\"game_output\":[{w},{h}]"));
        }
        if let Some(up) = s.upscaling.running() {
            let name = match up {
                Upscaler::Dlss => "dlss",
                Upscaler::Fsr => "fsr",
                Upscaler::Xess => "xess",
            };
            text.push_str(&format!(",\"active_upscaler\":\"{name}\""));
            if let Some(([w, h, _, _], _)) = s.render {
                text.push_str(&format!(",\"internal\":[{w},{h}]"));
            }
        } else if s.scene {
            text.push_str(",\"active_upscaler\":\"off\"");
        }
        if let Some((generator, n)) = s.generating {
            text.push_str(&format!(
                ",\"generator\":\"{}\",\"multiplier\":{}",
                generator.word(),
                n + 1
            ));
        }
        if let Some((used, total)) = s.ram {
            text.push_str(&format!(
                ",\"ram_used_mb\":{},\"ram_total_mb\":{}",
                used >> 20,
                total >> 20
            ));
        }
        if s.vram_capacity > 0 {
            text.push_str(&format!(",\"card_total_mb\":{}", s.vram_capacity >> 20));
        }
    }
    text.push_str("}\n");
    let written = OpenOptions::new().create(true).append(true).open(out).and_then(|mut f| f.write_all(text.as_bytes()));
    if let Err(e) = written {
        tracing::warn!(error = %e, "benchmark pipelines: a line of pipelines.jsonl not written");
    }
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect()
}
