use super::bitcode::amd::Dropped;
use super::bitcode::{Attr, Md, Term, V};
use super::container::SigElement;
use super::shader::{Shader, flags};
use std::sync::atomic::{AtomicU8, Ordering};

pub const OWN_SWITCHES: &[&str] = &["COROQ_AMD_WHOLE_LANE_READS"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generation {
    Rdna2,
    Rdna3,
    Rdna4,
}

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
    const FADES: u8 = 128;

    pub fn select(generation: Generation, scalar: bool, leave: bool, coherent: bool) -> Self {
        let mut bits = match generation {
            Generation::Rdna2 => Self::RDNA2,
            Generation::Rdna3 => Self::RDNA3,
            Generation::Rdna4 => Self::DIMENSIONS,
        };
        if scalar {
            bits |= Self::SCALAR;
        }
        if leave && generation == Generation::Rdna2 {
            bits |= Self::LEAVE;
        }
        if coherent {
            bits |= Self::COHERENT;
        }
        Self(bits)
    }

    pub fn with_rdna(self, rdna: bool) -> Self {
        if rdna { Self(self.0 | Self::RDNA) } else { self }
    }

    pub fn with_fades(self, masked: bool) -> Self {
        if masked && self.0 != 0 { Self(self.0 | Self::FADES) } else { self }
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

    pub(super) fn radeon(self) -> bool {
        self.rdna2() || self.rdna3() || self.dimensions()
    }

    fn fades(self) -> bool {
        self.0 & Self::FADES != 0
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kills {
    Leave,
    Quads,
}

const OWN_VIEWS: [u64; 4] = [0x35df_f737_5942_8365, 0x59b1_ba49_4f18_c894, 0xb375_6505_5f2f_7d3b, NATIVE_GLASS];

pub fn listed_kills(
    hash: u64,
    profile: AmdProfile,
    asked: Option<&str>,
    helper_at_entry: bool,
    own_views_marked: bool,
) -> Option<Kills> {
    let discards = RDNA_DISCARD_PROGRAMS.contains(&hash);
    let listed = discards || hash == NATIVE_GLASS;
    let explained = !profile.dimensions() || OWN_VIEWS.contains(&hash);
    match asked.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("rdna-exclusions") => discards.then_some(Kills::Leave),
        Some("quad-exclusions") if !profile.rdna2() => listed.then_some(Kills::Quads),
        _ if explained && helper_at_entry && own_views_marked => None,
        _ => listed.then_some(Kills::Leave),
    }
}

pub(super) fn asks_at_entry(hash: u64) -> bool {
    let profile = amd_profile();
    profile.rdna2() || profile.dimensions() && OWN_VIEWS.contains(&hash)
}

pub(super) fn kills_apart(hash: u64) -> Option<Kills> {
    if super::host_vendor() != super::Vendor::Amd || super::kill_exits_mode() != super::KillExits::Auto {
        return None;
    }
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_KILL_EXITS").ok());
    let at_entry = super::helper_at_entry_in(hash);
    listed_kills(hash, amd_profile(), asked.as_deref(), at_entry, super::lower::nonuniform_helper())
}

const FADES: [u64; 13] = [
    0x04c0_3f1f_bca6_e95a,
    0x1b76_a385_9a22_8436,
    0x2631_9e68_357c_ef57,
    0x271a_87c5_4ac6_48a5,
    0x3562_5827_a266_650a,
    0x6590_393e_d93f_f071,
    0x7941_98ca_2f7c_9b67,
    0x8906_9e13_1eab_ee03,
    0xa565_0efa_ef27_41c6,
    0xb564_0b10_7548_3a54,
    0xb8df_1385_9358_8098,
    0xd5bd_4e47_430e_3b15,
    0xef11_1e39_488b_7561,
];

const WHOLE_WAVES: [u64; 13] = [
    0x0016_7d58_cc5a_78d7,
    0x09a7_3f5b_cb3e_e2e8,
    0x11bb_ed94_ee7a_3243,
    0x4fb4_1636_9fc5_0b6e,
    0x53bf_43a0_abcc_da0e,
    0x565c_c0b3_8920_b229,
    0x5ee3_4f7a_7bda_e85b,
    0x6802_9c67_dca0_1425,
    0x7ddd_1b51_1732_d145,
    0x914e_8614_1fa3_b37f,
    0xc381_deae_d1ad_b29e,
    0xdce0_85c0_7b94_14b6,
    0xe10b_afd8_8a74_67ad,
];

pub fn whole_waves(hash: u64, profile: AmdProfile, asked: Option<&str>) -> bool {
    let cards = match asked.map(str::trim) {
        Some("0" | "1") => false,
        Some("64") => true,
        _ => profile.dimensions(),
    };
    cards && WHOLE_WAVES.contains(&hash)
}

pub(super) fn keeps_whole_waves(threads: u32) -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_WAVE32").ok());
    threads.is_multiple_of(64) && whole_waves(super::by_hash::current_hash(), amd_profile(), asked.as_deref())
}

thread_local! {
    static MASKS_EVERY_DROP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn with_drops_masked<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            MASKS_EVERY_DROP.set(self.0);
        }
    }
    let _restore = Restore(MASKS_EVERY_DROP.replace(true));
    f()
}

pub(super) fn mask_drops(shader: &mut Shader) -> bool {
    let fades = amd_profile().fades() && FADES.contains(&super::by_hash::current_hash());
    if !shader.pixel || !(fades || MASKS_EVERY_DROP.get()) {
        return false;
    }
    if shader.flags & flags::EARLY_DEPTH != 0 || shader.outputs.iter().any(|e| matches!(e.kind, 14 | 17..=19)) {
        return false;
    }
    let Some(position) = shader.inputs.iter().position(|e| e.kind == 3 && e.cols > 2) else { return false };
    let Some(ends) = shader.m.take_drops() else { return false };
    shader.inputs[position].usage |= 0b100;
    let element = |name: &str, kind, comp| SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp,
        interp: 0,
        row: None,
        col: 0,
        cols: 1,
        usage: 1,
        half: false,
    };
    let depth = shader.outputs.len() as u32;
    shader.outputs.extend([element("SV_Depth", 17, 9), element("SV_Coverage", 14, 5)]);
    let (int, float, void) = (shader.t.i32, shader.t.f32, shader.t.void);
    let (none, whole) = (shader.m.i32(0), shader.m.i32(u32::MAX));
    let (far, first, third) = (shader.m.f32(0), shader.m.i8(0), shader.m.i8(2));
    let mut left = Vec::with_capacity(ends.len());
    for (end, dropped) in ends {
        let (z, mask) = if dropped == Dropped::Always {
            (far, none)
        } else {
            let args = [shader.m.i32(position as u32), none, third, shader.m.undef(int)];
            let z = shader.op(end, "loadInput.f32", Attr::ReadNone, float, 4, &args);
            match dropped {
                Dropped::When(when) => (shader.m.select(end, when, far, z), shader.m.select(end, when, none, whole)),
                _ => (z, whole),
            }
        };
        left.push((end, z, mask));
    }
    let (last, z, mask) = if let [only] = left[..] {
        only
    } else {
        let last = shader.m.new_block();
        let (z, mask) = (shader.m.phi(last, float), shader.m.phi(last, int));
        shader.m.set_phi(z, left.iter().map(|&(end, z, _)| (z, end)).collect());
        shader.m.set_phi(mask, left.iter().map(|&(end, _, mask)| (mask, end)).collect());
        for (end, ..) in left {
            shader.m.terminate(end, Term::Br(last));
        }
        shader.m.terminate(last, Term::Ret);
        (last, z, mask)
    };
    for (n, name, value) in [(0, "storeOutput.f32", z), (1, "storeOutput.i32", mask)] {
        let args = [shader.m.i32(depth + n), none, first, value];
        shader.op(last, name, Attr::NoUnwind, void, 5, &args);
    }
    super::fired("AMD-FADE-MASK");
    true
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

fn lever(value: Option<&str>, unset: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => false,
        Some("1" | "on" | "true" | "yes") => true,
        _ => unset,
    }
}

pub fn lane_bits_stay() -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_LOCAL_LANE_BITS").ok());
    lever(asked.as_deref(), amd_profile().rdna2())
}

pub fn places_values() -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_PLACE_VALUES").ok());
    lever(asked.as_deref(), amd_profile().radeon())
}

pub fn whole_lane_reads() -> bool {
    static ASKED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("COROQ_AMD_WHOLE_LANE_READS").ok());
    !super::was::held() && lever(asked.as_deref(), amd_profile().key() != 0)
}

const WIDE_JOIN: usize = 16;

thread_local! {
    static NESTS_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn without_nested_joins<T>(f: impl FnOnce() -> T) -> T {
    let was = NESTS_OFF.replace(true);
    let made = f();
    NESTS_OFF.set(was);
    made
}

pub(super) fn nests_joins(compute: bool) -> Option<usize> {
    static ASKED: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    let asked = *ASKED.get_or_init(|| std::env::var("COROQ_NEST_JOINS").ok().and_then(|v| v.trim().parse().ok()));
    let wide = asked.unwrap_or(if super::host_vendor() == super::Vendor::Amd { WIDE_JOIN } else { 0 });
    (compute && wide > 0 && !NESTS_OFF.get()).then_some(wide)
}

#[cfg(test)]
pub(super) fn an_rdna2_card() -> AmdProfile {
    AmdProfile::select(Generation::Rdna2, true, true, true)
}

#[test]
fn a_lever_is_on_for_its_cards_alone_unless_switched() {
    assert!(lever(None, true) && !lever(None, false));
    assert!(!lever(Some(" Off "), true) && lever(Some("1"), false) && lever(Some("x"), true));
    assert!(on(an_rdna2_card(), || lane_bits_stay() && places_values() && whole_lane_reads()));
    for newer in [Generation::Rdna3, Generation::Rdna4].map(|g| AmdProfile::select(g, false, false, false)) {
        assert!(on(newer, || !lane_bits_stay() && places_values() && whole_lane_reads()), "{newer:?}");
    }
    assert!(!on(AmdProfile::default(), || lane_bits_stay() || places_values() || whole_lane_reads()));
    let unknown = AmdProfile::default().with_rdna(true);
    assert!(on(unknown, || whole_lane_reads() && !places_values()), "a card made after this version");
    let kept = || super::was::as_it_was(whole_lane_reads);
    assert!(!on(an_rdna2_card(), kept), "a program kept from the version before");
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
