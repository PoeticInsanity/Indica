// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use super::pressure::on_unless_off;
use crate::diag::turns::Turns;

const ON_BY_DEFAULT: bool = true;
const LEAST_KEPT: f32 = 0.95;

static TURNS: Turns = Turns::of("COROQ_DLSS_NR_LIGHTS");

pub(super) fn kept(presented: u64) -> f32 {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_DLSS_NR_LIGHTS").ok().as_deref());
        tracing::info!(
            on,
            "DLSS 5 neural rendering: {} (COROQ_DLSS_NR_LIGHTS: {} by default)",
            if on {
                "a light its model turned grey gets the brightness of the game's picture back"
            } else {
                "its model's answer is shown as it is, the lights it turned grey with it"
            },
            if ON_BY_DEFAULT { "on" } else { "off" }
        );
        on
    });
    if on && TURNS.on_at(presented as u32) { LEAST_KEPT } else { 0.0 }
}

fn asked(value: Option<&str>) -> bool {
    value.filter(|v| !v.trim().is_empty()).map_or(ON_BY_DEFAULT, |v| on_unless_off(Some(v)))
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R10G10B10A2_UNORM;

    use super::super::blacks::HALF_KEPT_AT;
    use super::super::{Constants, MAX_RATIO, OUTPUT_REST, PROXY_FORMAT, PROXY_REST, Pass, transition};
    use super::*;
    use crate::presentation::upscale::rr::bench::Bench;

    const SIDE: u32 = 256;
    const WHITE: f32 = 200.0;

    struct Played {
        proxy: Vec<[u8; 4]>,
        shown: Vec<[u8; 4]>,
    }

    fn at(x: usize, y: usize) -> usize {
        y * SIDE as usize + x
    }

    fn grey(level: u32) -> [u8; 4] {
        [level as u8, level as u8, level as u8, 255]
    }

    fn linear(level: f32) -> f32 {
        if level <= 0.04045 { level / 12.92 } else { ((level + 0.055) / 1.055).powf(2.4) }
    }

    fn coded(light: f32) -> f32 {
        if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
    }

    fn pq(nits: f32) -> f32 {
        let y = (nits / 10000.0).powf(0.159_301_76);
        ((0.835_937_5 + 18.851_563 * y) / (1.0 + 18.6875 * y)).powf(78.84375)
    }

    fn ten_bits(nits: f32) -> [u8; 4] {
        coded_as((pq(nits) * 1023.0).round() as u32)
    }

    fn coded_as(code: u32) -> [u8; 4] {
        (code | code << 10 | code << 20 | 3 << 30).to_le_bytes()
    }

    fn code_of(texel: [u8; 4]) -> u32 {
        u32::from_le_bytes(texel) >> 10 & 1023
    }

    fn nits(texel: [u8; 4]) -> f32 {
        let code = (code_of(texel) as f32 / 1023.0).powf(1.0 / 78.84375);
        10000.0 * ((code - 0.835_937_5).max(0.0) / (18.851_563 - 18.6875 * code)).powf(1.0 / 0.159_301_76)
    }

    fn play(
        [lights, blacks]: [f32; 2],
        hdr: bool,
        picture: impl Fn(u32, u32) -> [u8; 4],
        answer: impl Fn(u32, u32) -> [u8; 4],
    ) -> Played {
        let size = [SIDE; 2];
        let format = if hdr { DXGI_FORMAT_R10G10B10A2_UNORM } else { PROXY_FORMAT };
        let mut bench = Bench::new();
        let pass = Pass::new(&bench.device).expect("the pass");
        let source = bench.picture(format, size, picture);
        let proxy = bench.picture(PROXY_FORMAT, size, |_, _| [0u8; 4]);
        let model = bench.picture(PROXY_FORMAT, size, answer);
        let shown = bench.picture(format, size, |_, _| [0u8; 4]);
        let constants = Constants {
            mode: 0,
            hdr: u32::from(hdr),
            src_srgb: 0,
            same_size: 1,
            src: size,
            work: size,
            white: WHITE,
            max_ratio: MAX_RATIO,
            strength: 1.0,
            lights,
            blacks,
        };
        let written = |target: &ID3D12Resource, format, slot, read, constants: &Constants| unsafe {
            bench.list.ResourceBarrier(&[transition(target, PROXY_REST, OUTPUT_REST)]);
            pass.dispatch(&bench.list, slot, read, (target, format), constants, size);
            bench.list.ResourceBarrier(&[transition(target, OUTPUT_REST, PROXY_REST)]);
        };
        written(&proxy, PROXY_FORMAT, 0, [Some((&source, format)), None, None], &constants);
        let read = [Some((&source, format)), Some((&proxy, PROXY_FORMAT)), Some((&model, PROXY_FORMAT))];
        written(&shown, format, 4, read, &Constants { mode: 1, ..constants });
        let mut pictures = bench.read(&[&proxy, &shown]).into_iter();
        Played { proxy: pictures.next().expect("the proxy"), shown: pictures.next().expect("the picture") }
    }

    fn every_pair(lights: f32) -> Played {
        play([lights, 0.0], false, |x, _| grey(x), |_, y| grey(y))
    }

    #[test]
    fn on_unless_switched_off() {
        assert!([None, Some(""), Some("1"), Some("on")].into_iter().all(asked));
        assert!([Some("0"), Some("off")].into_iter().all(|v| !asked(v)));
    }

    #[test]
    fn the_model_is_given_white_lights_and_its_answer_is_shown_as_it_is() {
        let played = every_pair(0.0);
        for (x, y) in (0..256).flat_map(|y| (0..256).map(move |x| (x, y))) {
            assert_eq!(played.proxy[at(x, y)], grey(x as u32), "given to the model for {x}");
            let shown = played.shown[at(x, y)];
            assert!(shown[0].abs_diff(y as u8) <= 1, "source {x}, answer {y}: {shown:?}");
        }
    }

    #[test]
    fn a_light_turned_grey_gets_its_brightness_back_with_no_edge_and_the_rest_keeps_the_answer() {
        let (before, after) = (every_pair(0.0).shown, every_pair(LEAST_KEPT).shown);
        for (x, y) in (0..256).flat_map(|y| (0..256).map(move |x| (x, y))) {
            let (was, now) = (before[at(x, y)], after[at(x, y)]);
            assert!(now[0] >= was[0], "never darker: source {x}, answer {y}: {was:?} then {now:?}");
            if x <= 153 || y >= x {
                assert_eq!(now, was, "source {x}, answer {y}");
            }
            if x >= 230 {
                let share = linear(f32::from(now[0]) / 255.0) / linear(x as f32 / 255.0);
                assert!(share >= 0.94, "source {x}, answer {y}: {share}");
            }
            if x > 0 {
                let beside = after[at(x - 1, y)][0];
                assert!(now[0].abs_diff(beside) <= 6, "source {x}, answer {y}: {now:?} beside {beside}");
            }
        }
        assert_eq!((before[at(255, 160)], after[at(255, 160)]), (grey(160), grey(249)));
    }

    #[test]
    fn a_coloured_light_turned_dull_gets_its_colour_back() {
        let signs = [[255, 176, 48], [255, 40, 200], [40, 60, 255], [30, 255, 90], [255, 30, 20], [240, 240, 110]];
        let of = |x: u32| signs[x as usize % signs.len()];
        let dull = |sign: [u8; 3]| {
            let light = sign.map(|c| linear(f32::from(c) / 255.0));
            let grey = 0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2];
            let [r, g, b] = light.map(|c| (coded(0.35 * c + 0.15 * grey) * 255.0).round() as u8);
            [r, g, b, 255]
        };
        let given = |x: u32, _| [of(x)[0], of(x)[1], of(x)[2], 255];
        let shown = play([LEAST_KEPT, 0.0], false, given, |x, _| dull(of(x))).shown;
        for (x, sign) in signs.into_iter().enumerate() {
            let now = shown[at(x, 0)];
            assert!(now.iter().zip(sign).all(|(now, was)| now.abs_diff(was) <= 14), "{sign:?} became {now:?}");
        }
    }

    #[test]
    fn a_light_past_white_comes_back_whole_in_hdr() {
        let picture = |x: u32, _| ten_bits([1000.0, 400.0, 20.0, 2.0][(x / 64) as usize]);
        let [before, after] = [0.0, LEAST_KEPT].map(|lights| play([lights, 0.0], true, picture, |_, _| grey(90)));
        let given = |x: usize| before.proxy[at(x, 0)][1];
        assert!(given(0) >= 250 && given(64) >= 240, "a light past white is given as white: {} {}", given(0), given(64));
        let shown = |played: &Played, x: usize| nits(played.shown[at(x, 0)]);
        assert!(shown(&before, 0) < 250.0, "the answer alone dims it: {}", shown(&before, 0));
        assert!(shown(&after, 0) > 920.0 && shown(&after, 64) > 365.0, "{} {}", shown(&after, 0), shown(&after, 64));
        for x in [128, 192] {
            assert_eq!(before.shown[at(x, 0)], after.shown[at(x, 0)], "the rest keeps the answer");
        }
    }

    #[test]
    fn a_step_of_the_answer_s_eight_bits_neither_lifts_a_black_nor_puts_it_out_in_hdr() {
        const DARKER: usize = 0;
        const THE_SAME: usize = 1;
        const LIGHTER: usize = 2;
        const HALVED: usize = 3;
        const DIM: usize = 23;
        let picture = |x: u32, _| coded_as(2 * x);
        let given = play([LEAST_KEPT, 0.0], true, picture, |_, _| grey(0)).proxy;
        let answer = |x: u32, y: u32| {
            let level = u32::from(given[at(x as usize, 0)][1]);
            grey([level.saturating_sub(1), level, (level + 1).min(255), level / 2][y as usize % 4])
        };
        let [before, after] = [0.0, HALF_KEPT_AT].map(|blacks| play([LEAST_KEPT, blacks], true, picture, answer).shown);
        let shown = |played: &[[u8; 4]], x: usize, y: usize| nits(played[at(x, y)]);
        let dim = nits(coded_as(2 * DIM as u32));
        assert!((0.04..0.05).contains(&dim) && given[at(DIM, 0)][1] == 1, "{dim} nits, given as {:?}", given[at(DIM, 0)]);
        assert!(shown(&before, 0, LIGHTER) > 0.05, "whole, a step lifts a black: {} nits", shown(&before, 0, LIGHTER));
        assert_eq!(shown(&before, DIM, DARKER), 0.0, "whole, a step puts {dim} nits out");
        assert_eq!(shown(&after, 0, LIGHTER), 0.0, "a black stays black");
        assert!(shown(&after, DIM, DARKER) > 0.8 * dim, "{dim} nits became {}", shown(&after, DIM, DARKER));
        for x in 0..SIDE as usize {
            for (step, most) in [(DARKER, 5), (THE_SAME, 1), (LIGHTER, 5)] {
                let now = code_of(after[at(x, step)]);
                assert!(now.abs_diff(2 * x as u32) <= most, "source {}, step {step}: {now}", 2 * x);
            }
            let was = nits(coded_as(2 * x as u32));
            if was >= 20.0 {
                let kept = (was - shown(&after, x, HALVED)) / (was - shown(&before, x, HALVED));
                assert!(kept > 0.95, "{was} nits, halved by the model: {kept} of its change is kept");
            }
        }
    }
}
