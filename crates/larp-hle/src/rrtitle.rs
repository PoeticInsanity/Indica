// Raw Reflections title hooks and per-frame Hooks route.
// Adapted from LMB v0.8.0 (larp-more-better) crates/larp-hle/src/rrtitle.rs
// (GPL-3.0-or-later; LMB credits Beer for raw reflection RR), with Indica
// defaults: requested raw boots default to Hooks mode so a refused raw frame
// can fall back to Stock safely.

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering::{Relaxed, Release}};

const REFL_FRAME: usize = 0x0876_E1A0;
const REFL_FRAME_PUBLISHED: usize = 0x0876_E1F0;
const REFL_HISTORY_VALID: usize = 0x0876_E1D0;
const REFL_CUT: usize = 0x06B4_E038;
const SR_UPSCALE: usize = 0x06B4_DF58;
const SR_SPATIAL: usize = 0x06B4_E030;
const SR_DENOISE: usize = 0x06B4_DF28;
const GI_TIER: usize = 0x06B4_DEF4;
const QUALITY_ROW_0: usize = 0x06B4_D760;
const QUALITY_ROW_STRIDE: usize = 0x100;
const ROW_GRID: usize = 0x20;
const TRACE_INPUT: i32 = 0x0AB4_B8BC;
const TRACE_ONE: i32 = 0x05FC_6ED8;
const STUB_ROOM: usize = 48;
const FRAME_MASK_GETTER: usize = 0x0520_53D0;
const FRAME_HOOK_TARGET: usize = 0x0202_E660;
const PROBE_FRAMES: u32 = 400;
const SPARSE_EVERY: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleMode {
    Off,
    Beer,
    Hooks,
    Full,
}

impl TitleMode {
    fn name(self) -> &'static str {
        match self {
            TitleMode::Off => "off",
            TitleMode::Beer => "beer",
            TitleMode::Hooks => "hooks",
            TitleMode::Full => "full",
        }
    }
}

pub(crate) fn parse_title_mode(value: Option<&str>) -> TitleMode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off") => TitleMode::Off,
        Some("beer") => TitleMode::Beer,
        Some("hooks") => TitleMode::Hooks,
        Some("full") => TitleMode::Full,
        Some(other) => {
            tracing::warn!("LARP_RR_RAW_TITLE={other}: expected hooks, beer or full; leaving off");
            TitleMode::Off
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeMode {
    Off,
    Dense,
    Sparse,
}

pub(crate) fn parse_probe_mode(value: Option<&str>) -> ProbeMode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("" | "0" | "off") => ProbeMode::Off,
        Some("1" | "dense") => ProbeMode::Dense,
        Some("sparse") => ProbeMode::Sparse,
        Some(other) => {
            tracing::warn!("LARP_RR_RAW_PROBE={other}: expected 1 or sparse; leaving off");
            ProbeMode::Off
        }
    }
}

/// The reflection probe asked for at boot by `LARP_RR_RAW_PROBE`.
pub fn probe_mode() -> ProbeMode {
    static MODE: OnceLock<ProbeMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            return ProbeMode::Off;
        }
        parse_probe_mode(std::env::var("LARP_RR_RAW_PROBE").ok().as_deref())
    })
}

/// The raw reflection title mode asked for at boot by `LARP_RR_RAW_TITLE`.
pub fn title_mode() -> TitleMode {
    static MODE: OnceLock<TitleMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            return TitleMode::Off;
        }
        parse_title_mode(std::env::var("LARP_RR_RAW_TITLE").ok().as_deref())
    })
}

pub(crate) fn boot_mode(
    title: TitleMode,
    requested: bool,
    backend: Result<(), &'static str>,
) -> Result<TitleMode, &'static str> {
    match (requested, backend) {
        (false, _) => Err("rr_raw_unset"),
        (true, Err(reason)) => Err(reason),
        (true, Ok(())) if title == TitleMode::Off => Err("title_off"),
        (true, Ok(())) => Ok(asked_mode(title)),
    }
}

pub(crate) fn startup_backend() -> Result<(), &'static str> {
    use larp_gpu::dlss;
    // The title must be answered by the FidelityFX route, DLSS must be the
    // selected upscaler with the RR runtime present, and the RR switch must
    // be on; otherwise raw boot refuses and the title stays Stock.
    backend_for(|| dlss::rr_at_start() && dlss::answers(), larp_gpu::rr::asked)
}

pub(crate) fn backend_for(
    rr_there: impl FnOnce() -> bool,
    rr_asked: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if !rr_there() {
        Err("rr_not_there")
    } else if !rr_asked() {
        Err("rr_not_asked")
    } else {
        Ok(())
    }
}

fn asked_mode(title: TitleMode) -> TitleMode {
    if title == TitleMode::Off { TitleMode::Hooks } else { title }
}

fn gpu_mode(mode: TitleMode) -> larp_gpu::rrraw::TitleMode {
    match mode {
        TitleMode::Beer => larp_gpu::rrraw::TitleMode::Beer,
        TitleMode::Full => larp_gpu::rrraw::TitleMode::Full,
        TitleMode::Off | TitleMode::Hooks => larp_gpu::rrraw::TitleMode::Hooks,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Check,
    Write(&'static [u8]),
    FrameHook,
    TraceStub,
    CutStub,
    SpatialStub,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Site {
    pub(crate) name: &'static str,
    pub(crate) beer_site: u8,
    pub(crate) rva: usize,
    pub(crate) expect: &'static [u8],
    pub(crate) place: Place,
}

const HALF_GRID: &[u8] = &[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0];
const FULL_GRID: &[u8] = &[0; 12];

pub(crate) const BEER_SITES: [Site; 7] = [
    Site {
        name: "upscale_store",
        beer_site: 1,
        rva: 0x015E_B674,
        expect: &[0x0f, 0x97, 0x05, 0xdd, 0x28, 0x56, 0x05],
        place: Place::Write(&[0xc6, 0x05, 0xdd, 0x28, 0x56, 0x05, 0x00]),
    },
    Site {
        name: "spatial_store",
        beer_site: 2,
        rva: 0x01EE_D726,
        expect: &[0x8b, 0x8d, 0x38, 0x01, 0x00, 0x00],
        place: Place::Write(&[0x31, 0xc9, 0x0f, 0x1f, 0x40, 0x00]),
    },
    Site {
        name: "cut_each_frame",
        beer_site: 3,
        rva: 0x0022_AF09,
        expect: &[0x0f, 0x84, 0x03, 0x01, 0x00, 0x00],
        place: Place::Write(&[0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00]),
    },
    Site { name: "grid_low", beer_site: 4, rva: 0x06B4_D780, expect: HALF_GRID, place: Place::Write(FULL_GRID) },
    Site { name: "grid_medium", beer_site: 5, rva: 0x06B4_D880, expect: HALF_GRID, place: Place::Write(FULL_GRID) },
    Site { name: "grid_high", beer_site: 6, rva: 0x06B4_D980, expect: HALF_GRID, place: Place::Write(FULL_GRID) },
    Site {
        name: "no_screen_space",
        beer_site: 7,
        rva: 0x0359_2879,
        expect: &[0x0f, 0x93, 0xc0],
        place: Place::Write(&[0xb0, 0x00, 0x90]),
    },
];

pub(crate) const ROUTE_SITES: [Site; 7] = [
    Site {
        name: "route_pick",
        beer_site: 0,
        rva: 0x007E_93FB,
        expect: &[0x75, 0x09, 0x83, 0x3d, 0x68, 0xf0, 0x3a, 0x07, 0x00, 0x74, 0x28, 0xe8, 0x35, 0xbd, 0x88, 0xff, 0x8a, 0x0d, 0x5b, 0xf0, 0x3a, 0x07, 0x80, 0xe1, 0x40, 0x80, 0xf9, 0x01, 0xb9, 0x07, 0x00, 0x00, 0x00, 0x83, 0xd9, 0x00, 0x84, 0xc0, 0xb8, 0x06, 0x00, 0x00, 0x00, 0x0f, 0x45, 0xc1, 0x48, 0x83, 0xc4, 0x28, 0xc3, 0xe8, 0xcd, 0x3a, 0xef, 0x04, 0x89, 0x05, 0x33, 0xf0, 0x3a, 0x07, 0xeb, 0xcb],
        place: Place::Check,
    },
    Site {
        name: "route_caps_fill",
        beer_site: 0,
        rva: 0x056D_CF00,
        expect: &[0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x8d, 0x74, 0x24, 0x24, 0x48, 0x8d, 0x4c, 0x24, 0x28, 0xc7, 0x06, 0x00, 0x00, 0x00, 0x00, 0x48, 0x89, 0x31, 0xe8, 0xf3, 0x91, 0x19, 0xfb, 0x8b, 0x06, 0x48, 0x83, 0xc4, 0x30, 0x5e, 0xc3],
        place: Place::Check,
    },
    Site {
        name: "route_caps_query",
        beer_site: 0,
        rva: 0x0087_6110,
        expect: &[0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x31, 0xc9, 0xe8, 0x91, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x01, 0x00, 0x00, 0x00, 0xe8, 0x75, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x02, 0x00, 0x00, 0x00, 0xe8, 0x59, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x03, 0x00, 0x00, 0x00, 0xe8, 0x3d, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x04, 0x00, 0x00, 0x00, 0xe8, 0x21, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x05, 0x00, 0x00, 0x00, 0xe8, 0x05, 0x32, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x06, 0x00, 0x00, 0x00, 0xe8, 0xe9, 0x31, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x0d, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x00, 0x48, 0x89, 0xc1, 0x41, 0xff, 0x50, 0x08, 0xb9, 0x07, 0x00, 0x00, 0x00, 0xe8, 0xcd, 0x31, 0xf7, 0xff, 0x48, 0x85, 0xc0, 0x74, 0x15, 0x48, 0x8b, 0x08, 0x48, 0x8b, 0x16, 0x4c, 0x8b, 0x41, 0x08, 0x48, 0x89, 0xc1, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0x49, 0xff, 0xe0, 0x90, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3],
        place: Place::Check,
    },
    Site {
        name: "route_providers",
        beer_site: 0,
        rva: 0x007E_93B0,
        expect: &[0x48, 0x83, 0xec, 0x28, 0x83, 0xf9, 0x06, 0x75, 0x11, 0xe8, 0xd2, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x05, 0x7b, 0xfc, 0x3a, 0x07, 0x48, 0x83, 0xc4, 0x28, 0xc3, 0x83, 0xf9, 0x07, 0x74, 0x04, 0x31, 0xc0, 0xeb, 0xf2, 0xe8, 0xe8, 0x07, 0xef, 0x04, 0x48, 0x8d, 0x05, 0x29, 0xfa, 0x3a, 0x07, 0xeb, 0xe4],
        place: Place::Check,
    },
    Site {
        name: "route_fidelityfx_once",
        beer_site: 0,
        rva: 0x056D_9BC0,
        expect: &[0x48, 0x83, 0xec, 0x28, 0x8b, 0x0d, 0x62, 0xef, 0x72, 0x01, 0x65, 0x48, 0x8b, 0x14, 0x25, 0x58, 0x00, 0x00, 0x00, 0x8b, 0x05, 0x5f, 0xf4, 0x4b, 0x02, 0x48, 0x8b, 0x0c, 0xca, 0x3b, 0x81, 0x04, 0x00, 0x00, 0x00, 0x7e, 0x2a, 0x48, 0x8d, 0x0d, 0x4c, 0xf4, 0x4b, 0x02, 0xe8, 0xdb, 0x1c, 0xf0, 0xff, 0x83, 0x3d, 0x40, 0xf4, 0x4b, 0x02, 0xff, 0x75, 0x15, 0xe8, 0x21, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x0d, 0x32, 0xf4, 0x4b, 0x02, 0x48, 0x83, 0xc4, 0x28, 0xe9, 0x25, 0x1d, 0xf0, 0xff, 0x90, 0x48, 0x83, 0xc4, 0x28, 0xc3],
        place: Place::Check,
    },
    Site {
        name: "route_fidelityfx_made",
        beer_site: 0,
        rva: 0x056D_9C20,
        expect: &[0xc5, 0xf8, 0x28, 0x0d, 0x08, 0x9b, 0xa8, 0x00, 0xc5, 0xf8, 0x28, 0x1d, 0x10, 0x9b, 0xa8, 0x00, 0xc5, 0xf8, 0x28, 0x15, 0x18, 0x9b, 0xa8, 0x00, 0x31, 0xc0, 0xc5, 0xf8, 0x57, 0xc0, 0x48, 0x8d, 0x0d, 0x0b, 0x6f, 0xc2, 0x00, 0xc7, 0x05, 0xc1, 0xf1, 0x4b, 0x02, 0x07, 0x00, 0x00, 0x00, 0x48, 0x89, 0x05, 0xce, 0xf1, 0x4b, 0x02, 0xc5, 0xfc, 0x11, 0x05, 0xde, 0xf1, 0x4b, 0x02, 0xc5, 0xfc, 0x11, 0x05, 0xfa, 0xf1, 0x4b, 0x02, 0xc5, 0xfc, 0x11, 0x05, 0x0a, 0xf2, 0x4b, 0x02, 0x48, 0x89, 0x0d, 0x93, 0xf1, 0x4b, 0x02],
        place: Place::Check,
    },
    Site {
        name: "route_fidelityfx_caps",
        beer_site: 0,
        rva: 0x05EB_E2D0,
        expect: &[0x80, 0x0a, 0x40, 0xc3],
        place: Place::Check,
    },
];

pub(crate) const FRAME_HOOK: Site = Site {
    name: "frame_hook",
    beer_site: 0,
    rva: 0x0022_AEF9,
    expect: &[0xe8, 0x62, 0x37, 0xe0, 0x01],
    place: Place::FrameHook,
};

pub(crate) const TRACE_STUB: Site = Site {
    name: "trace_stub",
    beer_site: 0,
    rva: 0x0359_2869,
    expect: &[
        0xc5, 0xfa, 0x10, 0x05, 0x4b, 0x90, 0x5b, 0x07, 0xc5, 0xf8, 0x2e, 0x05, 0x5f, 0x46, 0xa3, 0x02, 0x0f, 0x93,
        0xc0,
    ],
    place: Place::TraceStub,
};

pub(crate) const CUT_STUB: Site = Site {
    name: "cut_stub",
    beer_site: 0,
    rva: 0x0022_AF02,
    expect: &[0x80, 0x3d, 0x2f, 0x31, 0x92, 0x06, 0x00],
    place: Place::CutStub,
};

pub(crate) const SPATIAL_STUB: Site = Site {
    name: "spatial_stub",
    beer_site: 0,
    rva: 0x01EE_D73E,
    expect: &[0x89, 0x0d, 0xec, 0x08, 0xc6, 0x04],
    place: Place::SpatialStub,
};

pub(crate) const FRAME_PUBLISH: Site = Site {
    name: "frame_publish",
    beer_site: 0,
    rva: 0x0022_AF7F,
    expect: &[
        0xe8, 0x4c, 0xa4, 0xfd, 0x04, 0x8b, 0x0d, 0x16, 0x32, 0x54, 0x08, 0x41, 0xb8, 0xff, 0xff, 0x00, 0x00, 0xba,
        0x3f, 0x00, 0x00, 0x00, 0xc5, 0xf9, 0xef, 0xc0, 0xff, 0xc1, 0x84, 0xc0, 0x41, 0x0f, 0x45, 0xd0, 0x21, 0xca,
        0x80, 0x3d, 0x26, 0x32, 0x54, 0x08, 0x00, 0x89, 0x15, 0xf0, 0x31, 0x54, 0x08, 0x89, 0x15, 0x3a, 0x32,
        0x54, 0x08,
    ],
    place: Place::Check,
};

pub(crate) const FRAME_MASK: Site = Site {
    name: "frame_mask",
    beer_site: 0,
    rva: FRAME_MASK_GETTER,
    expect: &[
        0xe9, 0x0b, 0x00, 0x00, 0x00, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0xcc, 0x56, 0x48,
        0x83, 0xec, 0x20, 0x8b, 0x05, 0x41, 0x37, 0xc0, 0x01, 0x65, 0x48, 0x8b, 0x0c, 0x25, 0x58, 0x00, 0x00, 0x00,
        0x48, 0x8b, 0x04, 0xc1, 0x80, 0xb8, 0x08, 0x00, 0x00, 0x00, 0x00, 0x74, 0x5b, 0x65, 0x48, 0x8b, 0x04, 0x25,
        0x58, 0x00, 0x00, 0x00, 0x48, 0x8b, 0x08, 0x8b, 0x81, 0xd8, 0x12, 0x00, 0x00, 0xa8, 0x06, 0x75, 0x25, 0x8b,
        0x15, 0x0f, 0x37, 0xc0, 0x01, 0x65, 0x4c, 0x8b, 0x04, 0x25, 0x58, 0x00, 0x00, 0x00, 0x49, 0x8b, 0x14, 0xd0,
        0x80, 0xba, 0x08, 0x00, 0x00, 0x00, 0x00, 0x74, 0x30, 0xb9, 0x58, 0x00, 0x00, 0x00, 0xa8, 0x20, 0x74, 0x05,
        0xb9, 0x5c, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x05, 0x70, 0xb8, 0x00, 0x05, 0x48, 0x63, 0x04, 0x01, 0x48, 0x8d,
        0x0d, 0xed, 0x51, 0x45, 0x02, 0x8a, 0x04, 0x08, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3, 0xe8, 0x33, 0x65, 0x3d,
        0x00, 0xeb, 0x9e, 0x48, 0x8d, 0xb1, 0xd8, 0x12, 0x00, 0x00, 0xe8, 0x25, 0x65, 0x3d, 0x00, 0x8b, 0x06, 0xeb,
        0xc0,
    ],
    place: Place::Check,
};

fn checked(site: Site) -> Site {
    Site { place: Place::Check, ..site }
}

pub(crate) fn plan(mode: TitleMode) -> Vec<Site> {
    match mode {
        TitleMode::Off => Vec::new(),
        TitleMode::Beer => [ROUTE_SITES.as_slice(), BEER_SITES.as_slice()].concat(),
        TitleMode::Hooks | TitleMode::Full => {
            let [s1, s2, s3, s4, s5, s6, s7] = BEER_SITES;
            let hooked = [
                checked(s2),
                checked(s3),
                checked(s7),
                FRAME_PUBLISH,
                FRAME_MASK,
                s1,
                SPATIAL_STUB,
                CUT_STUB,
                FRAME_HOOK,
                TRACE_STUB,
                s4,
                s5,
                s6,
            ];
            [ROUTE_SITES.as_slice(), hooked.as_slice()].concat()
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ArmOutcome {
    pub(crate) matched: Vec<bool>,
    pub(crate) placed: Vec<bool>,
    pub(crate) ok: bool,
    pub(crate) partly_patched: bool,
    pub(crate) reason: String,
    pub(crate) code: &'static str,
}

impl ArmOutcome {
    fn refused(reason: &'static str) -> Self {
        ArmOutcome {
            matched: Vec::new(),
            placed: Vec::new(),
            ok: false,
            partly_patched: false,
            reason: reason.to_owned(),
            code: reason,
        }
    }

    pub(crate) fn report(&self, mode: TitleMode, sites: &[Site]) -> larp_gpu::rrraw::ArmReport {
        let in_place = |(s, (&m, &p)): (&Site, (&bool, &bool))| m && s.beer_site > 0 && (self.code != "not_placed" || p);
        let sites_in = sites
            .iter()
            .zip(self.matched.iter().zip(&self.placed))
            .filter(|&pair| in_place(pair))
            .fold(0, |mask, (s, _)| mask | 1 << (s.beer_site - 1));
        let guards_held = sites.iter().zip(&self.matched).all(|(s, &m)| m || s.beer_site > 0);
        larp_gpu::rrraw::ArmReport {
            sites: if guards_held { sites_in } else { 0 },
            hooks: if self.ok { self.hooks_mask(sites) } else { 0 },
            title: gpu_mode(mode),
            reason: self.code,
        }
    }

    pub(crate) fn startup_error(&self) -> Result<(), String> {
        if self.partly_patched {
            return Err(format!("LARP_RR_RAW_TITLE left the title partly patched: {}", self.reason));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn sites_mask(&self, sites: &[Site]) -> u8 {
        sites
            .iter()
            .zip(&self.matched)
            .filter(|(s, m)| **m && s.beer_site > 0)
            .fold(0, |mask, (s, _)| mask | 1 << (s.beer_site - 1))
    }

    pub(crate) fn hooks_mask(&self, sites: &[Site]) -> u8 {
        self.placed_mask(sites, Place::FrameHook, Place::TraceStub)
    }

    pub(crate) fn stubs_mask(&self, sites: &[Site]) -> u8 {
        self.placed_mask(sites, Place::CutStub, Place::SpatialStub)
    }

    fn placed_mask(&self, sites: &[Site], first: Place, second: Place) -> u8 {
        sites.iter().zip(&self.placed).fold(0, |mask, (s, &placed)| match placed {
            true if s.place == first => mask | 1,
            true if s.place == second => mask | 2,
            _ => mask,
        })
    }
}

fn bits(mask: u8, n: u8) -> String {
    (0..n).map(|i| if mask & 1 << i != 0 { '1' } else { '0' }).collect()
}

/// Title bytes at the checked address with the loader's static-TLS load
/// rewrites undone, so hook sites are compared with the original image bytes.
fn title_code_before_tls(at: usize, live: &[u8]) -> Vec<u8> {
    larp_loader::title_code_before_tls(at, live)
}

pub(crate) unsafe fn arm_sites(
    sites: &[Site],
    addr: impl Fn(usize) -> usize,
    before_tls: impl Fn(usize, &[u8]) -> Vec<u8>,
    mut place: impl FnMut(&Site, usize) -> Result<(), String>,
    mut undo: impl FnMut(&Site, usize, &[u8]) -> Result<(), String>,
) -> ArmOutcome {
    let matched: Vec<bool> = sites
        .iter()
        .map(|s| {
            let at = addr(s.rva);
            let live = unsafe { std::slice::from_raw_parts(at as *const u8, s.expect.len()) };
            live == s.expect || (s.place == Place::Check && before_tls(at, live) == s.expect)
        })
        .collect();
    let mut placed = vec![false; sites.len()];
    if let Some(i) = matched.iter().position(|m| !m) {
        let reason = format!("{}_bytes_differ", sites[i].name);
        return ArmOutcome { matched, placed, ok: false, partly_patched: false, reason, code: "bytes_differ" };
    }
    let mut saved: Vec<Vec<u8>> = Vec::with_capacity(sites.len());
    for (i, s) in sites.iter().enumerate() {
        let at = addr(s.rva);
        if let Err(e) = place(s, at) {
            let mut put_back = 0;
            for j in (0..i).rev() {
                if undo(&sites[j], addr(sites[j].rva), &saved[j]).is_ok() {
                    placed[j] = false;
                    put_back += 1;
                }
            }
            let reason = format!("{}_not_placed({e})_put_back_{put_back}_of_{i}", s.name);
            let partly_patched = put_back < i;
            return ArmOutcome { matched, placed, ok: false, partly_patched, reason, code: "not_placed" };
        }
        saved.push(unsafe { std::slice::from_raw_parts(at as *const u8, s.expect.len()) }.to_vec());
        placed[i] = true;
    }
    ArmOutcome { matched, placed, ok: true, partly_patched: false, reason: "armed".to_owned(), code: "ok" }
}

pub(crate) fn refusal(base: usize, settings_hooked: bool, reset_hooked: bool) -> Option<&'static str> {
    if base == 0 {
        Some("no_image_base")
    } else if !settings_hooked {
        Some("settings_hook_missing")
    } else if !reset_hooked {
        Some("reset_hook_missing")
    } else {
        None
    }
}

pub(crate) unsafe fn arm_title(
    base: usize,
    settings_hooked: bool,
    reset_hooked: bool,
    sites: &[Site],
    addr: impl Fn(usize) -> usize,
    before_tls: impl Fn(usize, &[u8]) -> Vec<u8>,
    place: impl FnMut(&Site, usize) -> Result<(), String>,
    undo: impl FnMut(&Site, usize, &[u8]) -> Result<(), String>,
) -> ArmOutcome {
    match refusal(base, settings_hooked, reset_hooked) {
        Some(reason) => ArmOutcome::refused(reason),
        None => unsafe { arm_sites(sites, addr, before_tls, place, undo) },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProbeClock {
    start_frame: u32,
    started: bool,
    every: u32,
    calls: u32,
    lines: u32,
    left: Option<u32>,
}

impl ProbeClock {
    pub(crate) const fn new(start_frame: u32) -> Self {
        ProbeClock { start_frame, started: false, every: 1, calls: 0, lines: 0, left: Some(PROBE_FRAMES) }
    }

    pub(crate) const fn sparse(start_frame: u32) -> Self {
        ProbeClock { start_frame, started: false, every: SPARSE_EVERY, calls: 0, lines: 0, left: None }
    }

    pub(crate) fn for_mode(mode: ProbeMode, start_frame: u32) -> Option<Self> {
        match mode {
            ProbeMode::Off => None,
            ProbeMode::Dense => Some(Self::new(start_frame)),
            ProbeMode::Sparse => Some(Self::sparse(start_frame)),
        }
    }

    pub(crate) fn tick(&mut self, frame: u32) -> Option<u32> {
        if self.done() {
            return None;
        }
        if !self.started {
            if frame == self.start_frame {
                return None;
            }
            self.started = true;
        }
        let due = self.calls % self.every == 0;
        self.calls = self.calls.wrapping_add(1);
        if !due {
            return None;
        }
        self.lines = self.lines.wrapping_add(1);
        if let Some(left) = self.left.as_mut() {
            *left -= 1;
        }
        Some(self.lines)
    }

    pub(crate) fn done(&self) -> bool {
        self.left == Some(0)
    }
}

pub(crate) fn probe_with<'a>(
    probing: &AtomicBool,
    lock: impl FnOnce() -> MutexGuard<'a, Option<ProbeClock>>,
    sample: impl FnOnce() -> ProbeRow,
) -> Option<(u32, ProbeRow)> {
    if !probing.load(Relaxed) {
        return None;
    }
    let mut guard = lock();
    let Some(clock) = guard.as_mut() else {
        probing.store(false, Relaxed);
        return None;
    };
    let row = sample();
    let n = clock.tick(row.frame);
    if clock.done() {
        probing.store(false, Relaxed);
    }
    n.map(|n| (n, row))
}

pub(crate) fn trace_stub(base: usize, input_rva: i32, one_rva: i32, flag: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0xb9];
    code.extend((base as u64).to_le_bytes());
    code.extend([0xc5, 0xfa, 0x10, 0x81]);
    code.extend(input_rva.to_le_bytes());
    code.extend([0xc5, 0xf8, 0x2e, 0x81]);
    code.extend(one_rva.to_le_bytes());
    code.extend([0x0f, 0x93, 0xc0, 0x48, 0xb9]);
    code.extend((flag as u64).to_le_bytes());
    code.extend([0x8a, 0x09, 0xf6, 0xd1, 0x20, 0xc8, 0xc3]);
    code
}

pub(crate) fn cut_stub(cut: usize, asked: usize) -> Vec<u8> {
    let mut code = vec![0x50, 0x48, 0xb8];
    code.extend((asked as u64).to_le_bytes());
    code.extend([0x80, 0x38, 0x00, 0x75, 0x0f, 0x48, 0xb8]);
    code.extend((cut as u64).to_le_bytes());
    code.extend([0x80, 0x38, 0x00, 0x58, 0xc3, 0x58, 0x48, 0x85, 0xe4, 0xc3]);
    code
}

pub(crate) fn relay(to: usize) -> Vec<u8> {
    let mut code = vec![0xff, 0x25, 0x00, 0x00, 0x00, 0x00];
    code.extend((to as u64).to_le_bytes());
    code
}

pub(crate) struct FrameState {
    asked: AtomicU8,
    screen_space_off: AtomicU8,
    predicting: AtomicBool,
    predicted: AtomicU32,
    hook_frames: AtomicU32,
    raw_tokens: AtomicU32,
    token_frame: AtomicU32,
    title_upscale: AtomicU32,
    frame_misses: AtomicU32,
    full_true: AtomicU32,
    epoch: AtomicU64,
}

impl FrameState {
    pub(crate) const fn new() -> Self {
        FrameState {
            asked: AtomicU8::new(0),
            screen_space_off: AtomicU8::new(0),
            predicting: AtomicBool::new(false),
            predicted: AtomicU32::new(0),
            hook_frames: AtomicU32::new(0),
            raw_tokens: AtomicU32::new(0),
            token_frame: AtomicU32::new(0),
            title_upscale: AtomicU32::new(0),
            frame_misses: AtomicU32::new(0),
            full_true: AtomicU32::new(0),
            epoch: AtomicU64::new(0),
        }
    }

    fn check_prediction(&self, published: u32) {
        if !self.predicting.swap(true, Relaxed) {
            return;
        }
        let predicted = self.predicted.load(Relaxed);
        if published != predicted {
            let n = self.frame_misses.fetch_add(1, Relaxed) + 1;
            if n <= 8 {
                tracing::info!("LARP_RR_RAW_FRAME miss n={n} predicted={predicted:#x} published={published:#x}");
            }
        }
    }
}

static ARMED_MODE: AtomicU8 = AtomicU8::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static FRAME: FrameState = FrameState::new();
static MASK_SOURCE: AtomicUsize = AtomicUsize::new(0);
static SPATIAL_PAGE: AtomicUsize = AtomicUsize::new(0);
static CODE_PAGES: AtomicU32 = AtomicU32::new(0);
static PROBE: Mutex<Option<ProbeClock>> = Mutex::new(None);
static PROBING: AtomicBool = AtomicBool::new(false);
static PICKED: AtomicU32 = AtomicU32::new(0);
static PICK_SAID: AtomicBool = AtomicBool::new(false);

const FIDELITYFX_PICK: u32 = 7;

const MODES: [TitleMode; 4] = [TitleMode::Off, TitleMode::Beer, TitleMode::Hooks, TitleMode::Full];

fn armed_mode() -> TitleMode {
    MODES[usize::from(ARMED_MODE.load(Relaxed)) % MODES.len()]
}

/// Whether the title's reflection state was put into a raw mode at boot.
pub fn armed() -> bool {
    armed_mode() != TitleMode::Off
}

/// Notes the title's upscaler pick as it was answered; on an armed boot every probe row carries it, and
/// the first pick other than FidelityFX is logged and disarms the host's raw chain for the rest of the boot.
pub fn route_picked(answered: u32) -> bool {
    route_picked_with(answered, hand_to_host);
    armed_mode() != TitleMode::Beer || answered == FIDELITYFX_PICK
}

pub(crate) fn route_picked_with(answered: u32, report: impl FnOnce(larp_gpu::rrraw::ArmReport)) {
    if !armed() {
        return;
    }
    PICKED.store(answered, Relaxed);
    if answered != FIDELITYFX_PICK && !PICK_SAID.swap(true, Relaxed) {
        let mode = armed_mode();
        tracing::warn!("{}", route_line(mode, answered));
        report(ArmOutcome::refused("route_not_fidelityfx").report(mode, &[]));
    }
}

pub(crate) fn route_line(mode: TitleMode, answered: u32) -> String {
    format!("LARP_RR_RAW_ROUTE mode={} pick={answered} reason=not_fidelityfx", mode.name())
}

pub(crate) fn asked() -> bool {
    asked_in(armed_mode(), FRAME.asked.load(Relaxed) != 0)
}

pub(crate) fn asked_in(mode: TitleMode, frame_asked: bool) -> bool {
    mode == TitleMode::Beer || frame_asked
}

pub(crate) fn token_for(mode: TitleMode, armed: bool) -> bool {
    armed && matches!(mode, TitleMode::Beer | TitleMode::Hooks)
}

pub(crate) fn next_frame(published: u32, wide: bool) -> u32 {
    published.wrapping_add(1) & if wide { 0xffff } else { 0x3f }
}

fn title_wide_mask() -> bool {
    match MASK_SOURCE.load(Relaxed) {
        0 => false,
        at => {
            let getter: extern "C" fn() -> u8 = unsafe { std::mem::transmute(at) };
            getter() != 0
        }
    }
}

#[cfg(not(test))]
fn title_token(title_frame: u32) -> (bool, u64) {
    larp_gpu::rrraw::issue_token(title_frame);
    larp_gpu::rrraw::state::decision()
}

#[cfg(test)]
use tests::scripted_token as title_token;

unsafe extern "C" fn on_reflection_frame(_regs: *mut larp_loader::callhook::Regs) {
    let hooks = token_for(armed_mode(), armed());
    unsafe { frame_with(&FRAME, &crate::rtultra::SPATIAL, BASE.load(Relaxed), hooks, title_wide_mask, title_token) };
}

pub(crate) unsafe fn frame_with(
    state: &FrameState,
    cells: &crate::rtultra::SpatialCells,
    base: usize,
    hooks: bool,
    wide: impl FnOnce() -> bool,
    ask: impl FnOnce(u32) -> (bool, u64),
) {
    let published = unsafe { ((base + REFL_FRAME) as *const u32).read_volatile() };
    state.check_prediction(published);
    let frame = next_frame(published, wide());
    state.predicted.store(frame, Relaxed);
    let (answer, epoch) = ask(frame);
    state.epoch.store(epoch, Relaxed);
    let asked = answer && hooks;
    if answer && !hooks && state.full_true.fetch_add(1, Relaxed) == 0 {
        tracing::warn!("LARP_RR_RAW_FRAME full_true frame={frame:#x}: a full boot stays stood down on a raw answer");
    }
    unsafe { crate::rtultra::title_decision(cells, base, &state.asked, asked) };
    state.screen_space_off.store(u8::from(asked), Release);
    state.hook_frames.fetch_add(1, Relaxed);
    state.raw_tokens.fetch_add(u32::from(asked), Relaxed);
    state.token_frame.store(frame, Relaxed);
    if unsafe { ((base + SR_UPSCALE) as *const u8).read_volatile() } != 0 {
        state.title_upscale.fetch_add(1, Relaxed);
    }
}

fn code_page(code: &[u8]) -> Result<usize, String> {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if code.len() > 0x1000 {
        return Err(format!("code_is_{}_bytes", code.len()));
    }
    unsafe {
        let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        if page.is_null() {
            return Err("no_code_page".to_owned());
        }
        CODE_PAGES.fetch_add(1, Relaxed);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len());
        let mut was = 0;
        if VirtualProtect(page, 0x1000, PAGE_EXECUTE_READ, &mut was) == 0 {
            release_page(page as usize);
            return Err("code_page_not_executable".to_owned());
        }
        FlushInstructionCache(GetCurrentProcess(), page, code.len());
        Ok(page as usize)
    }
}

fn release_page(page: usize) {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
    if page != 0 && unsafe { VirtualFree(page as *mut _, 0, MEM_RELEASE) } != 0 {
        CODE_PAGES.fetch_sub(1, Relaxed);
    }
}

unsafe fn stub_at(s: &Site, at: usize, stub: &[u8]) -> Result<(), String> {
    if stub.len() > STUB_ROOM {
        return Err(format!("{}_is_{}_bytes", s.name, stub.len()));
    }
    unsafe { larp_loader::call_stub(at, s.expect, stub) }.map_err(|e| e.to_string())
}

fn place_site(base: usize, s: &Site, at: usize) -> Result<(), String> {
    let asked = FRAME.asked.as_ptr() as usize;
    unsafe {
        match s.place {
            Place::Check => Ok(()),
            Place::Write(new) => larp_loader::patch(at, s.expect, new).map_err(|e| e.to_string()),
            Place::FrameHook => larp_loader::callhook::redirect_call(at, base + FRAME_HOOK_TARGET, on_reflection_frame)
                .map_err(|e| e.to_string()),
            Place::TraceStub => {
                stub_at(s, at, &trace_stub(base, TRACE_INPUT, TRACE_ONE, FRAME.screen_space_off.as_ptr() as usize))
            }
            Place::CutStub => stub_at(s, at, &cut_stub(base + REFL_CUT, asked)),
            Place::SpatialStub => {
                let page = code_page(&crate::rtultra::spatial_stub(base, &crate::rtultra::SPATIAL, asked))?;
                let placed = stub_at(s, at, &relay(page));
                match placed {
                    Ok(()) => SPATIAL_PAGE.store(page, Relaxed),
                    Err(_) => release_page(page),
                }
                placed
            }
        }
    }
}

fn undo_site(s: &Site, at: usize, placed: &[u8]) -> Result<(), String> {
    if s.place == Place::Check {
        return Ok(());
    }
    unsafe { larp_loader::patch(at, placed, s.expect) }.map_err(|e| e.to_string())?;
    if s.place == Place::SpatialStub {
        release_page(SPATIAL_PAGE.swap(0, Relaxed));
    }
    Ok(())
}

const HELD: &str = "grid,upscale_off,reflection_quality_ultra";

pub(crate) fn arm_line(mode: TitleMode, sites: &[Site], outcome: &ArmOutcome) -> String {
    format!(
        "LARP_RR_RAW_TITLE mode={} ok={} sites={} hooks={} stubs={} held={} reason={}",
        mode.name(),
        u8::from(outcome.ok),
        bits(outcome.report(mode, sites).sites, 7),
        bits(outcome.hooks_mask(sites), 2),
        bits(outcome.stubs_mask(sites), 2),
        if outcome.ok { HELD } else { "none" },
        outcome.reason
    )
}

fn log_arm(mode: TitleMode, sites: &[Site], outcome: &ArmOutcome) {
    tracing::info!("{}", arm_line(mode, sites, outcome));
}

/// Puts the title in the mode `LARP_RR_RAW_TITLE` asks for, before title threads start; an error
/// means a failed placement could not be undone and the title must not be started.
pub fn arm_at_boot(base: usize, reset_hooked: bool) -> Result<(), String> {
    arm_asked(base, asked_at_boot(), reset_hooked, startup_backend, hand_to_host)
}

/// The title mode for boot: a requested raw boot (`LARP_RR_RAW=1`) without an
/// explicit `LARP_RR_RAW_TITLE` defaults to Hooks on Indica, so a refused raw
/// frame returns to Stock without losing the title's session state.
pub(crate) fn boot_title(requested: bool, env: Option<&str>) -> TitleMode {
    if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
        return TitleMode::Off;
    }
    match env.map(str::trim) {
        None | Some("") if requested => TitleMode::Hooks,
        _ => parse_title_mode(env),
    }
}

fn asked_at_boot() -> Asked {
    if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
        static NOTED: OnceLock<()> = OnceLock::new();
        let requested = larp_gpu::rrraw::requested();
        let env = std::env::var("LARP_RR_RAW_TITLE").ok();
        if (requested || env.as_deref().is_some_and(|v| !v.trim().is_empty())) && NOTED.set(()).is_ok() {
            tracing::warn!(
                policy = larp_core::feature_policy::POLICY_ID,
                "{}",
                larp_core::feature_policy::RAW_REFLECTIONS_REASON
            );
        }
        return Asked { title: TitleMode::Off, requested: false, probe: ProbeMode::Off };
    }
    let requested = larp_gpu::rrraw::requested();
    let env = std::env::var("LARP_RR_RAW_TITLE").ok();
    Asked { title: boot_title(requested, env.as_deref()), requested, probe: probe_mode() }
}

fn hand_to_host(report: larp_gpu::rrraw::ArmReport) {
    larp_gpu::rrraw::arm(report);
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub(crate) title: TitleMode,
    pub(crate) requested: bool,
    pub(crate) probe: ProbeMode,
}

pub(crate) fn arm_asked(
    base: usize,
    asked: Asked,
    reset_hooked: bool,
    backend: impl FnOnce() -> Result<(), &'static str>,
    report: impl FnOnce(larp_gpu::rrraw::ArmReport),
) -> Result<(), String> {
    let Asked { title, requested, probe } = asked;
    if base != 0 && probe != ProbeMode::Off {
        BASE.store(base, Relaxed);
        let start_frame = unsafe { ((base + REFL_FRAME) as *const u32).read_volatile() };
        if let Some(clock) = ProbeClock::for_mode(probe, start_frame) {
            *PROBE.lock().unwrap_or_else(|e| e.into_inner()) = Some(clock);
            PROBING.store(true, Relaxed);
        }
    }
    if !requested {
        refuse(title, requested, "rr_raw_unset", report);
        return Ok(());
    }
    let backend = backend();
    let boot = Boot { title, requested, backend, settings_hooked: true, reset_hooked };
    arm_for(base, boot, report)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Boot {
    pub(crate) title: TitleMode,
    pub(crate) requested: bool,
    pub(crate) backend: Result<(), &'static str>,
    pub(crate) settings_hooked: bool,
    pub(crate) reset_hooked: bool,
}

pub(crate) fn arm_for(base: usize, boot: Boot, report: impl FnOnce(larp_gpu::rrraw::ArmReport)) -> Result<(), String> {
    let mode = match boot_mode(boot.title, boot.requested, boot.backend) {
        Ok(mode) => mode,
        Err(reason) => {
            refuse(boot.title, boot.requested, reason, report);
            return Ok(());
        }
    };
    let (armed, result) = arm_mode(base, mode, boot.settings_hooked, boot.reset_hooked);
    report(armed);
    result
}

fn arm_mode(
    base: usize,
    mode: TitleMode,
    settings_hooked: bool,
    reset_hooked: bool,
) -> (larp_gpu::rrraw::ArmReport, Result<(), String>) {
    BASE.store(base, Relaxed);
    let sites = plan(mode);
    let outcome = unsafe {
        arm_title(
            base,
            settings_hooked,
            !hooked_mode(mode) || reset_hooked,
            &sites,
            |rva| base + rva,
            title_code_before_tls,
            |s, at| place_site(base, s, at),
            undo_site,
        )
    };
    if outcome.ok {
        if hooked_mode(mode) {
            MASK_SOURCE.store(base + FRAME_MASK_GETTER, Relaxed);
            unsafe { crate::rtultra::title_switches_armed(&crate::rtultra::SPATIAL, base) };
        }
        let code = MODES.iter().position(|&m| m == mode).unwrap_or(0);
        ARMED_MODE.store(code as u8, Relaxed);
    }
    log_arm(mode, &sites, &outcome);
    (outcome.report(mode, &sites), outcome.startup_error())
}

pub(crate) fn raw_asked(title: TitleMode, requested: bool) -> bool {
    requested || title != TitleMode::Off
}

fn refuse(title: TitleMode, requested: bool, reason: &'static str, report: impl FnOnce(larp_gpu::rrraw::ArmReport)) {
    if !raw_asked(title, requested) {
        return;
    }
    let mode = asked_mode(title);
    let outcome = ArmOutcome::refused(reason);
    log_arm(mode, &[], &outcome);
    if requested {
        report(outcome.report(mode, &[]));
    }
}

/// Logs why the title mode asked for by `LARP_RR_RAW_TITLE` was not tried on this boot.
pub fn refuse_at_boot(reason: &'static str) {
    refuse_asked(asked_at_boot(), reason, hand_to_host);
}

fn refuse_asked(asked: Asked, reason: &'static str, report: impl FnOnce(larp_gpu::rrraw::ArmReport)) {
    let Asked { title, requested, .. } = asked;
    refuse(title, requested, if requested { reason } else { "rr_raw_unset" }, report);
}

pub(crate) fn hooked_mode(mode: TitleMode) -> bool {
    matches!(mode, TitleMode::Hooks | TitleMode::Full)
}

pub(crate) unsafe fn on_reset(base: usize) {
    if hooked_mode(armed_mode()) {
        for s in &BEER_SITES[3..6] {
            unsafe { std::ptr::write_bytes((base + s.rva) as *mut u8, 0, FULL_GRID.len()) };
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProbeRow {
    pub(crate) frame: u32,
    pub(crate) published: u32,
    pub(crate) history_valid: u8,
    pub(crate) cut: u8,
    pub(crate) upscale: u8,
    pub(crate) spatial: i32,
    pub(crate) denoise: u8,
    pub(crate) gi_tier: i32,
    pub(crate) grid: Option<[u32; 3]>,
    pub(crate) hook_frames: u32,
    pub(crate) raw_tokens: u32,
    pub(crate) token_frame: u32,
    pub(crate) title_upscale: u32,
    pub(crate) title_spatial: u32,
    pub(crate) asked: u8,
    pub(crate) frame_misses: u32,
    pub(crate) route: u32,
    pub(crate) full_true: u32,
    pub(crate) epoch: u64,
}

pub(crate) fn grid_row(gi_tier: i32) -> Option<usize> {
    usize::try_from(gi_tier)
        .ok()
        .filter(|&t| t <= 3)
        .map(|t| QUALITY_ROW_0 + t * QUALITY_ROW_STRIDE + ROW_GRID)
}

unsafe fn probe_row(base: usize) -> ProbeRow {
    unsafe {
        let r = |rva: usize| ((base + rva) as *const u8).read_volatile();
        let d = |rva: usize| ((base + rva) as *const u32).read_volatile();
        let gi_tier = d(GI_TIER) as i32;
        ProbeRow {
            frame: d(REFL_FRAME),
            published: d(REFL_FRAME_PUBLISHED),
            history_valid: r(REFL_HISTORY_VALID),
            cut: r(REFL_CUT),
            upscale: r(SR_UPSCALE),
            spatial: d(SR_SPATIAL) as i32,
            denoise: r(SR_DENOISE),
            gi_tier,
            grid: grid_row(gi_tier).map(|g| [d(g), d(g + 4), d(g + 8)]),
            hook_frames: FRAME.hook_frames.load(Relaxed),
            raw_tokens: FRAME.raw_tokens.load(Relaxed),
            token_frame: FRAME.token_frame.load(Relaxed),
            title_upscale: FRAME.title_upscale.load(Relaxed),
            title_spatial: crate::rtultra::SPATIAL.resets.load(Relaxed),
            asked: FRAME.asked.load(Relaxed),
            frame_misses: FRAME.frame_misses.load(Relaxed),
            route: PICKED.load(Relaxed),
            full_true: FRAME.full_true.load(Relaxed),
            epoch: FRAME.epoch.load(Relaxed),
        }
    }
}

pub(crate) fn probe_line(n: u32, row: &ProbeRow) -> String {
    let grid = row.grid.map_or_else(|| "none".to_owned(), |g| format!("{},{},{}", g[0], g[1], g[2]));
    format!(
        "LARP_RR_RAW_PROBE n={n} frame={:#x} published={:#x} history_valid={} cut={} sr_upscale={} sr_spatial={} sr_denoise={} gi_tier={} grid={grid} hook_frames={} raw_tokens={} token_frame={:#x} title_upscale={} title_spatial={} asked={} frame_misses={} route={} full_true={} epoch={}",
        row.frame,
        row.published,
        row.history_valid,
        row.cut,
        row.upscale,
        row.spatial,
        row.denoise,
        row.gi_tier,
        row.hook_frames,
        row.raw_tokens,
        row.token_frame,
        row.title_upscale,
        row.title_spatial,
        row.asked,
        row.frame_misses,
        row.route,
        row.full_true,
        row.epoch
    )
}

/// Logs one probe line per title frame, from the title's per-frame callback only, for the first
/// frames after the title's reflections start.
pub fn probe() {
    let sampled = probe_with(
        &PROBING,
        || PROBE.lock().unwrap_or_else(|e| e.into_inner()),
        || unsafe { probe_row(BASE.load(Relaxed)) },
    );
    if let Some((n, row)) = sampled {
        tracing::info!("{}", probe_line(n, &row));
    }
}

/// Logs that the probe samples nothing on this boot, when the title's per-frame callback is not placed.
pub fn probe_unavailable(reason: &str) {
    if probe_mode() != ProbeMode::Off {
        tracing::info!("LARP_RR_RAW_PROBE unavailable reason={reason}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

    static TOKEN_RAW: AtomicBool = AtomicBool::new(false);
    static TOKEN_EPOCH: AtomicU64 = AtomicU64::new(0);

    pub(super) fn scripted_token(_title_frame: u32) -> (bool, u64) {
        (TOKEN_RAW.load(Relaxed), TOKEN_EPOCH.load(Relaxed))
    }

    #[test]
    fn exp4_policy_blocks_raw_title_modes() {
        if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            assert_eq!(boot_title(true, None), TitleMode::Off);
            assert_eq!(boot_title(true, Some("hooks")), TitleMode::Off);
            assert_eq!(boot_title(false, Some("hooks")), TitleMode::Off);
            assert_eq!(title_mode(), TitleMode::Off);
            assert_eq!(probe_mode(), ProbeMode::Off);
        }
    }

    #[test]
    fn indica_hooks_default_when_raw_title_mode_is_unset() {
        // The parser itself keeps the stock default off; asked_at_boot turns
        // a requested raw boot without an explicit title mode into Hooks.
        assert_eq!(parse_title_mode(None), TitleMode::Off);
        assert_eq!(parse_title_mode(Some("")), TitleMode::Off);
        assert_eq!(parse_title_mode(Some("hooks")), TitleMode::Hooks);
        assert_eq!(parse_title_mode(Some(" HOOKS ")), TitleMode::Hooks);
        assert_eq!(parse_title_mode(Some("beer")), TitleMode::Beer);
        assert_eq!(parse_title_mode(Some("off")), TitleMode::Off);
        assert_eq!(parse_title_mode(Some("invalid")), TitleMode::Off);
    }

    #[test]
    fn arm_report_requires_matching_hooks_for_the_mode() {
        let sites = plan(TitleMode::Hooks);
        assert!(sites.iter().any(|s| s.name == "frame_hook"));
        assert!(sites.iter().any(|s| s.name == "trace_stub"));
        assert_eq!(sites.iter().filter(|s| s.beer_site > 0).count(), 7);
        let outcome = ArmOutcome {
            matched: vec![true; sites.len()],
            placed: vec![true; sites.len()],
            ok: true,
            partly_patched: false,
            reason: "armed".to_owned(),
            code: "ok",
        };
        let report = outcome.report(TitleMode::Hooks, &sites);
        assert_eq!(outcome.sites_mask(&sites), larp_gpu::rrraw::ArmReport::ALL_SITES);
        assert_eq!(report.sites, larp_gpu::rrraw::ArmReport::ALL_SITES);
        assert_eq!(report.hooks, larp_gpu::rrraw::ArmReport::ALL_HOOKS);
        assert!(report.complete());

        let mut missing_hook = outcome;
        let idx = sites.iter().position(|s| s.place == Place::FrameHook).unwrap();
        missing_hook.placed[idx] = false;
        let report = missing_hook.report(TitleMode::Hooks, &sites);
        assert!(!report.complete());
        assert_eq!(report.hooks & 1, 0);
    }

    #[test]
    fn boot_mode_refuses_unset_and_non_rr_backends() {
        assert_eq!(boot_mode(TitleMode::Hooks, false, Ok(())), Err("rr_raw_unset"));
        assert_eq!(boot_mode(TitleMode::Hooks, true, Err("rr_not_available")), Err("rr_not_available"));
        assert_eq!(boot_mode(TitleMode::Hooks, true, Ok(())), Ok(TitleMode::Hooks));
        assert_eq!(boot_mode(TitleMode::Off, true, Ok(())), Err("title_off"));
        assert_eq!(boot_mode(TitleMode::Beer, true, Ok(())), Ok(TitleMode::Beer));
    }

    #[test]
    fn arm_sites_rolls_back_every_prior_site_when_one_placement_fails() {
        let sites = [
            Site { name: "a", beer_site: 1, rva: 0, expect: &[1, 2, 3, 4, 5, 6], place: Place::Write(&[9; 6]) },
            Site { name: "b", beer_site: 2, rva: 16, expect: &[1, 2, 3, 4, 5, 6], place: Place::Write(&[9; 6]) },
        ];
        let mut image = vec![0u8; 64];
        for at in [0usize, 16] {
            image[at..at + 6].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        }
        let base = image.as_mut_ptr() as usize;
        let placed = std::cell::Cell::new(0usize);
        let outcome = unsafe {
            arm_sites(
                &sites,
                |rva| base + rva,
                |_, live| live.to_vec(),
                |s, at| {
                    if s.name == "b" {
                        return Err("refused".to_owned());
                    }
                    let expect = s.expect;
                    let new = match s.place { Place::Write(new) => new, _ => unreachable!() };
                    larp_loader::patch(at, expect, new).map_err(|e| e.to_string())?;
                    placed.set(placed.get() + 1);
                    Ok(())
                },
                |s, at, saved| {
                    larp_loader::patch(at, saved, s.expect).map_err(|e| e.to_string())?;
                    placed.set(placed.get() - 1);
                    Ok(())
                },
            )
        };
        assert!(!outcome.ok);
        assert_eq!(outcome.code, "not_placed");
        assert_eq!(outcome.placed, vec![false, false]);
        assert_eq!(placed.get(), 0);
        assert_eq!(&image[0..6], &[1, 2, 3, 4, 5, 6]);
        assert_eq!(&image[16..22], &[1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn refused_raw_frame_writes_stock_decision_and_keeps_native_filtering() {
        let mut image = vec![0u8; REFL_FRAME as usize + 4];
        let base = image.as_mut_ptr() as usize;
        unsafe {
            ((base + REFL_FRAME) as *mut u32).write_volatile(0x20);
            ((base + SR_SPATIAL) as *mut i32).write_volatile(2);
            ((base + SR_UPSCALE) as *mut u8).write_volatile(0);
            crate::rtultra::title_switches_armed(&crate::rtultra::SPATIAL, base);
        }
        let state = FrameState::new();
        let expected = next_frame(0x20, false);
        // A refused raw frame: the real frame hook path gets answer=false.
        unsafe {
            frame_with(&state, &crate::rtultra::SPATIAL, base, true, || false, |frame| {
                assert_eq!(frame, expected);
                (false, 0x77)
            });
            assert_eq!(state.asked.load(Relaxed), 0);
            assert_eq!(((base + SR_SPATIAL) as *const i32).read_volatile(), 2, "native spatial filter stays intact");
            assert_eq!(state.screen_space_off.load(Relaxed), 0);
            assert_eq!(state.raw_tokens.load(Relaxed), 0);
            assert_eq!(state.hook_frames.load(Relaxed), 1);
            assert_eq!(state.epoch.load(Relaxed), 0x77);

            // A later asked raw frame takes the raw title state; the next
            // stock decision restores the title's fresh value.
            frame_with(&state, &crate::rtultra::SPATIAL, base, true, || false, |frame| {
                assert_eq!(frame, expected);
                (true, 0x78)
            });
            assert_eq!(state.asked.load(Relaxed), 1);
            assert_eq!(((base + SR_SPATIAL) as *const i32).read_volatile(), 0);
            assert_eq!(state.raw_tokens.load(Relaxed), 1);
            frame_with(&state, &crate::rtultra::SPATIAL, base, true, || false, |frame| {
                assert_eq!(frame, expected);
                (false, 0x79)
            });
            assert_eq!(state.asked.load(Relaxed), 0);
            assert_eq!(((base + SR_SPATIAL) as *const i32).read_volatile(), 2);
        }
    }

    #[test]
    fn requested_raw_boot_defaults_to_hooks_only_when_title_env_is_unset() {
        if !larp_core::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            // 0.2.0-exp.4 blocks Raw before boot title selection.
            for requested in [false, true] {
                for env in [None, Some(""), Some("  "), Some("off"), Some("0"), Some("beer"), Some("hooks"), Some("invalid")] {
                    assert_eq!(boot_title(requested, env), TitleMode::Off, "{requested} {env:?}");
                }
            }
            return;
        }
        assert_eq!(boot_title(false, None), TitleMode::Off);
        assert_eq!(boot_title(true, None), TitleMode::Hooks);
        assert_eq!(boot_title(true, Some("")), TitleMode::Hooks);
        assert_eq!(boot_title(true, Some("  ")), TitleMode::Hooks);
        assert_eq!(boot_title(true, Some("off")), TitleMode::Off);
        assert_eq!(boot_title(true, Some("0")), TitleMode::Off);
        assert_eq!(boot_title(true, Some("beer")), TitleMode::Beer);
        assert_eq!(boot_title(true, Some(" HOOKS ")), TitleMode::Hooks);
        assert_eq!(boot_title(false, Some("hooks")), TitleMode::Hooks);
        assert_eq!(boot_title(false, Some("beer")), TitleMode::Beer);
        assert_eq!(boot_title(false, Some("invalid")), TitleMode::Off);
    }

    #[test]
    fn backend_gate_requires_rr_route_and_asked_rr() {
        assert_eq!(backend_for(|| false, || true), Err("rr_not_there"));
        assert_eq!(backend_for(|| true, || false), Err("rr_not_asked"));
        assert_eq!(backend_for(|| true, || true), Ok(()));
        let mut second_called = false;
        assert_eq!(
            backend_for(|| false, || {
                second_called = true;
                true
            }),
            Err("rr_not_there")
        );
        assert!(!second_called);
    }

    #[test]
    fn unrequested_arm_places_nothing_and_reports_nothing() {
        let mut reported = 0;
        let mut asked_backend = false;
        let result = arm_asked(
            0,
            Asked { title: TitleMode::Off, requested: false, probe: ProbeMode::Off },
            true,
            || {
                asked_backend = true;
                Ok(())
            },
            |_| reported += 1,
        );
        assert_eq!(result, Ok(()));
        assert!(!asked_backend);
        assert_eq!(reported, 0);
    }

    #[test]
    fn refused_boot_reports_incomplete_arm_without_patching() {
        for (title, backend, reason) in [
            (TitleMode::Hooks, Err("rr_not_there"), "rr_not_there"),
            (TitleMode::Hooks, Err("rr_not_asked"), "rr_not_asked"),
            (TitleMode::Off, Ok(()), "title_off"),
        ] {
            let mut reports = Vec::new();
            let result = arm_asked(
                0,
                Asked { title, requested: true, probe: ProbeMode::Off },
                true,
                || backend,
                |report| reports.push(report),
            );
            assert_eq!(result, Ok(()), "{reason}");
            assert_eq!(reports.len(), 1, "{reason}");
            let report = reports[0];
            assert!(!report.complete(), "{reason}");
            assert_eq!(report.reason, reason);
            assert_eq!((report.sites, report.hooks), (0, 0), "{reason}");
        }
    }

    #[test]
    fn arm_refuses_missing_image_or_reset_hook_before_touching_code() {
        assert_eq!(refusal(0, true, true), Some("no_image_base"));
        assert_eq!(refusal(1, false, true), Some("settings_hook_missing"));
        assert_eq!(refusal(1, true, false), Some("reset_hook_missing"));
        assert_eq!(refusal(1, true, true), None);
        let sites = plan(TitleMode::Hooks);
        let outcome = unsafe {
            arm_title(
                1,
                true,
                false,
                &sites,
                |_| panic!("address helper must not run"),
                |_, _| panic!("byte reader must not run"),
                |_, _| panic!("placement must not run"),
                |_, _, _| panic!("undo must not run"),
            )
        };
        assert_eq!(outcome.code, "reset_hook_missing");
        assert!(!outcome.ok);
        assert!(!outcome.partly_patched);
    }

    #[test]
    fn mismatched_site_bytes_refuse_arming_before_any_write() {
        let sites = [Site {
            name: "site",
            beer_site: 1,
            rva: 0,
            expect: &[1, 2, 3, 4, 5],
            place: Place::Check,
        }];
        let mut image = vec![0u8; 16];
        image[0] = 9;
        let base = image.as_mut_ptr() as usize;
        let outcome = unsafe {
            arm_sites(
                &sites,
                |rva| base + rva,
                |_, live| live.to_vec(),
                |_, _| panic!("placement must not run"),
                |_, _, _| panic!("undo must not run"),
            )
        };
        assert!(!outcome.ok);
        assert!(!outcome.partly_patched);
        assert_eq!(outcome.code, "bytes_differ");
        assert_eq!(outcome.reason, "site_bytes_differ");
        assert_eq!(outcome.matched, vec![false]);
        assert_eq!(outcome.placed, vec![false]);
        assert_eq!(image[0], 9);
    }

    #[test]
    fn spatial_decision_holds_filter_off_for_raw_and_restores_fresh_value() {
        let mut memory = vec![0u8; SR_SPATIAL as usize + 4];
        let base = memory.as_mut_ptr() as usize;
        unsafe {
            ((base + SR_SPATIAL) as *mut i32).write_volatile(2);
            crate::rtultra::title_switches_armed(&crate::rtultra::SPATIAL, base);
            // Raw asked: the title's spatial-filter variable is held at 0.
            crate::rtultra::title_decision(&crate::rtultra::SPATIAL, base, &FRAME.asked, true);
            assert_eq!(((base + SR_SPATIAL) as *const i32).read_volatile(), 0);
            assert_eq!(FRAME.asked.load(Relaxed), 1);
            // Stock frame: the title's own value is restored.
            crate::rtultra::title_decision(&crate::rtultra::SPATIAL, base, &FRAME.asked, false);
            assert_eq!(((base + SR_SPATIAL) as *const i32).read_volatile(), 2);
            assert_eq!(FRAME.asked.load(Relaxed), 0);
        }
    }
}
