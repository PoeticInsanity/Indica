// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::time::Duration;

const SWITCH: &str = "COROQ_MIP_KEPT_RECENT_S";
pub(super) const USUAL: Duration = Duration::from_secs(10);
const MOST_S: u64 = 60;

pub(super) fn time() -> Duration {
    static TIME: OnceLock<Duration> = OnceLock::new();
    *TIME.get_or_init(|| {
        let time = asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            seconds = time.as_secs(),
            "mip store: how long a texture the title let go stays whatever the limit on the kept ones, while the card has \
             room ({SWITCH}: 1 to {MOST_S}, {} unless set)",
            USUAL.as_secs()
        );
        time
    })
}

fn asked(value: Option<&str>) -> Duration {
    let seconds = value.and_then(|v| v.trim().parse().ok()).filter(|s| (1..=MOST_S).contains(s));
    seconds.map_or(USUAL, Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_seconds_unless_a_time_from_one_to_sixty_is_asked_for() {
        let s = Duration::from_secs;
        let given = [None, Some(""), Some("0"), Some("61"), Some("-4"), Some("short")].map(asked);
        assert_eq!(given, [USUAL; 6]);
        assert_eq!([Some("1"), Some(" 4 "), Some("60")].map(asked), [s(1), s(4), s(60)]);
    }
}
