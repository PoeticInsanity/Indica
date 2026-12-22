use super::bitcode::{Attr, Md, V};
use super::shader::{Shader, flags};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AmdProfile(u8);

impl AmdProfile {
    const SCALAR: u8 = 1;
    const LEAVE: u8 = 2;
    const COHERENT: u8 = 4;
    const DIMENSIONS: u8 = 8;
    const RDNA2: u8 = 16;
    const RDNA: u8 = 32;
    const RDNA3: u8 = 64;

    pub fn select(vendor: u32, device: u32, scalar: bool, leave: bool, coherent: bool) -> Self {
        let rdna2 = matches!(device, 0x73a0..=0x73ef | 0x73f1..=0x73ff | 0x7420..=0x743f);
        if vendor != 0x1002 || !(rdna2 || matches!(device, 0x73f0 | 0x7440..=0x74ff | 0x7540..=0x75ff)) {
            return Self::default();
        }
        let mut bits = 0;
        if scalar {
            bits |= Self::SCALAR;
        }
        if rdna2 && leave {
            bits |= Self::LEAVE;
        }
        if coherent {
            bits |= Self::COHERENT;
        }
        if matches!(device, 0x7540..=0x75ff) {
            bits |= Self::DIMENSIONS;
        }
        if rdna2 {
            bits |= Self::RDNA2;
        }
        if matches!(device, 0x73f0 | 0x7440..=0x74ff) {
            bits |= Self::RDNA3;
        }
        Self(bits)
    }

    pub fn with_rdna(self, rdna: bool) -> Self {
        if rdna { Self(self.0 | Self::RDNA) } else { self }
    }

    pub fn key(self) -> u8 {
        self.0
    }

    pub(super) fn scalar(self) -> bool {
        self.0 & Self::SCALAR != 0
    }

    pub(super) fn leave(self) -> bool {
        self.0 & Self::LEAVE != 0
    }

    pub(super) fn coherent(self) -> bool {
        self.0 & Self::COHERENT != 0
    }

    pub(super) fn dimensions(self) -> bool {
        self.0 & Self::DIMENSIONS != 0
    }

    pub(super) fn rdna2(self) -> bool {
        self.0 & Self::RDNA2 != 0
    }

    pub(super) fn rdna(self) -> bool {
        self.0 & Self::RDNA != 0
    }

    pub(super) fn rdna3(self) -> bool {
        self.0 & Self::RDNA3 != 0
    }
}

static ACTIVE: AtomicU8 = AtomicU8::new(0);

pub fn set_amd_profile(profile: AmdProfile) {
    ACTIVE.store(profile.0, Ordering::Relaxed);
}

pub fn amd_profile() -> AmdProfile {
    #[cfg(test)]
    if let Some(p) = TEST.get() {
        return p;
    }
    AmdProfile(ACTIVE.load(Ordering::Relaxed))
}

#[cfg(test)]
thread_local! {
    static TEST: std::cell::Cell<Option<AmdProfile>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn on<R>(p: AmdProfile, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<AmdProfile>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST.set(self.0);
        }
    }
    let _restore = Restore(TEST.replace(Some(p)));
    f()
}

const NATIVE_GLASS: u64 = 0xc5d4_ff74_b695_d1f2;

const RDNA_DISCARD_PROGRAMS: [u64; 5] = [
    0x35df_f737_5942_8365,
    0x43fc_2af1_f709_20f1,
    0x59b1_ba49_4f18_c894,
    0xb375_6505_5f2f_7d3b,
    0xc10e_7d95_d826_6d2a,
];

pub(super) fn kills_stay(hash: u64) -> bool {
    if super::host_vendor() != super::Vendor::Amd {
        return false;
    }
    static EXCLUSIONS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let exclusions = *EXCLUSIONS.get_or_init(|| {
        std::env::var("COROQ_KILL_EXITS").is_ok_and(|v| v.trim().eq_ignore_ascii_case("rdna-exclusions"))
    });
    let by_default = !exclusions && super::kill_exits_mode() == super::KillExits::Auto;
    let listed = hash == NATIVE_GLASS || RDNA_DISCARD_PROGRAMS.contains(&hash);
    (by_default && !amd_profile().rdna2() && listed) || (exclusions && RDNA_DISCARD_PROGRAMS.contains(&hash))
}

const RDNA2_NONUNIFORM: u64 = 0x3e28_ebd6_128b_d351;

const RDNA2_LIGHTING: u64 = 0x3e7c_51f5_a390_d0f0;

const RDNA2_PROGRAMS: [u64; 2] = [RDNA2_NONUNIFORM, RDNA2_LIGHTING];

struct NonUniform {
    include_default: bool,
    forced: bool,
    hashes: Vec<u64>,
}

impl NonUniform {
    fn parse(value: &str) -> Self {
        let value = value.trim().to_ascii_lowercase();
        let mut hashes = Vec::new();
        let mut include_default = false;
        let mut forced = false;
        match value.as_str() {
            "off" | "0" | "none" | "false" | "no" => {}
            "on" | "1" | "true" | "yes" => forced = true,
            list => {
                for item in list.split(',').map(str::trim) {
                    if item == "default" {
                        include_default = true;
                    } else {
                        let digits = item.strip_prefix("0x").unwrap_or(item);
                        if digits.len() == 16
                            && digits.bytes().all(|b| b.is_ascii_hexdigit())
                            && let Ok(hash) = u64::from_str_radix(digits, 16)
                        {
                            hashes.push(hash);
                        }
                    }
                }
                include_default |= hashes.is_empty();
            }
        }
        Self { include_default, forced, hashes }
    }

    fn applies(&self, hash: u64, rdna2: bool) -> bool {
        let host_default = rdna2 && RDNA2_PROGRAMS.contains(&hash);
        hash != 0
            && (((self.include_default || self.forced) && host_default)
                || (self.forced && hash == RDNA2_NONUNIFORM)
                || self.hashes.contains(&hash))
    }

    fn protects(&self, hash: u64, amd: bool, rdna2: bool) -> bool {
        self.applies(hash, rdna2)
            && amd
            && (hash == RDNA2_NONUNIFORM || (rdna2 && RDNA2_PROGRAMS.contains(&hash)))
    }
}

fn nonuniform_policy() -> &'static NonUniform {
    static POLICY: std::sync::OnceLock<NonUniform> = std::sync::OnceLock::new();
    POLICY.get_or_init(|| NonUniform::parse(&std::env::var("COROQ_HEAP_NONUNIFORM").unwrap_or_default()))
}

pub(super) fn kept_heap_marks() -> bool {
    let amd = super::host_vendor() == super::Vendor::Amd;
    if !amd {
        return false;
    }
    static ALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let all = *ALL.get_or_init(|| std::env::var("COROQ_AMD_KEEP_HEAP_MARKS").map_or(true, |v| v.trim() != "0"));
    all || nonuniform_policy().protects(super::by_hash::current_hash(), amd, amd_profile().rdna2())
}

pub(super) fn kept_first_lane(pixel: bool) -> bool {
    if !pixel || !amd_profile().scalar() {
        return false;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_AMD_KEEP_FIRST_LANE").map_or(true, |v| v.trim() != "0"))
}

fn rdna2_lever(value: Option<&str>, rdna2: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => false,
        Some("1" | "on" | "true" | "yes") => true,
        _ => rdna2,
    }
}

pub fn lane_bits_stay() -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_LOCAL_LANE_BITS").ok());
    rdna2_lever(asked.as_deref(), amd_profile().rdna2())
}

pub fn places_values() -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_PLACE_VALUES").ok());
    rdna2_lever(asked.as_deref(), amd_profile().rdna2())
}

#[cfg(test)]
pub(super) fn an_rdna2_card() -> AmdProfile {
    AmdProfile::select(0x1002, 0x73bf, true, true, true)
}

#[test]
fn an_rdna2_lever_is_on_for_those_cards_alone_unless_switched() {
    assert!(rdna2_lever(None, true) && !rdna2_lever(None, false));
    assert!(!rdna2_lever(Some(" Off "), true) && rdna2_lever(Some("1"), false) && rdna2_lever(Some("x"), true));
    assert!(on(an_rdna2_card(), || lane_bits_stay() && places_values()));
    for (vendor, device) in [(0x1002, 0x744c), (0x1002, 0x7550), (0x10de, 0x2c02), (0x8086, 0xe20b)] {
        let card = AmdProfile::select(vendor, device, true, true, true);
        assert!(!on(card, || lane_bits_stay() || places_values()), "{vendor:x}:{device:x}");
    }
}

pub(super) fn nonuniform_index(index: V, nonuniform: bool) -> bool {
    if nonuniform || shader_constant(index) {
        return nonuniform;
    }
    nonuniform_policy().applies(super::by_hash::current_hash(), amd_profile().rdna2())
}

fn shader_constant(index: V) -> bool {
    matches!(index, V::Const(_))
}

pub(super) fn heap_index(
    shader: &mut Shader,
    block: usize,
    index: V,
    sampler: bool,
    nonuniform: bool,
) -> V {
    if !shader.pixel || sampler || nonuniform || !shader.m.vector_slot(index) {
        return index;
    }
    shader.flags |= flags::WAVE_OPS;
    shader.op(
        block,
        "waveReadLaneFirst.i32",
        Attr::NoUnwind,
        shader.t.i32,
        118,
        &[index],
    )
}

pub(super) fn cohere(shader: &mut Shader) -> bool {
    shader.threads.is_some() && shader.mesh.is_none() && shader.m.coherent_uavs()
}

pub(super) fn root_flags(shader: &mut Shader, mut fields: Vec<Option<Md>>) -> Vec<Option<Md>> {
    let yes = shader.m.bool(true);
    fields[7] = Some(shader.m.md_value(yes));
    fields
}

pub fn amd_sources() -> &'static [u8; 32] {
    const FULL: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/amd_sources.rs"));
    &FULL
}
