// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{Debug, Write as _};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const MOST: u32 = 600;

static WARNED: AtomicU32 = AtomicU32::new(0);

pub(super) struct Said {
    level: Level,
    lines: AtomicU32,
}

#[derive(Default)]
struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl Said {
    pub(super) fn aloud() {
        let level = match std::env::var("COROQ_TEST_CITY_LOG").as_deref() {
            Ok("debug") => Level::DEBUG,
            Ok("info") => Level::INFO,
            _ => Level::WARN,
        };
        tracing::subscriber::set_global_default(Said { level, lines: AtomicU32::new(0) }).expect("the only listener");
    }

    pub(super) fn warnings() -> u32 {
        WARNED.load(Relaxed)
    }
}

impl Subscriber for Said {
    fn enabled(&self, of: &Metadata<'_>) -> bool {
        *of.level() <= self.level
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::from_level(self.level))
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let level = *event.metadata().level();
        if level <= Level::WARN {
            WARNED.fetch_add(1, Relaxed);
        }
        if self.lines.fetch_add(1, Relaxed) < MOST {
            let mut line = Line::default();
            event.record(&mut line);
            println!("said: {level}{}", line.0);
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
