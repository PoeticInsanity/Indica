// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write as _;

use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::fmt::{FormatFields as _, MakeWriter as _};
use tracing_subscriber::layer::{Context, Layer};

use super::line::plain;
use super::writer::AsyncMakeWriter;

struct Here;

impl Drop for Here {
    fn drop(&mut self) {}
}

thread_local! {
    static HERE: Here = const { Here };
}

pub(super) struct Late(pub(super) AsyncMakeWriter);

impl<S: Subscriber> Layer<S> for Late {
    fn event_enabled(&self, event: &Event<'_>, _: Context<'_, S>) -> bool {
        let here = HERE.try_with(|_| ()).is_ok();
        if !here {
            let mut text = String::new();
            let _ = DefaultFields::new().format_fields(Writer::new(&mut text), event);
            let line = plain(*event.metadata().level(), &text) + "\n";
            let _ = self.0.make_writer_for(event.metadata()).write_all(line.as_bytes());
        }
        here
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    const CHILD: &str = "COROQ_TEST_LATE_LINES";

    struct Says(&'static str);

    impl Drop for Says {
        fn drop(&mut self) {
            tracing::info!(n = 3, "said at the end of {}", self.0);
            tracing::warn!("warned at the end of {}", self.0);
        }
    }

    thread_local! {
        static SAYS: Cell<Option<Says>> = const { Cell::new(None) };
    }

    fn a_thread(end_of: &'static str, ends: fn()) {
        let ran = std::thread::spawn(move || {
            SAYS.set(Some(Says(end_of)));
            tracing::info!("before the end of {end_of}");
            ends();
        });
        ran.join().unwrap();
    }

    #[test]
    fn a_line_said_once_the_threads_own_memory_is_gone_is_written() {
        if std::env::var_os(CHILD).is_some() {
            crate::logging::init_session().unwrap();
            a_thread("a thread", || ());
            a_thread("the process", || {
                crate::logging::shutdown();
                std::process::exit(0)
            });
            unreachable!("the process went on");
        }
        let dir = std::env::temp_dir().join(format!("coroq-late-lines-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "logging::late::tests::a_line_said_once_the_threads_own_memory_is_gone_is_written"])
            .env(CHILD, "1")
            .env("COROQ_LOG_DIR", &dir)
            .env("COROQ_LOG", "info")
            .output()
            .unwrap();
        let log = std::fs::read_to_string(dir.join("engine.log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(output.status.success(), "{}\n{log}", String::from_utf8_lossy(&output.stderr));
        for end_of in ["a thread", "the process"] {
            assert!(log.contains(&format!("Z  info   said at the end of {end_of} n=3\n")), "{log}");
            assert!(log.contains(&format!("Z  warn   warned at the end of {end_of}\n")), "{log}");
        }
    }
}
