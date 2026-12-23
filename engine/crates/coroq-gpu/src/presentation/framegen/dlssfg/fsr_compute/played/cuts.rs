// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ELSEWHERE: f32 = 40.0;
const A_LONG_GAP: Duration = Duration::from_millis(150);

struct Played {
    title: Title,
    n: u32,
}

impl Played {
    fn generates(&mut self) -> bool {
        let made = || GENERATED[Generator::Dlss.index()].load(Relaxed);
        self.n += 1;
        let before = made();
        assert!(self.title.frame(self.n, false), "picture {}", self.n);
        self.title.settled();
        made() != before
    }

    fn goes_on(&mut self) {
        until("a generated picture", || self.generates().then_some(()));
    }
}

fn plays() {
    let across = std::env::var(BREAKS_SWITCH).as_deref() == Ok("0");
    let mut played = Played { title: generating_with_a_stand_in(), n: 0 };
    played.goes_on();
    played.title.stands = ELSEWHERE;
    assert_eq!(played.generates(), across, "across a cut the title does not tell");
    played.goes_on();
    std::thread::sleep(A_LONG_GAP);
    assert_eq!(played.generates(), across, "across a long gap");
    played.goes_on();
    played.title.ends();
}

#[test]
fn nothing_is_generated_across_a_cut_or_a_long_gap() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let ended_well = ["1", "0"].map(|on| {
        let more = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (BREAKS_SWITCH, on)];
        in_a_process_of_its_own(module_path!(), "nothing_is_generated_across_a_cut_or_a_long_gap", "0", &more).1
    });
    assert_eq!(ended_well, [true; 2]);
}
