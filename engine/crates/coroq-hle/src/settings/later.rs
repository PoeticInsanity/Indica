// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{
    editor,
    graphics_live::{Flat, OBJECTS},
    profile,
    profile_text::{self, Lines, Profile},
    write_lock,
};
use serde_json::{Map, Value};
use std::io;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const AGAIN: Duration = Duration::from_secs(1);

pub(super) type Choices = Flat<Option<Value>>;

struct Waiting {
    graphics: Choices,
    start: Option<Map<String, Value>>,
    panel: Lines,
    writer: bool,
}

impl Waiting {
    fn nothing(&self) -> bool {
        self.graphics.is_empty() && self.panel.is_empty()
    }
}

static WAITING: Mutex<Waiting> =
    Mutex::new(Waiting { graphics: Choices::new(), start: None, panel: Lines::new(), writer: false });

fn waiting() -> MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn graphics_over(fields: &mut Map<String, Value>) -> io::Result<Choices> {
    let choices = waiting().graphics.clone();
    for (path, value) in &choices {
        let (block, key) = match path.split_once('.').filter(|(name, _)| OBJECTS.contains(name)) {
            Some((name, key)) => (editor::block(fields, name)?, key),
            None => (&mut *fields, path.as_str()),
        };
        match value {
            Some(value) => block.insert(key.to_owned(), value.clone()),
            None => block.remove(key),
        };
    }
    Ok(choices)
}

fn chosen(before: &Flat<Value>, after: &Flat<Value>) -> Choices {
    let given = after.iter().filter(|&(key, value)| before.get(key) != Some(value)).map(|(key, value)| (key.clone(), Some(value.clone())));
    let gone = before.keys().filter(|key| !after.contains_key(*key)).map(|key| (key.clone(), None));
    given.chain(gone).collect()
}

pub(super) fn keep_graphics(before: &Flat<Value>, after: &Flat<Value>, start: Option<Map<String, Value>>) {
    let choices = chosen(before, after);
    keep(|waiting| {
        waiting.graphics.extend(choices);
        waiting.start = start.or(waiting.start.take());
    });
}

pub(super) fn graphics_written(choices: &Choices) {
    let mut waiting = waiting();
    waiting.graphics.retain(|key, value| choices.get(key) != Some(value));
    waiting.start = None;
}

pub(super) fn panel_over(text: String) -> (String, Lines) {
    let lines = waiting().panel.clone();
    if lines.is_empty() { (text, lines) } else { (profile_text::with_lines(&text, &lines), lines) }
}

pub(super) fn keep_panel(before: &Profile, after: &Profile) {
    let lines = profile_text::lines_between(before, after);
    keep(|waiting| waiting.panel.extend(lines));
}

pub(super) fn panel_written(lines: &Lines) {
    waiting().panel.retain(|place, line| lines.get(place) != Some(line));
}

fn keep(add: impl FnOnce(&mut Waiting)) {
    let mut waiting = waiting();
    let first = waiting.nothing();
    add(&mut waiting);
    if waiting.nothing() {
        return;
    }
    if first {
        tracing::info!(
            "settings: another program is writing the settings: the choices made meanwhile are in force, and written once it is done \
             (COROQ_SETTINGS_LATER)"
        );
    }
    if waiting.writer {
        return;
    }
    match std::thread::Builder::new().name("coroq-settings-later".into()).spawn(write_when_free) {
        Ok(_) => waiting.writer = true,
        Err(e) => tracing::warn!("settings: the choices made meanwhile wait for the next one or the end of the game ({e})"),
    }
}

fn write_when_free() {
    let mut said = false;
    loop {
        {
            let mut waiting = waiting();
            if waiting.nothing() {
                waiting.writer = false;
                return;
            }
        }
        let Some(held) = write_lock::hold_within(write_lock::WAIT, editor::path()) else { continue };
        let written = write();
        drop(held);
        match written {
            Ok(lines) => tracing::info!("settings: {lines} lines chosen while another program wrote the settings are written"),
            Err(e) => {
                if !std::mem::replace(&mut said, true) {
                    tracing::warn!("settings: the choices made while another program wrote the settings are not written yet: {e}");
                }
                std::thread::sleep(AGAIN);
            }
        }
    }
}

fn write() -> io::Result<usize> {
    let (graphics, start, panel) = {
        let waiting = waiting();
        (waiting.graphics.len(), waiting.start.clone(), waiting.panel.len())
    };
    let first = if graphics != 0 { editor::write_waiting(start) } else { Ok(()) };
    let second = if panel != 0 { profile::write_waiting() } else { Ok(()) };
    first.and(second).map(|()| graphics + panel)
}

pub(super) fn at_end(wait: Duration) {
    if waiting().nothing() {
        return;
    }
    let _held = write_lock::hold(wait, editor::path());
    if let Err(e) = write() {
        tracing::warn!("settings: the choices made while another program wrote the settings are lost: {e}");
    }
}

#[cfg(test)]
pub(super) fn settled(most: Duration) -> bool {
    let until = std::time::Instant::now() + most;
    while !waiting().nothing() {
        if std::time::Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}
