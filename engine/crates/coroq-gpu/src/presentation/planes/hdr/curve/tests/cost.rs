// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const ROUNDS: usize = 12;
const WARM: usize = 2;

fn instructions(entry: windows::core::PCSTR) -> u32 {
    let source = [with_fetch(HDR_HLSL).as_str(), CURVE_HLSL].concat();
    let code = crate::host::compile(&source, entry, s!("ps_5_1")).expect("a shader");
    let at = code.windows(4).position(|name| name == b"STAT").expect("its figures");
    code[at + 8..].first_chunk().map(|&count| u32::from_le_bytes(count)).expect("its figures")
}

#[test]
#[ignore = "a measure: the passes in 4K on the software card, alone on the PC"]
fn what_a_curve_costs_in_4k() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "what_a_curve_costs_in_4k", true);
    }
    println!("instructions: {} as drawn, {} with a curve", instructions(s!("compose")), instructions(s!("compose_curved")));
    let mut drawing = Drawing::new([3840, 2160]);
    let arms = [
        ("as drawn", None),
        ("a dim screen", Curve::of(Look::Original, 400.0, Some(270.0))),
        ("soft", Curve::of(Look::Soft, 1000.0, None)),
        ("contrast", Curve::of(Look::Contrast, 1000.0, None)),
    ];
    for interface in [None, Some(WHITE)] {
        let mut times = arms.map(|_| Vec::new());
        for round in 0..ROUNDS {
            for ((_, curve), times) in arms.iter().zip(&mut times) {
                let began = Instant::now();
                drawing.draw(*curve, interface);
                times.extend((round >= WARM).then(|| began.elapsed().as_secs_f64() * 1e3));
            }
        }
        for ((name, _), times) in arms.iter().zip(&mut times) {
            times.sort_by(f64::total_cmp);
            println!("interface {}: {name}: {:.1} ms (least {:.1})", interface.is_some(), times[times.len() / 2], times[0]);
        }
    }
}
