// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::sync::OnceLock;

use super::bitcode::Module;
use super::by_hash::Feed;

pub const RT_OPAQUE: [u64; 3] = [0x7188_3e40_620a_567a, 0x6338_1c32_50b2_87fa, 0xff6f_df23_ce0b_9048];
pub const RT_OPAQUE_TEMPORAL_RESOLVE: u64 = RT_OPAQUE[0];
pub const RT_OPAQUE_SPATIAL_FILTER_STD: u64 = RT_OPAQUE[1];
pub const RT_OPAQUE_SPATIAL_FILTER: u64 = RT_OPAQUE[2];

pub const RAW_FOR_EVERY_POINT: &str = "sharp";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RrRtBlend {
    Off,
    Strip(f32),
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RrStrip {
    Temporal(f32),
    Spatial,
}

impl RrStrip {
    pub fn engaged(self, blend: RrRtBlend, rr_denoising: bool, full_res: bool) -> bool {
        rr_denoising
            && match self {
                Self::Temporal(_) => blend != RrRtBlend::Off,
                Self::Spatial => blend == RrRtBlend::Raw || (blend != RrRtBlend::Off && full_res),
            }
    }
}

pub fn parse_rr_rt_blend(value: Option<&str>) -> RrRtBlend {
    let Some(raw) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return RrRtBlend::Off;
    };
    if ["off", "stock", RAW_FOR_EVERY_POINT].iter().any(|word| raw.eq_ignore_ascii_case(word)) {
        return RrRtBlend::Off;
    }
    if raw.eq_ignore_ascii_case("strip") || raw.eq_ignore_ascii_case("auto") {
        return RrRtBlend::Strip(0.0);
    }
    if raw.eq_ignore_ascii_case("raw") || raw.eq_ignore_ascii_case("bypass") {
        return RrRtBlend::Raw;
    }
    match raw.parse::<f32>() {
        Ok(c) if c.is_finite() && c >= 0.999 => RrRtBlend::Off,
        Ok(c) if c.is_finite() && c <= 0.0 => RrRtBlend::Raw,
        Ok(c) if c.is_finite() => RrRtBlend::Strip(c.min(0.99)),
        _ => RrRtBlend::Off,
    }
}

pub fn rr_rt_blend() -> RrRtBlend {
    static BLEND: OnceLock<RrRtBlend> = OnceLock::new();
    *BLEND.get_or_init(|| parse_rr_rt_blend(std::env::var("COROQ_RR_RT_BLEND").ok().as_deref()))
}

pub fn rr_strip(h: u64, blend: RrRtBlend) -> Option<RrStrip> {
    let cap = match blend {
        RrRtBlend::Off => return None,
        RrRtBlend::Strip(cap) => cap,
        RrRtBlend::Raw => 0.0,
    };
    match h {
        RT_OPAQUE_TEMPORAL_RESOLVE => Some(RrStrip::Temporal(cap)),
        RT_OPAQUE_SPATIAL_FILTER_STD | RT_OPAQUE_SPATIAL_FILTER => Some(RrStrip::Spatial),
        _ => None,
    }
}

thread_local! {
    static SCOPE: Cell<Option<RrRtBlend>> = const { Cell::new(None) };
}

struct Restore(Option<RrRtBlend>);

impl Drop for Restore {
    fn drop(&mut self) {
        SCOPE.set(self.0);
    }
}

pub fn with_rr_strip<R>(blend: RrRtBlend, f: impl FnOnce() -> R) -> R {
    let _restore = Restore(SCOPE.replace(Some(blend)));
    f()
}

fn scoped(h: u64) -> Option<RrStrip> {
    SCOPE.get().and_then(|blend| rr_strip(h, blend))
}

pub(super) fn apply(m: &mut Module) -> usize {
    match scoped(super::by_hash::current_hash()) {
        Some(RrStrip::Spatial) => m.bypass_rt_spatial_filter(),
        Some(RrStrip::Temporal(cap)) => m.cap_rt_temporal_resolve(cap),
        None => 0,
    }
}

const TEMPORAL_TAG: u64 = 0x5252_5f42_4c45_4e44;
const SPATIAL_TAG: u64 = 0x5252_5f53_5041_5449;

pub(super) fn feed(h: u64, f: &mut Feed) -> bool {
    feed_strip(scoped(h), f)
}

fn feed_strip(strip: Option<RrStrip>, f: &mut Feed) -> bool {
    match strip {
        Some(RrStrip::Temporal(cap)) => {
            f.u64(TEMPORAL_TAG);
            f.u32(cap.to_bits());
            true
        }
        Some(RrStrip::Spatial) => {
            f.u64(SPATIAL_TAG);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RT_OPAQUE, RT_OPAQUE_SPATIAL_FILTER, RT_OPAQUE_SPATIAL_FILTER_STD, RT_OPAQUE_TEMPORAL_RESOLVE, RrRtBlend, RrStrip, SCOPE,
        parse_rr_rt_blend, rr_strip, scoped, with_rr_strip,
    };

    #[test]
    fn not_set_keeps_the_title_programs_and_strip_asks_for_the_cap() {
        for unset in [None, Some(""), Some("  ")] {
            assert_eq!(parse_rr_rt_blend(unset), RrRtBlend::Off, "{unset:?}");
        }
        for word in [Some("on"), Some("nan"), Some("inf")] {
            assert_eq!(parse_rr_rt_blend(word), RrRtBlend::Off, "{word:?}");
        }
        for strip in ["strip", " AUTO "] {
            assert_eq!(parse_rr_rt_blend(Some(strip)), RrRtBlend::Strip(0.0), "{strip}");
        }
        for off in ["off", "STOCK", "1", "0.999", "4", "sharp", " Sharp "] {
            assert_eq!(parse_rr_rt_blend(Some(off)), RrRtBlend::Off, "{off}");
        }
        assert_eq!(parse_rr_rt_blend(Some(" Strip ")), RrRtBlend::Strip(0.0));
        for raw in ["raw", "Bypass", "0", "-1"] {
            assert_eq!(parse_rr_rt_blend(Some(raw)), RrRtBlend::Raw, "{raw}");
        }
        assert_eq!(parse_rr_rt_blend(Some(" 0.5 ")), RrRtBlend::Strip(0.5));
        assert_eq!(parse_rr_rt_blend(Some("0.995")), RrRtBlend::Strip(0.99));
    }

    #[test]
    fn the_siblings_follow_ray_reconstruction_and_the_reflections_resolution() {
        assert_eq!(RT_OPAQUE, [0x7188_3e40_620a_567a, 0x6338_1c32_50b2_87fa, 0xff6f_df23_ce0b_9048]);
        let temporal = |blend| rr_strip(RT_OPAQUE_TEMPORAL_RESOLVE, blend);
        for h in RT_OPAQUE {
            assert_eq!(rr_strip(h, RrRtBlend::Off), None, "{h:016x}");
        }
        assert_eq!(temporal(RrRtBlend::Strip(0.0)), Some(RrStrip::Temporal(0.0)));
        assert_eq!(temporal(RrRtBlend::Strip(0.5)), Some(RrStrip::Temporal(0.5)));
        assert_eq!(temporal(RrRtBlend::Raw), Some(RrStrip::Temporal(0.0)));
        for blend in [RrRtBlend::Strip(0.0), RrRtBlend::Strip(0.5), RrRtBlend::Raw] {
            assert_eq!(rr_strip(RT_OPAQUE_SPATIAL_FILTER, blend), Some(RrStrip::Spatial));
            assert_eq!(rr_strip(RT_OPAQUE_SPATIAL_FILTER_STD, blend), Some(RrStrip::Spatial));
            assert_eq!(rr_strip(0x002e_93a6_cc2a_a355, blend), None);
        }
        let engaged = |blend, rr, full| {
            (RrStrip::Temporal(0.0).engaged(blend, rr, full), RrStrip::Spatial.engaged(blend, rr, full))
        };
        for (blend, rr, full, want) in [
            (RrRtBlend::Off, false, false, (false, false)),
            (RrRtBlend::Off, true, false, (false, false)),
            (RrRtBlend::Off, true, true, (false, false)),
            (RrRtBlend::Strip(0.0), false, false, (false, false)),
            (RrRtBlend::Strip(0.0), false, true, (false, false)),
            (RrRtBlend::Strip(0.0), true, false, (true, false)),
            (RrRtBlend::Strip(0.0), true, true, (true, true)),
            (RrRtBlend::Strip(0.5), false, true, (false, false)),
            (RrRtBlend::Strip(0.5), true, false, (true, false)),
            (RrRtBlend::Strip(0.5), true, true, (true, true)),
            (RrRtBlend::Raw, false, false, (false, false)),
            (RrRtBlend::Raw, false, true, (false, false)),
            (RrRtBlend::Raw, true, false, (true, true)),
            (RrRtBlend::Raw, true, true, (true, true)),
        ] {
            assert_eq!(engaged(blend, rr, full), want, "{blend:?} denoising {rr} full resolution {full}");
        }
    }

    #[test]
    fn the_scope_names_the_siblings_inside_only_and_is_restored_on_unwind() {
        assert_eq!(SCOPE.get(), None);
        for h in RT_OPAQUE {
            assert_eq!(scoped(h), None, "{h:016x} outside");
        }
        with_rr_strip(RrRtBlend::Strip(0.5), || {
            assert_eq!(scoped(RT_OPAQUE_TEMPORAL_RESOLVE), Some(RrStrip::Temporal(0.5)));
            with_rr_strip(RrRtBlend::Off, || assert_eq!(scoped(RT_OPAQUE_TEMPORAL_RESOLVE), None));
            assert_eq!(scoped(RT_OPAQUE_SPATIAL_FILTER), Some(RrStrip::Spatial));
        });
        let unwound = std::panic::catch_unwind(|| {
            with_rr_strip(RrRtBlend::Raw, || {
                assert_eq!(SCOPE.get(), Some(RrRtBlend::Raw));
                panic!("unwinding through the scope");
            })
        });
        assert!(unwound.is_err());
        assert_eq!(SCOPE.get(), None);
    }
}
