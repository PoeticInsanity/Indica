//! Raw-reflection frame state machine.
//!
//! Adapted from LMB v0.8.0 (larp-more-better) `rrraw/state.rs`
//! (GPL-3.0-or-later; LMB credits Beer for raw reflection RR): the
//! five-program set, tokens, ledger/refusal accounting, confirmation and dwell
//! are kept; this RC2 port scopes readiness to the five raw shader siblings
//! built in this stage and leaves the later energy/guide host passes to the
//! next stage.
//!
//! The title asks once per reflection frame whether it should take the raw
//! path (`issue_token`). The answer is only `true` when the title hooks are
//! armed, raw was requested, all five raw shader siblings were built, the
//! DLSS Ray Reconstruction backend is denoising, and the previous raw frame
//! was not tainted. A refused frame returns a stock token; every
//! draw/dispatch in that frame binds stock PSOs and keeps native filtering.
//!
//! Tokens carry the title's reflection-frame counter. The draw side finds the
//! token belonging to the frame whose constants it is recording, so a frame
//! never consumes half of one frame's raw state and half of another's.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

pub const DWELL_PRESENTS: u64 = 120;
pub const SETTLE_TOKENS: u32 = 8;
pub const CONFIRM_FRAMES: u32 = 3;
pub const MIXED_LIMIT: u32 = 32;
pub const SHORT_FALLS: u32 = 3;
pub const DEFAULT_KEEP: u16 = 0x444;
pub const KEEP_BITS: u16 = 0xfff;
const RING: usize = 4;

pub const OPAQUE: u64 = 0xfd83_93c7_f4e0_e3da;
pub const WATER: u64 = 0x0494_59e0_c78e_0d50;
pub const WATER_SSR: u64 = 0x1127_6d0c_8bbe_180a;
pub const CULL: u64 = 0x03e3_e267_83a5_799b;
pub const MATERIAL: u64 = 0xf0c9_1b4d_2578_f5bf;
pub const PROGRAMS: [u64; 5] = [OPAQUE, WATER, WATER_SSR, CULL, MATERIAL];

/// Title compute programs that drive the raw chain without having a raw
/// shader sibling of their own (LMB v0.8.0 donor roles).
pub const RESOLVE: u64 = 0x4031_c6c0_5fa7_ec48;
pub const WATER_RESOLVE: u64 = 0x441c_0b39_40dd_fa2d;
pub const ALPHA_RESOLVE: u64 = 0x1069_ceb5_74bc_92ca;
pub const SSR_VARIANT: u64 = 0x7168_dd78_1ca7_efb9;
pub const COMPUTE_TRACE: u64 = 0x6338_1c32_50b2_87fa;
pub const SPATIAL_FILTER: u64 = 0xff6f_df23_ce0b_9048;
pub const STOCK_ONLY: [u64; 6] = [
    0x7188_3e40_620a_567a,
    0x6547_aeee_f562_cc81,
    0xac0a_990d_1e41_00f9,
    0x3499_2f2b_65a7_89a5,
    0x6fad_2980_c277_4c90,
    0xdce0_85c0_7b94_14b6,
];

/// What a compute program means to the raw chain when it dispatches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Prepass,
    Resolve,
    Water,
    Alpha,
    StockOnly,
    SsrVariant,
    ComputeTrace,
    ComputeForm,
    Sibling,
}

/// The stock-only list after `+hash` and `-hash` amendments separated by
/// commas; a bare hash adds.
pub fn amend_stock_only(listed: &[u64], amendments: &str) -> Result<Vec<u64>, String> {
    let mut list = listed.to_vec();
    for word in amendments.split(',').map(str::trim).filter(|word| !word.is_empty()) {
        let (remove, digits) = match word.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, word.strip_prefix('+').unwrap_or(word)),
        };
        let hash = (digits.len() == 16)
            .then(|| u64::from_str_radix(digits, 16).ok())
            .flatten()
            .ok_or_else(|| word.chars().filter(char::is_ascii_alphanumeric).take(17).collect::<String>())?;
        list.retain(|listed| *listed != hash);
        if !remove {
            list.push(hash);
        }
    }
    Ok(list)
}

pub fn role_in(program: u64, stock_only: &[u64]) -> Option<Role> {
    if stock_only.contains(&program) {
        return Some(Role::StockOnly);
    }
    match program {
        OPAQUE => Some(Role::Prepass),
        RESOLVE => Some(Role::Resolve),
        WATER_RESOLVE => Some(Role::Water),
        ALPHA_RESOLVE => Some(Role::Alpha),
        SSR_VARIANT => Some(Role::SsrVariant),
        COMPUTE_TRACE => Some(Role::ComputeTrace),
        SPATIAL_FILTER => Some(Role::ComputeForm),
        other if PROGRAMS.contains(&other) => Some(Role::Sibling),
        _ => None,
    }
}

/// Raw host compute pass whose pipeline must have been made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPass {
    Energy,
    Water,
    Alpha,
    Distance,
}

impl HostPass {
    pub const ALL: [Self; 4] = [Self::Energy, Self::Water, Self::Alpha, Self::Distance];

    pub fn name(self) -> &'static str {
        match self {
            Self::Energy => "energy",
            Self::Water => "water",
            Self::Alpha => "alpha",
            Self::Distance => "distance",
        }
    }
}

/// The bit of one of the five raw programs in the row masks.
pub const fn program_bit(program: u64) -> u8 {
    let mut index = 0;
    while index < PROGRAMS.len() {
        if PROGRAMS[index] == program {
            return 1 << index;
        }
        index += 1;
    }
    0
}

/// How the title drives the raw state on this boot. `Hooks` asks once per
/// reflection frame and obeys the answer; `Full` is a fail-closed probe mode
/// that asks but stays stock; `Beer` holds raw state for the session and is
/// never selected by the Indica launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleMode {
    Hooks,
    Full,
    Beer,
}

impl TitleMode {
    const ALL: [Self; 3] = [Self::Hooks, Self::Full, Self::Beer];

    pub const fn hooks(self) -> u8 {
        match self {
            Self::Hooks | Self::Full => ArmReport::ALL_HOOKS,
            Self::Beer => 0,
        }
    }
}

impl fmt::Display for TitleMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hooks => "hooks",
            Self::Full => "full",
            Self::Beer => "beer",
        })
    }
}

/// What the title hook owner checked and placed: one bit per matched data
/// site (bit 0 is site 1), one per placed hook (bit 0 frame hook, bit 1
/// tracing stub), and the title mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmReport {
    pub sites: u8,
    pub hooks: u8,
    pub title: TitleMode,
    pub reason: &'static str,
}

impl ArmReport {
    pub const ALL_SITES: u8 = 0x7f;
    pub const ALL_HOOKS: u8 = 0b11;

    pub fn complete(&self) -> bool {
        self.sites == Self::ALL_SITES && self.hooks == self.title.hooks()
    }

    fn bits(self) -> u32 {
        u32::from(self.sites) | u32::from(self.hooks) << 8 | (self.title as u32) << 16
    }

    fn from_bits(bits: u32) -> Self {
        let title = TitleMode::ALL
            .into_iter()
            .find(|title| *title as u32 == bits >> 16)
            .unwrap_or(TitleMode::Hooks);
        Self { sites: bits as u8, hooks: (bits >> 8) as u8, title, reason: "ok" }
    }
}

/// How `LARP_RR_RAW` asks for raw reflections. `1` selects the wanted mode
/// at boot; `arm` only places the hooks; anything else leaves raw off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Arm,
    Wanted,
}

pub fn parse_mode(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("1") => Mode::Wanted,
        Some(text) if text.eq_ignore_ascii_case("arm") => Mode::Arm,
        _ => Mode::Off,
    }
}

fn mode() -> Mode {
    static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let requested = parse_mode(std::env::var("LARP_RR_RAW").ok().as_deref());
        if requested != Mode::Off && !crate::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            static NOTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            if NOTED.set(()).is_ok() {
                tracing::warn!(
                    policy = crate::feature_policy::POLICY_ID,
                    requested = ?requested,
                    effective = ?Mode::Off,
                    "{}",
                    crate::feature_policy::RAW_REFLECTIONS_REASON
                );
            }
            return Mode::Off;
        }
        requested
    })
}

/// Build-policy effective mode: unavailable features resolve before arming.
#[cfg(test)]
fn effective_mode(requested_env: Option<&str>) -> Mode {
    if !crate::feature_policy::RAW_REFLECTIONS_AVAILABLE {
        Mode::Off
    } else {
        parse_mode(requested_env)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    CachedOnly,
    Abi(&'static str),
    NoDxil,
    PsoRefused,
    BoundOther,
    SameAsStock,
    NoSlot,
    Fault,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CachedOnly => f.write_str("cached_only"),
            Self::Abi(field) => write!(f, "abi:{field}"),
            Self::NoDxil => f.write_str("no_dxil"),
            Self::PsoRefused => f.write_str("pso_refused"),
            Self::BoundOther => f.write_str("bound_other"),
            Self::SameAsStock => f.write_str("same_as_stock"),
            Self::NoSlot => f.write_str("no_slot"),
            Self::Fault => f.write_str("fault"),
        }
    }
}

pub type SiblingResult = Result<(), Refusal>;

struct Shown(SiblingResult);

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Ok(()) => f.write_str("ok"),
            Err(refusal) => refusal.fmt(f),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taint {
    TokenMismatch,
    TitleDisobeyed,
    Binding,
    Stamp,
    Split,
    Refused(&'static str),
}

impl fmt::Display for Taint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TokenMismatch => f.write_str("token_mismatch"),
            Self::TitleDisobeyed => f.write_str("title_disobeyed"),
            Self::Binding => f.write_str("binding"),
            Self::Stamp => f.write_str("stamp"),
            Self::Split => f.write_str("split"),
            Self::Refused(why) => why
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .try_for_each(|c| fmt::Write::write_char(f, c)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    HostPso(HostPass),
    Sibling(u64, Refusal),
    Keep(u16, Refusal),
    Unconfirmed,
    Refusing(Taint),
}

impl fmt::Display for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HostPso(pass) => write!(f, "host_pso:{}", pass.name()),
            Self::Sibling(hash, refusal) => write!(f, "sibling:{hash:016x}:{refusal}"),
            Self::Keep(mask, refusal) => write!(f, "keep:{mask:03x}:{refusal}"),
            Self::Unconfirmed => f.write_str("unconfirmed"),
            Self::Refusing(taint) => write!(f, "refusing:{taint}"),
        }
    }
}

/// Why a token is stock; `None` on a raw token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    None,
    NotArmed,
    NotWanted,
    SiblingPending,
    NotReady(Piece),
    RrBroken,
    RrNotDenoising,
    RrRefused,
    Tainted(Taint),
    Dwell,
    Confirming,
}

impl Reason {
    fn automatic(self) -> bool {
        matches!(
            self,
            Self::NotReady(_) | Self::RrBroken | Self::RrNotDenoising | Self::RrRefused | Self::Tainted(_)
        )
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => f.write_str("none"),
            Self::NotArmed => f.write_str("not_armed"),
            Self::NotWanted => f.write_str("not_wanted"),
            Self::SiblingPending => f.write_str("sibling_pending"),
            Self::NotReady(piece) => write!(f, "not_ready:{piece}"),
            Self::RrBroken => f.write_str("rr_broken"),
            Self::RrNotDenoising => f.write_str("rr_not_denoising"),
            Self::RrRefused => f.write_str("rr_refused"),
            Self::Tainted(taint) => write!(f, "tainted:{taint}"),
            Self::Dwell => f.write_str("dwell"),
            Self::Confirming => f.write_str("confirming"),
        }
    }
}

/// The per-frame settings every raw consumer reads from the token, so one
/// frame never mixes two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Knobs {
    pub keep: u16,
    pub guides: bool,
    pub specmv: bool,
}

impl Knobs {
    pub const BOOT: Self = Self { keep: DEFAULT_KEEP, guides: true, specmv: false };
}

/// The stock-or-raw decision for one title frame, keyed by the title's
/// reflection frame counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub title_frame: u32,
    pub serial: u16,
    pub raw: bool,
    pub issued: bool,
    pub knobs: Knobs,
}

impl Token {
    pub const STOCK: Self = Self {
        title_frame: 0,
        serial: 0,
        raw: false,
        issued: false,
        knobs: Knobs { keep: 0, guides: false, specmv: false },
    };

    pub fn pack(self) -> u64 {
        u64::from(self.title_frame)
            | u64::from(self.serial) << 32
            | u64::from(self.knobs.keep & KEEP_BITS) << 48
            | u64::from(self.knobs.guides) << 60
            | u64::from(self.knobs.specmv) << 61
            | u64::from(self.raw) << 62
            | u64::from(self.issued) << 63
    }

    pub fn unpack(word: u64) -> Self {
        Self {
            title_frame: word as u32,
            serial: (word >> 32) as u16,
            raw: word >> 62 & 1 == 1,
            issued: word >> 63 == 1,
            knobs: Knobs {
                keep: ((word >> 48) as u16) & KEEP_BITS,
                guides: word >> 60 & 1 == 1,
                specmv: word >> 61 & 1 == 1,
            },
        }
    }
}

/// What the title thread samples once per token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inputs {
    pub presents: u64,
    pub rr_denoising: bool,
    pub rr_broken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenCheck {
    Match,
    Lagged,
    Mismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Eval {
    pub raw: bool,
    pub reset: bool,
}

impl Eval {
    pub const STOCK: Self = Self { raw: false, reset: false };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub raw_tokens: u64,
    pub stock_tokens: u64,
    pub transitions: u64,
    pub falls: u64,
    pub tainted_frames: u64,
    pub token_mismatches: u64,
    pub token_lags: u64,
    pub raw_frames_without_rr: u64,
    pub unreadable_binds: u64,
}

impl Counters {
    pub const ZERO: Self = Self {
        raw_tokens: 0,
        stock_tokens: 0,
        transitions: 0,
        falls: 0,
        tainted_frames: 0,
        token_mismatches: 0,
        token_lags: 0,
        raw_frames_without_rr: 0,
        unreadable_binds: 0,
    };
}

/// What the render path saw of one title frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    Prepass,
    Resolve,
    StockOnly,
    SsrVariant,
    PartialTrace,
    ComputeForm,
    Blocked,
    Sibling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    prepass: bool,
    resolve: bool,
    stock_only: bool,
    partial: bool,
    compute_form: bool,
    blocked: bool,
    judged: bool,
    programs: u8,
    siblings: u8,
    epoch: u64,
}

impl Seen {
    const fn new(epoch: u64) -> Self {
        Self {
            prepass: false,
            resolve: false,
            stock_only: false,
            partial: false,
            compute_form: false,
            blocked: false,
            judged: false,
            programs: 0,
            siblings: 0,
            epoch,
        }
    }

    // LMB v0.8.0 Hooks: empty title entries are not reflection frames.
    fn any(self) -> bool {
        self.prepass || self.resolve || self.stock_only || self.partial || self.compute_form || self.blocked
    }

    fn clean(self) -> bool {
        self.prepass && self.resolve && !self.blocked && !self.partial && !self.stock_only
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dither {
    token: Token,
    sibling: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ledger {
    host: [Option<bool>; 4],
    siblings: [Option<SiblingResult>; 5],
    keeps: Vec<(u16, SiblingResult)>,
    refused: Option<Piece>,
}

impl Ledger {
    const fn new() -> Self {
        Self { host: [None; 4], siblings: [None; 5], keeps: Vec::new(), refused: None }
    }

    fn host(&mut self, pass: HostPass, made: bool) {
        self.host[pass as usize] = Some(made);
        if !made {
            self.refused.get_or_insert(Piece::HostPso(pass));
        }
    }

    fn host_made(&self) -> u32 {
        self.host.iter().filter(|made| **made == Some(true)).count() as u32
    }

    fn unavailable(&mut self, piece: Piece) {
        if self.refused.is_none() {
            self.refused = Some(piece);
        }
    }

    fn sibling(&mut self, hash: u64, keep: u16, boot_keep: u16, result: SiblingResult) {
        if hash == CULL {
            match self.keeps.iter_mut().find(|(mask, _)| *mask == keep) {
                Some((_, kept)) => *kept = kept.and(result),
                None => self.keeps.push((keep, result)),
            }
            if let (true, Err(refusal)) = (keep == boot_keep, result) {
                self.unavailable(Piece::Sibling(hash, refusal));
            }
            return;
        }
        let Some(index) = PROGRAMS.iter().position(|program| *program == hash) else {
            return;
        };
        let kept = &mut self.siblings[index];
        *kept = Some(kept.unwrap_or(Ok(())).and(result));
        if let Err(refusal) = result {
            self.unavailable(Piece::Sibling(hash, refusal));
        }
    }

    fn keep(&self, keep: u16) -> Option<SiblingResult> {
        self.keeps.iter().find(|(mask, _)| *mask == keep).map(|(_, result)| *result)
    }

    fn made(&self, index: usize) -> bool {
        self.siblings[index] == Some(Ok(()))
    }

    /// Raw may start only once every one of the five siblings is known good:
    /// a partial raw shader set is never consumed.
    fn readiness(&self, keep: u16) -> Reason {
        if let Some(piece) = self.refused {
            return Reason::NotReady(piece);
        }
        if let Some(pass) = HostPass::ALL.into_iter().find(|pass| self.host[*pass as usize] != Some(true)) {
            return Reason::NotReady(Piece::HostPso(pass));
        }
        match self.keep(keep) {
            Some(Ok(())) => {}
            Some(Err(refusal)) => return Reason::NotReady(Piece::Keep(keep, refusal)),
            None => return Reason::SiblingPending,
        }
        let mut complete = true;
        for (index, hash) in PROGRAMS.iter().enumerate() {
            if *hash != CULL && !self.made(index) {
                complete = false;
            }
        }
        if complete { Reason::None } else { Reason::SiblingPending }
    }

    fn siblings_made(&self, keep: u16) -> u32 {
        let others = PROGRAMS
            .iter()
            .enumerate()
            .filter(|(index, hash)| **hash != CULL && self.made(*index))
            .count() as u32;
        others + u32::from(self.keep(keep) == Some(Ok(())))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Chain {
    armed: bool,
    title: TitleMode,
    wanted: bool,
    knobs: Knobs,
    boot_keep: u16,
    ledger: Ledger,
    broken: bool,
    dwell_until: Option<u64>,
    fall_pending: Option<Reason>,
    ring: [Token; RING],
    seen: [Seen; RING],
    asked: bool,
    epoch: u64,
    clean_run: u32,
    mixed_run: u32,
    /// Consecutive raw tokens issued. Kept across a taint or a failed RR
    /// evaluation until the next `issue()` classifies the fall with the
    /// pre-fall run length.
    raw_run: u32,
    short_falls: u32,
    confirm: u32,
    serial: u16,
    frame: u64,
    current: Token,
    reason: Reason,
    last_reason: Reason,
    frame_tainted: bool,
    reset_pending: bool,
    reset_in_eval: bool,
    evaluating: Option<u16>,
    consumed: Option<Token>,
    dither: Option<Dither>,
    dither_by_guess: bool,
    counters: Counters,
}

impl Chain {
    const fn new() -> Self {
        Self {
            armed: false,
            title: TitleMode::Hooks,
            wanted: false,
            knobs: Knobs::BOOT,
            boot_keep: DEFAULT_KEEP,
            ledger: Ledger::new(),
            broken: false,
            dwell_until: None,
            fall_pending: None,
            ring: [Token::STOCK; RING],
            seen: [Seen::new(0); RING],
            asked: false,
            epoch: 0,
            clean_run: 0,
            mixed_run: 0,
            raw_run: 0,
            short_falls: 0,
            confirm: CONFIRM_FRAMES,
            serial: 0,
            frame: 0,
            current: Token::STOCK,
            reason: Reason::NotArmed,
            last_reason: Reason::NotArmed,
            frame_tainted: false,
            reset_pending: false,
            reset_in_eval: false,
            evaluating: None,
            consumed: None,
            dither: None,
            dither_by_guess: false,
            counters: Counters::ZERO,
        }
    }

    fn arm(&mut self, armed: bool, wanted: bool, knobs: Knobs) {
        self.armed = armed;
        self.wanted = armed && wanted;
        self.knobs = knobs;
        self.boot_keep = knobs.keep;
        self.reason = if armed { Reason::NotWanted } else { Reason::NotArmed };
        self.last_reason = self.reason;
    }

    fn standing(&mut self, inputs: Inputs) -> Reason {
        if !self.armed {
            return Reason::NotArmed;
        }
        if !self.wanted {
            return Reason::NotWanted;
        }
        let readiness = self.ledger.readiness(self.knobs.keep);
        if readiness != Reason::None {
            return readiness;
        }
        if self.broken {
            return Reason::RrBroken;
        }
        if !inputs.rr_denoising {
            return Reason::RrNotDenoising;
        }
        self.fall_pending.take().unwrap_or(Reason::None)
    }

    fn decide(&mut self, inputs: Inputs) -> Reason {
        self.broken |= inputs.rr_broken;
        let standing = self.standing(inputs);
        if standing == Reason::NotWanted || standing == Reason::NotArmed {
            self.dwell_until = None;
            self.fall_pending = None;
            return standing;
        }
        if standing.automatic() && (self.asked || self.dwell_until.is_some()) {
            self.dwell_until = Some(inputs.presents + DWELL_PRESENTS);
        }
        if standing != Reason::None {
            return standing;
        }
        match self.dwell_until {
            Some(until) if inputs.presents < until => Reason::Dwell,
            _ => {
                self.dwell_until = None;
                Reason::None
            }
        }
    }

    fn count_fall(&mut self, cause: Reason) {
        self.counters.falls += 1;
        if let Reason::Tainted(taint) = cause {
            self.short_falls = if self.raw_run < SETTLE_TOKENS { self.short_falls + 1 } else { 1 };
            if self.short_falls >= SHORT_FALLS {
                self.ledger.unavailable(Piece::Refusing(taint));
            }
        }
    }

    fn judge(&mut self, slot: usize, force: bool) {
        let (token, seen) = (self.ring[slot], self.seen[slot]);
        if !token.issued || seen.judged {
            return;
        }
        if !seen.any() {
            // A raw token may have no sightings yet while the recording worker
            // catches up; keep it judgeable until its ring slot is reused.
            if force || !token.raw {
                self.seen[slot].judged = true;
            }
            return;
        }
        if token.raw && !force && !seen.clean() && !seen.stock_only && !seen.partial && !seen.blocked {
            // Prepass and resolve can arrive out of step with issue_token when
            // the worker records a frame behind the reflection-frame hook.
            // Defer incomplete raw tokens until the passes arrive or the slot
            // is about to be overwritten.
            return;
        }
        self.seen[slot].judged = true;
        if self.wanted && (self.frame <= 8 || self.frame % 300 == 0 || self.mixed_run == MIXED_LIMIT - 1) {
            tracing::info!(frame = token.title_frame, raw = token.raw, reason = ?self.reason,
                clean_run = self.clean_run, mixed_run = self.mixed_run, ?seen, "LARP_RR_RAW_JUDGE");
        }
        if token.raw {
            if !seen.clean() && !self.frame_tainted {
                let tainted = self.taint(Taint::TitleDisobeyed);
                if tainted {
                    static REJECTED: AtomicU64 = AtomicU64::new(0);
                    let n = REJECTED.fetch_add(1, Relaxed) + 1;
                    if n <= 8 || n % 300 == 0 {
                        tracing::warn!(n, frame = token.title_frame, serial = token.serial, force, ?seen,
                            "LARP_RR_RAW_JUDGE_REJECT");
                    }
                }
            }
            return;
        }
        if self.asked && seen.epoch == self.epoch {
            if seen.clean() {
                self.clean_run = self.clean_run.saturating_add(1);
                self.mixed_run = 0;
            } else {
                self.clean_run = 0;
                self.mixed_run += 1;
                if self.mixed_run >= MIXED_LIMIT {
                    self.ledger.unavailable(Piece::Unconfirmed);
                }
            }
        }
    }

    fn slot_of(&self, observed: u32) -> Option<usize> {
        (0..RING)
            .filter(|slot| self.ring[*slot].issued && self.ring[*slot].title_frame == observed)
            .min_by_key(|slot| self.serial.wrapping_sub(self.ring[*slot].serial))
    }

    #[cfg(test)]
    fn token_of(&self, observed: Option<u32>) -> Token {
        observed.and_then(|observed| self.slot_of(observed)).map_or(self.current, |slot| self.ring[slot])
    }

    fn previous(&self) -> Token {
        let serial = self.serial.wrapping_sub(1);
        let token = self.ring[usize::from(serial) % RING];
        if token.issued && token.serial == serial { token } else { Token::STOCK }
    }

    fn issue(&mut self, title_frame: u32, inputs: Inputs) -> Token {
        let was = self.current;
        let same_entry = was.issued && was.title_frame == title_frame;
        if !same_entry && was.issued {
            self.judge(usize::from(was.serial) % RING, false);
        }
        if !same_entry {
            let next_serial = self.serial.wrapping_add(1);
            let slot = usize::from(next_serial) % RING;
            if self.ring[slot].issued && self.ring[slot].serial != next_serial {
                self.judge(slot, true);
            }
        }
        let reason = self.decide(inputs);
        let asked = reason == Reason::None;
        if asked != self.asked {
            self.asked = asked;
            self.epoch = self.epoch.wrapping_add(1);
            self.clean_run = 0;
            self.mixed_run = 0;
        }
        let reason = if asked && self.clean_run < self.confirm { Reason::Confirming } else { reason };
        let raw = reason == Reason::None;
        if same_entry && was.raw == raw && was.knobs == self.knobs {
            self.reason = reason;
            if !raw {
                self.last_reason = reason;
            }
            return was;
        }
        if was.raw && !raw && reason != Reason::NotWanted {
            self.count_fall(reason);
        }
        if same_entry {
            let slot = usize::from(was.serial) % RING;
            self.judge(slot, true);
            self.ring[slot] = Token::STOCK;
            self.seen[slot] = Seen::new(self.epoch);
        }
        let next_serial = self.serial.wrapping_add(1);
        let next_slot = usize::from(next_serial) % RING;
        if self.ring[next_slot].issued && self.ring[next_slot].serial != next_serial {
            self.judge(next_slot, true);
        }
        self.serial = next_serial;
        self.frame += 1;
        self.raw_run = if raw { self.raw_run.saturating_add(1) } else { 0 };
        let token = Token { title_frame, serial: self.serial, raw, issued: true, knobs: self.knobs };
        let changed = was.issued && (was.raw != raw || (raw && was.knobs != token.knobs));
        if changed {
            self.counters.transitions += 1;
            self.reset_pending = true;
        }
        if raw {
            self.counters.raw_tokens += 1;
        } else {
            self.counters.stock_tokens += 1;
            self.last_reason = reason;
        }
        self.ring[usize::from(self.serial) % RING] = token;
        self.seen[usize::from(self.serial) % RING] = Seen::new(self.epoch);
        self.current = token;
        self.reason = reason;
        self.frame_tainted = false;
        token
    }

    fn taint(&mut self, taint: Taint) -> bool {
        if !self.current.raw {
            return false;
        }
        let slot = usize::from(self.current.serial) % RING;
        if self.ring[slot] == self.current {
            self.seen[slot].partial = true;
        }
        self.fall_pending.get_or_insert(Reason::Tainted(taint));
        self.reset_pending = true;
        if !self.frame_tainted {
            self.frame_tainted = true;
            self.counters.tainted_frames += 1;
        }
        true
    }

    fn blocked(&self, token: Token) -> bool {
        if !token.issued {
            return false;
        }
        let slot = usize::from(token.serial) % RING;
        self.ring[slot] == token && self.seen[slot].blocked
    }

    fn holds(&self, token: Token) -> bool {
        token.issued && self.ring[usize::from(token.serial) % RING] == token
    }

    fn bind(&mut self, program: u64, observed: u32) -> Token {
        if program_bit(program) == 0 || !self.current.issued {
            return Token::STOCK;
        }
        if program == OPAQUE && self.check_prepass(observed) == TokenCheck::Mismatch {
            return Token::STOCK;
        }
        let Some(slot) = self.slot_of(observed) else {
            self.counters.token_mismatches += 1;
            self.taint(Taint::TokenMismatch);
            return Token::STOCK;
        };
        let token = self.ring[slot];
        self.seen[slot].programs |= program_bit(program);
        if program == OPAQUE {
            self.settle_dither(slot);
        }
        token
    }

    fn bind_unreadable(&mut self, program: u64) -> bool {
        if program_bit(program) == 0 || !self.current.issued {
            return false;
        }
        let slot = usize::from(self.current.serial) % RING;
        self.seen[slot].blocked = true;
        self.counters.unreadable_binds += 1;
        self.taint(Taint::Binding)
    }

    fn bind_dither(&mut self, observed: Option<u32>) -> Token {
        if !self.current.issued {
            return Token::STOCK;
        }
        let Some(observed) = observed else {
            self.bind_unreadable(MATERIAL);
            return Token::STOCK;
        };
        let Some(slot) = self.slot_of(observed) else {
            self.counters.token_mismatches += 1;
            self.taint(Taint::TokenMismatch);
            return Token::STOCK;
        };
        let token = self.ring[slot];
        self.seen[slot].programs |= program_bit(MATERIAL);
        self.dither = Some(Dither { token, sibling: false });
        let _ = self.previous();
        let _ = self.dither_by_guess;
        token
    }

    fn settle_dither(&mut self, slot: usize) {
        let Some(dither) = self.dither.take() else {
            return;
        };
        let frame = self.ring[slot];
        self.seen[slot].programs |= program_bit(MATERIAL);
        if dither.sibling {
            self.seen[slot].siblings |= program_bit(MATERIAL);
        }
        if dither.token.raw != frame.raw {
            self.seen[slot].partial = true;
            self.taint(Taint::Split);
        }
    }

    /// Records a failed DLSS Ray Reconstruction evaluation: the next token
    /// stands down to Stock and the chain dwells before asking again.
    fn note_rr_eval(&mut self, success: bool) {
        if success || !(self.current.raw || self.asked) {
            return;
        }
        self.fall_pending.get_or_insert(Reason::RrRefused);
        self.reset_pending = true;
        if self.current.raw {
            self.counters.raw_frames_without_rr += 1;
        }
    }

    fn bound(&mut self, program: u64, token: Token) {
        if program == MATERIAL {
            if let Some(dither) = self.dither.as_mut().filter(|dither| dither.token == token) {
                dither.sibling = true;
            }
        } else if self.holds(token) {
            self.seen[usize::from(token.serial) % RING].siblings |= program_bit(program);
        }
    }

    fn sight(&mut self, observed: Option<u32>, sight: Sight) -> Token {
        if !self.current.issued {
            return Token::STOCK;
        }
        let slot = match observed {
            Some(observed) => self.slot_of(observed),
            None => Some(usize::from(self.current.serial) % RING),
        };
        let Some(slot) = slot else {
            self.counters.token_mismatches += 1;
            self.taint(Taint::TokenMismatch);
            return Token::STOCK;
        };
        let seen = &mut self.seen[slot];
        match sight {
            Sight::Prepass => seen.prepass = true,
            Sight::Resolve => seen.resolve = true,
            Sight::StockOnly | Sight::SsrVariant => seen.stock_only = true,
            Sight::PartialTrace => seen.partial = true,
            Sight::ComputeForm => seen.compute_form = true,
            Sight::Blocked => seen.blocked = true,
            Sight::Sibling => {}
        }
        self.ring[slot]
    }

    fn check_prepass(&mut self, observed: u32) -> TokenCheck {
        if !self.current.issued {
            return TokenCheck::Match;
        }
        let Some(slot) = self.slot_of(observed) else {
            self.counters.token_mismatches += 1;
            self.taint(Taint::TokenMismatch);
            return TokenCheck::Mismatch;
        };
        self.seen[slot].prepass = true;
        if self.ring[slot] == self.current {
            TokenCheck::Match
        } else {
            self.counters.token_lags += 1;
            TokenCheck::Lagged
        }
    }

    fn frame_of(&self, token: Token) -> u64 {
        self.frame.wrapping_sub(u64::from(self.serial.wrapping_sub(token.serial)))
    }

    fn resolved(&mut self, observed: u32, readable: bool) -> Token {
        let token = self.sight(Some(observed), if readable { Sight::Resolve } else { Sight::Blocked });
        self.consumed = if readable { token.issued.then_some(token) } else { None };
        if token.raw && !readable {
            self.taint(Taint::Binding);
        }
        token
    }

    fn evaluating_token(&self) -> Token {
        let Some(serial) = self.evaluating else {
            return Token::STOCK;
        };
        let token = self.ring[usize::from(serial) % RING];
        if token.issued && token.serial == serial { token } else { Token::STOCK }
    }

    fn begin_eval(&mut self, consumed: Token) -> Eval {
        let reset = std::mem::take(&mut self.reset_pending) || self.reset_in_eval;
        self.reset_in_eval = reset;
        let raw = consumed.raw && self.holds(consumed);
        self.evaluating = raw.then_some(consumed.serial);
        Eval { raw, reset }
    }

    fn evaluated(&mut self, reconstructed: Option<bool>) -> bool {
        let evaluated_raw = self.evaluating.take().is_some_and(|serial| {
            let slot = usize::from(serial) % RING;
            if self.ring[slot].raw && self.ring[slot].serial == serial {
                self.seen[slot].resolve = reconstructed == Some(true);
                true
            } else {
                false
            }
        });
        let own_reset = std::mem::take(&mut self.reset_in_eval);
        if own_reset && reconstructed.is_none() {
            self.reset_pending = true;
        }
        if evaluated_raw && reconstructed != Some(true) {
            self.fall_pending.get_or_insert(Reason::RrRefused);
            self.reset_pending = true;
            if reconstructed == Some(false) {
                self.counters.raw_frames_without_rr += 1;
            }
        }
        !own_reset
    }
}

/// The summarized state read by diagnostics and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub armed: bool,
    pub wanted: bool,
    pub engaged: bool,
    pub reason: Reason,
    pub knobs: Knobs,
    pub title: TitleMode,
}

impl Probe {
    pub const UNARMED: Self = Self {
        armed: false,
        wanted: false,
        engaged: false,
        reason: Reason::NotArmed,
        knobs: Knobs { keep: 0, guides: false, specmv: false },
        title: TitleMode::Hooks,
    };
}

static CHAIN: Mutex<Chain> = Mutex::new(Chain::new());
static ARMED: AtomicBool = AtomicBool::new(false);
static ARM_DECIDED: AtomicBool = AtomicBool::new(false);
static CURRENT: AtomicU64 = AtomicU64::new(0);
static ARM_BITS: AtomicU64 = AtomicU64::new(0);
static WANTED: AtomicU8 = AtomicU8::new(0);
const WANTED_OFF: u8 = 1;
const WANTED_ON: u8 = 2;

fn chain() -> MutexGuard<'static, Chain> {
    CHAIN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether `LARP_RR_RAW` asks for an armed boot (`1` or `arm`).
pub fn requested() -> bool {
    mode() != Mode::Off
}

/// Whether this boot is armed: the flag asked for it and the title-state
/// report was complete.
#[inline]
pub fn armed() -> bool {
    ARMED.load(Relaxed)
}

/// Whether raw programs and passes should be prepared. Before the title arm
/// decision this is true whenever raw was requested; after a refused arm it
/// is false so no raw work is done.
pub fn preparing() -> bool {
    preparing_for(mode(), armed(), ARM_DECIDED.load(Relaxed))
}

fn preparing_for(mode: Mode, armed: bool, decided: bool) -> bool {
    mode != Mode::Off && (armed || !decided)
}

pub fn boot_keep() -> u16 {
    DEFAULT_KEEP
}

fn wanted_at_boot(mode: Mode, title: TitleMode) -> bool {
    match title {
        TitleMode::Hooks => mode == Mode::Wanted,
        TitleMode::Full => false,
        TitleMode::Beer => mode != Mode::Off,
    }
}

fn arm_line(ok: bool, report: ArmReport, siblings: u32, host_pso: u32, reason: &str) -> String {
    format!(
        "LARP_RR_RAW_ARM ok={} sites={:07b} hooks={:02b} title={} siblings={}/5 host_pso={host_pso}/4 reason={}",
        u8::from(ok),
        report.sites & ArmReport::ALL_SITES,
        report.hooks & ArmReport::ALL_HOOKS,
        report.title,
        siblings,
        reason.replace(char::is_whitespace, "_")
    )
}

/// Arms the raw chain for this boot from the title-state report; false
/// leaves every token stock.
pub fn arm(report: ArmReport) -> bool {
    if !requested() {
        return false;
    }
    let armed = report.complete();
    let reason = if armed { "ok" } else { report.reason };
    let wanted = wanted_at_boot(mode(), report.title);
    let knobs = Knobs::BOOT;
    let (siblings, host_pso) = {
        let mut chain = chain();
        chain.title = report.title;
        chain.arm(armed, wanted, knobs);
        (chain.ledger.siblings_made(chain.boot_keep), chain.ledger.host_made())
    };
    ARM_BITS.store(u64::from(report.bits()), Relaxed);
    WANTED.store(if wanted { WANTED_ON } else { WANTED_OFF }, Relaxed);
    ARMED.store(armed, Relaxed);
    ARM_DECIDED.store(true, Relaxed);
    tracing::info!("{}", arm_line(armed, report, siblings, host_pso, reason));
    armed
}

fn inputs() -> Inputs {
    Inputs {
        presents: crate::queue::presented(),
        rr_denoising: crate::dlss::rr_denoising(),
        rr_broken: crate::rr::given_up(),
    }
}

fn issue_with(issue: impl FnOnce(&mut Chain, Inputs) -> Option<Token>) -> bool {
    let inputs = inputs();
    let (token, asked, wanted) = {
        let mut chain = chain();
        let token = issue(&mut chain, inputs);
        (token, chain.asked, chain.wanted)
    };
    if let Some(token) = token {
        CURRENT.store(token.pack(), Relaxed);
        super::trace_issue(token, asked, wanted);
    }
    WANTED.store(if wanted { WANTED_ON } else { WANTED_OFF }, Relaxed);
    asked
}

/// Decides the title frame that publishes this reflection frame counter;
/// true asks the title for the raw state, which the frame token follows only
/// after `CONFIRM_FRAMES` clean frames were seen in it.
pub fn issue_token(title_frame: u32) -> bool {
    if !armed() {
        return false;
    }
    issue_with(|chain, inputs| Some(chain.issue(title_frame, inputs)))
}

/// The decision the last `issue_token` returned and how often it changed.
pub fn decision() -> (bool, u64) {
    if !armed() {
        return (false, 0);
    }
    let chain = chain();
    (chain.asked, chain.epoch)
}

/// Whether raw is wanted right now.
pub fn wanted() -> bool {
    match WANTED.load(Relaxed) {
        WANTED_ON => true,
        WANTED_OFF => false,
        _ => mode() == Mode::Wanted,
    }
}

/// The token of the frame being recorded; stock on an unarmed boot.
#[inline]
pub fn frame_token() -> Token {
    if !armed() {
        return Token::STOCK;
    }
    Token::unpack(CURRENT.load(Relaxed))
}

/// Records how making the raw program of `hash` went; one refusal keeps the
/// boot stock. `keep` distinguishes cull masks.
pub fn note_sibling(hash: u64, keep: u16, result: SiblingResult) {
    if !preparing() {
        return;
    }
    if hash == CULL {
        tracing::info!("LARP_RR_RAW_SIBLING hash={hash:016x} keep={keep:03x} result={}", Shown(result));
    } else {
        tracing::info!("LARP_RR_RAW_SIBLING hash={hash:016x} result={}", Shown(result));
    }
    let mut chain = chain();
    let boot_keep = chain.boot_keep;
    chain.ledger.sibling(hash, keep, boot_keep, result);
    let readiness = chain.ledger.readiness(boot_keep);
    let siblings = chain.ledger.siblings_made(boot_keep);
    let host_pso = chain.ledger.host_made();
    let report = ArmReport::from_bits(ARM_BITS.load(Relaxed) as u32);
    tracing::info!(
        "{}",
        arm_line(
            readiness == Reason::None,
            report,
            siblings,
            host_pso,
            if readiness == Reason::None { "ok".to_owned() } else { readiness.to_string() }.as_str()
        )
    );
}

/// Records whether a raw host pass pipeline was made; a failure keeps the boot stock.
pub fn note_host_pso(pass: HostPass, made: bool) {
    if !preparing() {
        return;
    }
    let mut chain = chain();
    chain.ledger.host(pass, made);
    let readiness = chain.ledger.readiness(chain.boot_keep);
    let siblings = chain.ledger.siblings_made(chain.boot_keep);
    let host_pso = chain.ledger.host_made();
    let report = ArmReport::from_bits(ARM_BITS.load(Relaxed) as u32);
    tracing::info!(
        "{}",
        arm_line(
            readiness == Reason::None,
            report,
            siblings,
            host_pso,
            if readiness == Reason::None { "ok".to_owned() } else { readiness.to_string() }.as_str()
        )
    );
}

/// Records that a raw sibling program bound under `token` for the row of the
/// present that shows it.
pub fn note_bound(program: u64, token: Token) {
    if !armed() {
        return;
    }
    chain().bound(program, token);
}

/// The token one of the five raw programs binds under, found from the frame
/// value in its constants. A value that cannot be read binds stock, is
/// counted, and taints a raw frame.
pub fn bind(program: u64, observed: Option<u32>) -> Token {
    if !armed() {
        return Token::STOCK;
    }
    let Some(observed) = observed else {
        static MISSING: AtomicU64 = AtomicU64::new(0);
        let n = MISSING.fetch_add(1, Relaxed) + 1;
        if n <= 32 || n % 300 == 0 {
            tracing::warn!(n, program = format_args!("{program:016x}"), "LARP_RR_RAW_BIND observed_missing");
        }
        let tainted = chain().bind_unreadable(program);
        if tainted {
            tracing::warn!(program = format_args!("{program:016x}"), "LARP_RR_RAW_TAINT kind=binding stage=bind");
        }
        return Token::STOCK;
    };
    let mut chain = chain();
    let before = chain.counters.token_mismatches;
    let token = chain.bind(program, observed);
    if chain.counters.token_mismatches != before {
        tracing::warn!(observed = format_args!("{observed:#x}"), "LARP_RR_RAW_TAINT kind=token_mismatch");
    }
    static BOUND: AtomicU64 = AtomicU64::new(0);
    let n = BOUND.fetch_add(1, Relaxed) + 1;
    if n <= 32 || n % 300 == 0 {
        let slot = usize::from(token.serial) % RING;
        tracing::info!(n, program = format_args!("{program:016x}"), observed = format_args!("{observed:#x}"),
            raw = token.raw, seen = ?chain.seen[slot], "LARP_RR_RAW_BIND observed");
    }
    token
}

/// The token the material-mask program binds under, keyed by its frame
/// value. It never guesses another frame's token.
pub fn bind_dither(observed: Option<u32>) -> Token {
    if !armed() {
        return Token::STOCK;
    }
    if observed.is_none() {
        static MISSING: AtomicU64 = AtomicU64::new(0);
        let n = MISSING.fetch_add(1, Relaxed) + 1;
        if n <= 12 || n % 300 == 0 {
            tracing::warn!(n, "LARP_RR_RAW_DITHER observed_missing");
        }
    }
    chain().bind_dither(observed)
}

/// The token of the frame with this title reflection-frame value, if it is
/// still in the ring; stock otherwise.
pub fn token_of(observed: Option<u32>) -> Token {
    if !armed() {
        return Token::STOCK;
    }
    let chain = chain();
    observed
        .and_then(|observed| chain.slot_of(observed))
        .map_or(Token::STOCK, |slot| chain.ring[slot])
}

pub fn note_sight(observed: Option<u32>, sight: Sight) -> Token {
    if !armed() {
        return Token::STOCK;
    }
    chain().sight(observed, sight)
}

pub fn check_prepass(observed: u32) -> TokenCheck {
    if !armed() {
        return TokenCheck::Match;
    }
    chain().check_prepass(observed)
}

pub fn resolved(observed: u32, readable: bool) -> Token {
    if !armed() {
        return Token::STOCK;
    }
    let token = chain().resolved(observed, readable);
    if token.raw && !readable {
        tracing::warn!(observed, "LARP_RR_RAW_TAINT kind=binding stage=resolve");
    }
    token
}

/// Whether the chain still holds this token and its resolve failed. A blocked
/// token's late prepass must never be paired with a later frame's resolve.
pub fn blocked(token: Token) -> bool {
    armed() && chain().blocked(token)
}

/// Reports the raw evaluate begin; stock on an unarmed boot.
pub fn begin_eval(reconstruction_capable: bool) -> Eval {
    if !armed() {
        return Eval::STOCK;
    }
    let mut chain = chain();
    let consumed = chain.consumed.take().unwrap_or(Token::STOCK);
    if !reconstruction_capable {
        return Eval::STOCK;
    }
    chain.begin_eval(consumed)
}

/// Reports how the evaluate ended; false means the result must not count as
/// an RR fallback.
pub fn evaluated(reconstructed: Option<bool>) -> bool {
    if !armed() {
        return true;
    }
    chain().evaluated(reconstructed)
}

/// Reports one DLSS Ray Reconstruction evaluation result to the raw chain:
/// a failed evaluation makes the next token stand down to Stock, even before
/// the sustained-fallback denoiser tracker reacts.
pub fn note_rr_eval(success: bool) {
    if !armed() {
        return;
    }
    chain().note_rr_eval(success);
}

/// Marks the current raw frame tainted; a stock frame is unaffected.
pub fn taint(taint: Taint) -> bool {
    if !armed() {
        return false;
    }
    let tainted = chain().taint(taint);
    if tainted {
        tracing::warn!("LARP_RR_RAW_TAINT kind={taint}");
    }
    tainted
}

fn stock_only() -> &'static [u64] {
    static LIST: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let asked = std::env::var("LARP_RR_RAW_STOCK_ONLY").ok();
        let list = amend_stock_only(&STOCK_ONLY, asked.as_deref().unwrap_or_default()).unwrap_or_else(|word| {
            tracing::warn!(%word, "LARP_RR_RAW_STOCK_ONLY_REFUSED");
            STOCK_ONLY.to_vec()
        });
        let shown: Vec<String> = list.iter().map(|hash| format!("{hash:016x}")).collect();
        tracing::info!("LARP_RR_RAW_STOCK_ONLY n={} list={}", list.len(), shown.join(","));
        list
    })
}

/// What the program with this hash means to the raw chain; none on an unarmed
/// boot and for every program the chain does not know.
#[inline]
pub fn role_of(program: u64) -> Option<Role> {
    if !armed() {
        return None;
    }
    role_in(program, stock_only())
}

/// The raw token of the evaluate begun last; stock when that evaluate is not raw.
pub fn evaluating() -> Token {
    if !armed() {
        return Token::STOCK;
    }
    chain().evaluating_token()
}

/// Forgets the resolve of a frame whose constants could not be read.
pub(crate) fn forget_resolve() {
    chain().consumed = None;
}

static ENERGY_NOTED: AtomicU64 = AtomicU64::new(0);
static LAYER_NOTED: AtomicU64 = AtomicU64::new(0);
static HIT_NOTED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn note_energy() {
    if armed() {
        let n = ENERGY_NOTED.fetch_add(1, Relaxed) + 1;
        if n <= 3 || n % 300 == 0 {
            tracing::info!(n, "LARP_RR_RAW_PASS pass=energy");
        }
    }
}

pub(crate) fn note_layer(water: bool) {
    if armed() {
        let n = LAYER_NOTED.fetch_add(1, Relaxed) + 1;
        if n <= 6 || n % 300 == 0 {
            tracing::info!(n, water, "LARP_RR_RAW_PASS pass=layer");
        }
    }
}

pub(crate) fn note_hit_bound(bound: bool) {
    if armed() {
        let n = HIT_NOTED.fetch_add(1, Relaxed) + 1;
        if n <= 3 || n % 300 == 0 {
            tracing::info!(n, hit_bound = bound, "LARP_RR_RAW_GUIDE");
        }
    }
}

pub fn frame_of(token: Token) -> u64 {
    if !armed() || !token.issued {
        return 0;
    }
    chain().frame_of(token)
}

pub fn probe() -> Probe {
    if !armed() {
        return Probe::UNARMED;
    }
    let chain = chain();
    let token = chain.current;
    let reason = if token.raw { Reason::None } else { chain.reason };
    Probe {
        armed: chain.armed,
        wanted: chain.wanted,
        engaged: token.raw,
        reason,
        knobs: token.knobs,
        title: chain.title,
    }
}

pub fn counters() -> Counters {
    chain().counters
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEADY: Inputs = Inputs { presents: 0, rr_denoising: true, rr_broken: false };

    fn at(presents: u64) -> Inputs {
        Inputs { presents, ..STEADY }
    }

    fn ready_ledger(chain: &mut Chain) {
        let keep = chain.boot_keep;
        for pass in HostPass::ALL {
            chain.ledger.host(pass, true);
        }
        for hash in PROGRAMS {
            chain.ledger.sibling(hash, keep, keep, Ok(()));
        }
    }

    fn armed_chain(wanted: bool, confirm: u32) -> Chain {
        let mut chain = Chain::new();
        chain.arm(true, wanted, Knobs::BOOT);
        chain.confirm = confirm;
        chain
    }

    #[test]
    fn raw_program_set_matches_the_translator_set() {
        assert_eq!(PROGRAMS, larp_shader::emit::RR_RAW);
        assert_eq!(program_bit(OPAQUE), 1);
        assert_eq!(program_bit(MATERIAL), 1 << 4);
        assert_eq!(program_bit(0x4031_c6c0_5fa7_ec48), 0);
    }

    #[test]
    fn flag_parses_only_wanted_or_arm() {
        assert_eq!(parse_mode(None), Mode::Off);
        assert_eq!(parse_mode(Some("")), Mode::Off);
        assert_eq!(parse_mode(Some("0")), Mode::Off);
        assert_eq!(parse_mode(Some("1")), Mode::Wanted);
        assert_eq!(parse_mode(Some(" ARM ")), Mode::Arm);
        assert_eq!(parse_mode(Some("on")), Mode::Off);
    }

    #[test]
    fn feature_policy_blocks_unavailable_raw_requests() {
        if !crate::feature_policy::RAW_REFLECTIONS_AVAILABLE {
            assert_eq!(effective_mode(Some("1")), Mode::Off);
            assert_eq!(effective_mode(Some("arm")), Mode::Off);
        }
    }

    #[test]
    fn token_packs_and_unpacks_every_field() {
        let token = Token {
            title_frame: 0x1234_5678,
            serial: 0x9abc,
            raw: true,
            issued: true,
            knobs: Knobs { keep: 0x744, guides: true, specmv: true },
        };
        assert_eq!(Token::unpack(token.pack()), token);
        assert_eq!(Token::unpack(Token::STOCK.pack()), Token::STOCK);
        assert_eq!(
            Token::unpack(Token { knobs: Knobs { keep: 0x8444, ..token.knobs }, ..token }.pack()).knobs.keep,
            0x444
        );
    }

    #[test]
    fn refused_or_pending_sibling_keeps_every_token_stock() {
        let mut chain = armed_chain(true, 0);
        for pass in HostPass::ALL {
            chain.ledger.host(pass, true);
        }
        // Only OPAQUE/MATERIAL made: WATER/WATER_SSR/CULL missing stays pending.
        for hash in [OPAQUE, MATERIAL] {
            chain.ledger.sibling(hash, DEFAULT_KEEP, DEFAULT_KEEP, Ok(()));
        }
        let token = chain.issue(10, STEADY);
        assert!(!token.raw);
        assert_eq!(chain.reason, Reason::SiblingPending);
        assert_eq!(chain.counters.raw_tokens, 0);
        // One required variant refused walks the whole frame back to Stock.
        chain.ledger.sibling(WATER, DEFAULT_KEEP, DEFAULT_KEEP, Err(Refusal::PsoRefused));
        for frame in 11..14u32 {
            let token = chain.issue(frame, STEADY);
            assert!(!token.raw, "frame {frame}");
            assert!(!chain.bind(OPAQUE, frame).raw);
            assert!(!chain.bind(MATERIAL, frame).raw);
            assert!(!chain.bind_dither(Some(frame)).raw);
        }
        assert_eq!(chain.counters.raw_tokens, 0);
        assert!(matches!(
            chain.reason,
            Reason::NotReady(Piece::Sibling(hash, Refusal::PsoRefused)) if hash == WATER
        ));
    }

    fn complete_frame(chain: &mut Chain, frame: u32) {
        chain.bind(OPAQUE, frame);
        chain.resolved(frame, true);
    }

    /// Drives stock confirmation (and any scheduled dwell) until the chain
    /// issues a raw token. Every stock frame has both observed passes.
    fn issue_confirmed_raw(chain: &mut Chain, frame: &mut u32, present: &mut u64) -> Token {
        if let Some(until) = chain.dwell_until {
            *present = until;
        }
        let mut confirming = 0u32;
        loop {
            let title = *frame;
            *frame += 1;
            let token = chain.issue(title, at(*present));
            *present += 1;
            if token.raw {
                return token;
            }
            assert_eq!(
                chain.reason,
                Reason::Confirming,
                "raw did not resume; reason={:?}",
                chain.reason
            );
            complete_frame(chain, title);
            confirming += 1;
            assert!(confirming <= CONFIRM_FRAMES, "raw did not resume after confirmation");
        }
    }

    /// Completes a raw run of exactly `len` distinct tokens (the first already
    /// issued) and returns the final raw token, with every completed raw token
    /// carrying observed prepass and resolve evidence.
    fn issue_raw_run(
        chain: &mut Chain,
        frame: &mut u32,
        present: &mut u64,
        first: Token,
        len: u32,
    ) -> Token {
        assert!(first.raw, "run did not start raw: {:?}", chain.reason);
        let mut token = first;
        for _ in 1..len {
            complete_frame(chain, token.title_frame);
            let title = *frame;
            *frame += 1;
            token = chain.issue(title, at(*present));
            *present += 1;
            assert!(token.raw, "raw run ended early: {:?}", chain.reason);
        }
        assert_eq!(chain.raw_run, len);
        token
    }

    /// Completes `len` raw tokens (the first already issued), then forces the
    /// final raw token's resolve to fail binding and issues the stock successor.
    fn finish_run_with_binding_taint(
        chain: &mut Chain,
        frame: &mut u32,
        present: &mut u64,
        first: Token,
        len: u32,
    ) {
        let token = issue_raw_run(chain, frame, present, first, len);
        // The prepass was observed; this raw token's resolve cannot obtain its
        // rays, so its binding is tainted and the next frame must stand down.
        chain.bind(OPAQUE, token.title_frame);
        chain.resolved(token.title_frame, false);
        assert!(chain.frame_tainted);
        let title = *frame;
        *frame += 1;
        let fall = chain.issue(title, at(*present));
        *present += 1;
        assert!(!fall.raw);
        assert_eq!(chain.reason, Reason::Tainted(Taint::Binding));
    }

    fn run_length_sequence(lengths: &[u32]) -> (Chain, Vec<u32>, u32, u64) {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let mut first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        let mut strikes = Vec::new();
        for (index, &len) in lengths.iter().enumerate() {
            if index > 0 {
                first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
                assert!(first.raw, "recovery failed before run {index}: {:?}", chain.reason);
            }
            finish_run_with_binding_taint(&mut chain, &mut frame, &mut present, first, len);
            strikes.push(chain.short_falls);
        }
        (chain, strikes, frame, present)
    }

    #[test]
    fn settled_raw_runs_reset_short_fall_strikes_and_keep_recovering() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        for run in 0..SHORT_FALLS + 2 {
            let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
            finish_run_with_binding_taint(&mut chain, &mut frame, &mut present, first, SETTLE_TOKENS);
            assert_eq!(
                chain.short_falls, 1,
                "a settled raw run of {SETTLE_TOKENS} tokens must restart the short-fall count (run {run})"
            );
        }
        let back = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(back.raw, "settled raw runs must keep recovering, reason={:?}", chain.reason);
        assert_eq!(chain.reason, Reason::None);
    }

    #[test]
    fn two_short_runs_recover_and_a_third_stands_down_with_its_reason() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let short = SETTLE_TOKENS - 1;
        let mut first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        for run in 1..=2u32 {
            finish_run_with_binding_taint(&mut chain, &mut frame, &mut present, first, short);
            assert_eq!(chain.short_falls, run, "short fall {run}");
            assert_eq!(chain.counters.falls, u64::from(run));
            // Valid inputs and confirmation recover after dwell.
            first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
            assert!(first.raw, "two short runs must still recover");
        }
        // The third genuinely short run exhausts SHORT_FALLS.
        finish_run_with_binding_taint(&mut chain, &mut frame, &mut present, first, short);
        assert_eq!(chain.short_falls, SHORT_FALLS);
        assert_eq!(chain.counters.falls, u64::from(SHORT_FALLS));
        let recovered_present = chain.dwell_until.expect("dwell after fall");
        present = recovered_present;
        let title = frame;
        frame += 1;
        let blocked = chain.issue(title, at(present));
        assert!(!blocked.raw);
        assert!(!chain.asked, "a refused ledger must not ask the title for raw");
        assert_eq!(
            chain.reason,
            Reason::NotReady(Piece::Refusing(Taint::Binding)),
            "three short runs must stand down with the first refusal piece"
        );
        // It stays stock for later frames.
        present += DWELL_PRESENTS;
        let title = frame;
        let _ = title;
        assert!(!chain.issue(frame, at(present)).raw);
        assert_eq!(chain.reason, Reason::NotReady(Piece::Refusing(Taint::Binding)));
    }

    #[test]
    fn settled_boundary_lengths_and_streak_restart_are_exact() {
        // With a prior short-short streak (strikes 1, 2), a third short run
        // stands down, while a settled run restarts the streak at 1.
        let (short, strikes, _, _) = run_length_sequence(&[1, 1, SETTLE_TOKENS - 1]);
        assert_eq!(strikes, [1, 2, 3], "SETTLE_TOKENS - 1 must count as short");
        assert_eq!(short.short_falls, SHORT_FALLS);
        assert_eq!(short.ledger.refused, Some(Piece::Refusing(Taint::Binding)));
        let (_, strikes, _, _) = run_length_sequence(&[1, 1, SETTLE_TOKENS]);
        assert_eq!(strikes, [1, 2, 1], "exactly SETTLE_TOKENS settles the previous short streak");
        let (_, strikes, _, _) = run_length_sequence(&[1, 1, SETTLE_TOKENS + 1]);
        assert_eq!(strikes, [1, 2, 1], "SETTLE_TOKENS + 1 settles the previous short streak");
        // short - short - settled - short: the streak restarts at the settled run.
        let (mut chain, strikes, mut frame, mut present) = run_length_sequence(&[1, 1, SETTLE_TOKENS, 1]);
        assert_eq!(strikes, [1, 2, 1, 2], "settled run must restart the short streak");
        let back = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(back.raw, "streak restart must leave room for recovery: {:?}", chain.reason);
    }

    #[test]
    fn repeated_issue_for_one_entry_does_not_extend_the_run() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        let raw_tokens = chain.counters.raw_tokens;
        for _ in 0..4 {
            let again = chain.issue(first.title_frame, at(present));
            assert_eq!(again, first);
            assert_eq!(chain.raw_run, 1);
            assert_eq!(chain.counters.raw_tokens, raw_tokens);
        }
        finish_run_with_binding_taint(&mut chain, &mut frame, &mut present, first, SETTLE_TOKENS);
        // The initial raw token plus seven successors: distinct issued tokens.
        assert_eq!(chain.counters.raw_tokens, raw_tokens + u64::from(SETTLE_TOKENS - 1));
        assert_eq!(chain.short_falls, 1);
    }

    #[test]
    fn duplicate_failure_notifications_spend_one_strike_and_keep_the_first_reason() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        let last = issue_raw_run(&mut chain, &mut frame, &mut present, first, SETTLE_TOKENS);
        assert_eq!(chain.raw_run, SETTLE_TOKENS);
        chain.bind(OPAQUE, last.title_frame);
        chain.resolved(last.title_frame, false);
        assert_eq!(chain.fall_pending, Some(Reason::Tainted(Taint::Binding)));
        assert!(chain.reset_pending);
        let (falls, tainted) = (chain.counters.falls, chain.counters.tainted_frames);
        // Duplicate and unrelated notifications for the same raw frame.
        chain.resolved(last.title_frame, false);
        chain.taint(Taint::Refused("later"));
        chain.note_rr_eval(false);
        assert_eq!(chain.fall_pending, Some(Reason::Tainted(Taint::Binding)), "first cause kept");
        assert_eq!(chain.counters.tainted_frames, tainted);
        assert_eq!(chain.counters.falls, falls);
        assert!(chain.reset_pending, "required reset must not be lost");
        assert_eq!(chain.raw_run, SETTLE_TOKENS, "notifications must not erase the pre-fall length");
        let fall = chain.issue(frame, at(present));
        assert!(!fall.raw);
        assert_eq!(chain.reason, Reason::Tainted(Taint::Binding));
        assert_eq!(chain.counters.falls, falls + 1, "one fall for the one event");
        assert_eq!(chain.short_falls, 1, "the settled run resets the streak through one fall");
        assert!(chain.reset_pending);
    }

    #[test]
    fn lagged_failure_when_another_token_is_current_spends_one_strike() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        chain.bind(OPAQUE, first.title_frame);
        let title = frame;
        frame += 1;
        let current = chain.issue(title, at(present));
        present += 1;
        assert!(current.raw);
        // The earlier token's resolve fails while the newer token is current.
        chain.resolved(first.title_frame, false);
        assert_eq!(chain.fall_pending, Some(Reason::Tainted(Taint::Binding)));
        assert_eq!(chain.counters.tainted_frames, 1);
        let (falls, tainted) = (chain.counters.falls, chain.counters.tainted_frames);
        let title = frame;
        frame += 1;
        let fall = chain.issue(title, at(present));
        present += 1;
        assert!(!fall.raw);
        assert_eq!(chain.reason, Reason::Tainted(Taint::Binding));
        assert_eq!(chain.counters.falls, falls + 1);
        assert_eq!(chain.counters.tainted_frames, tainted, "the failed token was already counted");
        assert!(!chain.frame_tainted, "the stock successor has its own clean taint state");
        // A repeated late notification while on stock spends nothing more.
        chain.resolved(first.title_frame, false);
        assert_eq!(chain.fall_pending, None);
        let during_dwell = chain.issue(frame, at(present));
        assert!(!during_dwell.raw);
        assert_eq!(chain.reason, Reason::Dwell);
        assert_eq!(chain.counters.falls, falls + 1);
    }

    #[test]
    fn unsupported_and_backend_paths_keep_their_own_refusals() {
        // Missing shader sibling.
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let keep = chain.boot_keep;
        chain.ledger.sibling(WATER, keep, keep, Err(Refusal::PsoRefused));
        assert!(!chain.issue(1, at(0)).raw);
        assert!(!chain.asked);
        assert_eq!(chain.reason, Reason::NotReady(Piece::Sibling(WATER, Refusal::PsoRefused)));

        // Missing host PSO.
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        chain.ledger.host(HostPass::Distance, false);
        assert!(!chain.issue(1, at(0)).raw);
        assert!(!chain.asked);
        assert_eq!(chain.reason, Reason::NotReady(Piece::HostPso(HostPass::Distance)));

        // Stock-only probe sighting must still taint as TitleDisobeyed.
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let token = chain.issue(1, STEADY);
        assert!(token.raw);
        complete_frame(&mut chain, 1);
        assert_eq!(chain.sight(Some(1), Sight::StockOnly), token);
        assert!(!chain.issue(2, at(1)).raw);
        assert_eq!(chain.reason, Reason::Tainted(Taint::TitleDisobeyed));

        // Temporary RR loss returns to stock and later recovers after dwell/confirm.
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(first.raw);
        let title = frame;
        frame += 1;
        let lost = chain.issue(title, Inputs { presents: present, rr_denoising: false, rr_broken: false });
        present += 1;
        assert!(!lost.raw);
        assert!(!chain.asked);
        assert_eq!(chain.reason, Reason::RrNotDenoising);
        let back = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(back.raw, "temporary RR loss must recover");
        assert_eq!(chain.reason, Reason::None);

        // Permanent backend failure latches stock.
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(first.raw);
        let title = frame;
        frame += 1;
        let broken = chain.issue(title, Inputs { presents: present, rr_denoising: true, rr_broken: true });
        present += 1;
        assert!(!broken.raw);
        assert!(!chain.asked);
        assert_eq!(chain.reason, Reason::RrBroken);
        for _ in 0..100 {
            let title = frame;
            frame += 1;
            let later = chain.issue(title, at(present));
            present += 1;
            assert!(!later.raw);
            assert_eq!(chain.reason, Reason::RrBroken);
        }
    }

    #[test]
    fn failed_rr_evaluation_preserves_the_run_until_issue_classifies_it() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let (mut frame, mut present) = (1u32, 0u64);
        let first = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        let last = issue_raw_run(&mut chain, &mut frame, &mut present, first, SETTLE_TOKENS);
        complete_frame(&mut chain, last.title_frame);
        chain.note_rr_eval(false);
        assert_eq!(chain.raw_run, SETTLE_TOKENS, "failed evaluation must not erase the pre-fall run length");
        assert_eq!(chain.fall_pending, Some(Reason::RrRefused));
        let title = frame;
        frame += 1;
        let fall = chain.issue(title, at(present));
        present += 1;
        assert!(!fall.raw);
        assert_eq!(chain.reason, Reason::RrRefused);
        assert_eq!(chain.counters.falls, 1);
        assert_eq!(chain.short_falls, 0, "RrRefused is not a binding short fall");
        assert_eq!(chain.raw_run, 0, "the stock transition resets the run");
        let back = issue_confirmed_raw(&mut chain, &mut frame, &mut present);
        assert!(back.raw, "failed RR evaluation recovers after dwell/confirm");
        assert_eq!(chain.reason, Reason::None);
    }

    #[test]
    fn empty_and_incomplete_entries_cannot_confirm_raw() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        for frame in 1..=40 {
            assert!(!chain.issue(frame, STEADY).raw);
        }
        assert_eq!(chain.mixed_run, 0);
        chain.bind(OPAQUE, 40);
        assert!(!chain.issue(41, STEADY).raw);
        chain.resolved(41, true);
        for frame in 42..45 {
            assert!(!chain.issue(frame, STEADY).raw);
            complete_frame(&mut chain, frame);
        }
        assert!(chain.issue(45, STEADY).raw);
    }

    #[test]
    fn raw_token_judgment_waits_for_worker_passes_or_slot_reuse() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let first = chain.issue(10, STEADY);
        assert!(first.raw);
        let slot = usize::from(first.serial) % RING;
        chain.bind(OPAQUE, 10);
        assert!(chain.seen[slot].prepass);
        // The next frame is issued before the worker records RESOLVE.
        let second = chain.issue(11, at(1));
        assert!(second.raw);
        assert!(!chain.seen[slot].judged, "incomplete raw token is not judged yet");
        assert_eq!(chain.fall_pending, None);
        chain.resolved(10, true);
        chain.judge(slot, true);
        assert!(chain.seen[slot].judged);
        assert_eq!(chain.fall_pending, None, "completed clean raw token passes judgment");

        // An incomplete raw token forced out by slot reuse is still rejected.
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let token = chain.issue(1, STEADY);
        assert!(token.raw);
        let slot = usize::from(token.serial) % RING;
        chain.bind(OPAQUE, 1);
        chain.judge(slot, false);
        assert!(!chain.seen[slot].judged);
        assert_eq!(chain.fall_pending, None);
        chain.judge(slot, true);
        assert!(chain.seen[slot].judged);
        assert!(matches!(chain.fall_pending, Some(Reason::Tainted(Taint::TitleDisobeyed))));
    }

    #[test]
    fn all_five_siblings_allow_raw_after_three_clean_asked_frames() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let mut seen_stock = 0;
        let mut raw_at = None;
        for frame in 1..=8u32 {
            let token = chain.issue(frame, at(u64::from(frame)));
            if token.raw {
                raw_at = Some(frame);
                break;
            }
            seen_stock += 1;
            complete_frame(&mut chain, frame);
            assert_eq!(chain.reason, Reason::Confirming);
        }
        assert_eq!(seen_stock, 3, "three clean asked frames stay stock");
        assert_eq!(raw_at, Some(4));
        assert_eq!(chain.counters.raw_tokens, 1);
        assert_eq!(chain.token_of(Some(3)).raw, false);
        assert_eq!(chain.token_of(Some(4)).raw, true);
    }

    #[test]
    fn repeated_entry_is_the_same_frame_until_rr_loss() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let first = chain.issue(42, STEADY);
        assert!(first.raw);
        assert_eq!(chain.issue(42, STEADY), first);
        let lost = chain.issue(42, Inputs { rr_denoising: false, ..STEADY });
        assert!(!lost.raw);
        assert_ne!(lost.serial, first.serial);
        assert_eq!(chain.reason, Reason::RrNotDenoising);
    }

    #[test]
    fn raw_loss_dwells_then_recovers_after_confirmation() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let mut raw_frame = 0;
        for frame in 1..=6u32 {
            let token = chain.issue(frame, at(u64::from(frame)));
            if token.raw {
                raw_frame = frame;
                break;
            }
            complete_frame(&mut chain, frame);
        }
        assert_eq!(raw_frame, 4);
        // RR stops denoising: that frame takes Stock and automatic fall dwells.
        let lost = chain.issue(5, Inputs { presents: 10, rr_denoising: false, rr_broken: false });
        assert!(!lost.raw);
        assert_eq!(chain.reason, Reason::RrNotDenoising);
        // RR is healthy again, but the dwell holds stock until 120 presents.
        let held = chain.issue(6, at(11));
        assert!(!held.raw);
        assert_eq!(chain.reason, Reason::Dwell);
        let held = chain.issue(7, at(129));
        assert!(!held.raw);
        assert_eq!(chain.reason, Reason::Dwell);
        // The dwell ends at 130 presents; three clean asked frames later raw returns.
        let ask = chain.issue(8, at(130));
        assert!(!ask.raw);
        assert_eq!(chain.reason, Reason::Confirming);
        complete_frame(&mut chain, 8);
        assert!(!chain.issue(9, at(131)).raw);
        complete_frame(&mut chain, 9);
        assert!(!chain.issue(10, at(132)).raw);
        complete_frame(&mut chain, 10);
        let back = chain.issue(11, at(133));
        assert!(back.raw, "raw recovers after dwell and confirmation");
        assert_eq!(chain.counters.falls, 1);
    }

    #[test]
    fn permanent_rr_backend_loss_latches_stock_for_the_boot() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        assert!(chain.issue(1, STEADY).raw);
        let broken = chain.issue(2, Inputs { rr_broken: true, ..STEADY });
        assert!(!broken.raw);
        assert_eq!(chain.reason, Reason::RrBroken);
        // Even after the RR backend reports healthy again, broken latches.
        for frame in 3..8u32 {
            let token = chain.issue(frame, STEADY);
            assert!(!token.raw, "frame {frame}");
            assert_eq!(chain.reason, Reason::RrBroken);
        }
    }

    #[test]
    fn taint_stands_the_next_frame_down_and_partial_binds_stay_stock() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        assert!(chain.issue(1, STEADY).raw);
        assert!(chain.bind(OPAQUE, 1).raw);
        chain.bound(OPAQUE, chain.current);
        assert!(chain.taint(Taint::Refused("energy missing")));
        let next = chain.issue(2, at(1));
        assert!(!next.raw);
        assert!(matches!(chain.reason, Reason::Tainted(Taint::Refused("energy missing"))));
        // The material program still resolves to the stock token of frame 2.
        assert_eq!(chain.bind(MATERIAL, 2), next);
        assert!(!next.raw);
    }

    #[test]
    fn missing_frame_value_binds_stock_and_taints_only_raw_frames() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        assert!(chain.issue(1, STEADY).raw);
        // A raw frame's unreadable frame value binds stock and taints it.
        assert!(chain.bind_unreadable(OPAQUE));
        assert_eq!(chain.counters.unreadable_binds, 1);
        // On a stock chain, unreadable binds are counted but never taint.
        let mut stock = armed_chain(true, 0);
        stock.ledger.sibling(OPAQUE, DEFAULT_KEEP, DEFAULT_KEEP, Err(Refusal::NoDxil));
        assert!(!stock.issue(1, STEADY).raw);
        assert!(!stock.bind_unreadable(OPAQUE));
        assert_eq!(stock.counters.unreadable_binds, 1);
        assert!(!stock.current.raw);
    }

    #[test]
    fn ring_keeps_the_last_four_tokens_by_title_frame() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        for frame in 1..=6u32 {
            chain.issue(frame, at(u64::from(frame)));
        }
        for frame in 1..=2u32 {
            assert_eq!(chain.slot_of(frame), None, "stale frame {frame}");
        }
        for frame in 3..=6u32 {
            let token = chain.token_of(Some(frame));
            assert!(token.issued, "frame {frame}");
            assert_eq!(token.title_frame, frame);
            assert!(token.raw);
        }
        let current = chain.current;
        assert_eq!(chain.frame_of(current), 6);
        assert_eq!(chain.frame_of(chain.token_of(Some(3))), 3);
    }

    #[test]
    fn prepass_lag_is_not_a_mismatch_and_stale_value_is() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        for frame in 1..=5u32 {
            chain.issue(frame, at(u64::from(frame)));
        }
        assert_eq!(chain.check_prepass(5), TokenCheck::Match);
        assert_eq!(chain.check_prepass(4), TokenCheck::Lagged);
        let before = chain.counters.token_lags;
        assert_eq!(chain.check_prepass(1), TokenCheck::Mismatch);
        assert_eq!(chain.counters.token_lags, before);
        assert_eq!(chain.counters.token_mismatches, 1);
    }

    #[test]
    fn resolved_and_evaluated_report_failed_raw_evaluation() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let token = chain.issue(1, STEADY);
        assert!(token.raw);
        assert_eq!(chain.resolved(1, true), token);
        let eval = chain.begin_eval(token);
        assert!(eval.raw);
        // A failed reconstruction reports the token as fallen back, not as
        // an error in the evaluator itself.
        assert!(chain.evaluated(Some(false)));
        let next = chain.issue(2, at(1));
        assert!(!next.raw);
        assert_eq!(chain.reason, Reason::RrRefused);
    }

    #[test]
    fn bind_dither_never_guesses_a_raw_frame_when_value_is_missing() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let frame1 = chain.issue(1, STEADY);
        assert!(frame1.raw);
        assert_eq!(chain.bind_dither(Some(999)), Token::STOCK);
        assert_eq!(chain.bind_dither(None), Token::STOCK);
        assert_eq!(chain.bind_dither(Some(1)), frame1);
        chain.bound(MATERIAL, frame1);
        let next = chain.issue(2, at(1));
        assert!(!next.raw);
    }

    #[test]
    fn arm_report_completeness_requires_the_hooks_of_the_title_mode() {
        let hooks = ArmReport {
            sites: ArmReport::ALL_SITES,
            hooks: ArmReport::ALL_HOOKS,
            title: TitleMode::Hooks,
            reason: "ok",
        };
        assert!(hooks.complete());
        assert!(!ArmReport { hooks: 1, ..hooks }.complete());
        assert!(!ArmReport { sites: 0x3f, ..hooks }.complete());
        let beer = ArmReport { title: TitleMode::Beer, hooks: 0, ..hooks };
        assert!(beer.complete());
    }

    #[test]
    fn unavailable_raw_variant_selects_stock_for_every_program_with_native_filter_intact() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        // One required raw shader variant is unavailable; ordinary RR stays
        // healthy (rr_denoising true, rr_broken false).
        chain.ledger.sibling(WATER, DEFAULT_KEEP, DEFAULT_KEEP, Err(Refusal::PsoRefused));
        let frame = 10;
        let token = chain.issue(frame, STEADY);
        assert!(!token.raw, "refused raw variant must take the Stock path");
        assert!(matches!(
            chain.reason,
            Reason::NotReady(Piece::Sibling(hash, Refusal::PsoRefused)) if hash == WATER
        ));
        // The title was not asked for raw state, so its native reflection
        // filter switch keeps the title's fresh value (no raw hold).
        assert!(!chain.asked);
        let native_spatial = 2;
        let spatial_after_title = if chain.asked { 0 } else { native_spatial };
        assert_eq!(spatial_after_title, 2);

        // Every raw program in this frame binds its stock token; the real PSO
        // selector used by draw picks only stock PSOs, never a partial set.
        let stock = 1u32;
        let raw = 2u32;
        let mut raw_selected = false;
        for program in PROGRAMS {
            let token = if program == MATERIAL {
                chain.bind_dither(Some(frame))
            } else {
                chain.bind(program, frame)
            };
            assert!(!token.raw, "program {program:016x}");
            let (pso, used_raw) = crate::pipeline::host::select_raw_pso(token, &stock, |_| Some(&raw)).unwrap();
            assert_eq!(*pso, stock);
            raw_selected |= used_raw;
        }
        assert!(!raw_selected, "no partial raw shader set may be consumed");
        assert_eq!(chain.counters.raw_tokens, 0);
        assert_eq!(chain.counters.transitions, 0);
        assert_eq!(chain.counters.falls, 0);
        assert!(!chain.token_of(Some(frame)).raw);
    }

    #[test]
    fn raw_falls_to_stock_when_a_required_variant_is_lost_and_requests_reset() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        // Raw engages cleanly first: all five raw programs dispatch their sibling.
        let first = chain.issue(1, STEADY);
        assert!(first.raw);
        let (stock, raw) = (1u32, 2u32);
        for program in PROGRAMS {
            let token = if program == MATERIAL {
                chain.bind_dither(Some(1))
            } else {
                chain.bind(program, 1)
            };
            assert!(token.raw, "{program:016x}");
            let (pso, used_raw) = crate::pipeline::host::select_raw_pso(token, &stock, |_| Some(&raw)).unwrap();
            assert_eq!((*pso, used_raw), (raw, true), "{program:016x}");
            chain.bound(program, token);
        }
        // One required raw variant becomes unavailable while RR stays healthy.
        chain.ledger.sibling(WATER, DEFAULT_KEEP, DEFAULT_KEEP, Err(Refusal::PsoRefused));
        let fallback = chain.issue(2, at(2));
        assert!(!fallback.raw, "the required variant loss returns the frame to Stock");
        assert!(!chain.asked, "a refused raw variant must not ask the title for raw state");
        assert!(matches!(
            chain.reason,
            Reason::NotReady(Piece::Sibling(hash, Refusal::PsoRefused)) if hash == WATER
        ));
        // Every raw program resolves the fallback frame through the real PSO
        // selector to its stock PSO: no partial raw shader set is consumed.
        for program in PROGRAMS {
            let token = if program == MATERIAL {
                chain.bind_dither(Some(2))
            } else {
                chain.bind(program, 2)
            };
            assert!(!token.raw, "{program:016x}");
            let (pso, used_raw) = crate::pipeline::host::select_raw_pso(token, &stock, |_| Some(&raw)).unwrap();
            assert_eq!((*pso, used_raw), (stock, false), "{program:016x}");
        }
        // The raw->stock transition asks the evaluation side to reset, and the
        // fallback frame reports no raw evaluation that could reuse guides.
        let consumed = chain.resolved(2, true);
        assert_eq!(consumed, fallback);
        let eval = chain.begin_eval(consumed);
        assert!(!eval.raw);
        assert!(eval.reset, "raw->stock transition resets the guide/evaluation state");
        assert!(!chain.evaluated(Some(true)), "the reset was handled by this evaluation");
        assert_eq!(chain.counters.falls, 1);
        assert_eq!(chain.counters.raw_tokens, 1, "only the first frame issued a raw token");
        assert_eq!(chain.counters.transitions, 1);
    }

    #[test]
    fn rr_backend_loss_selects_stock_and_subsequent_recovery_reengages_raw() {
        let mut chain = armed_chain(true, CONFIRM_FRAMES);
        ready_ledger(&mut chain);
        let mut frame = 0;
        let mut token = Token::STOCK;
        for entry in 1..=8u32 {
            frame = entry;
            token = chain.issue(entry, at(u64::from(entry)));
            complete_frame(&mut chain, entry);
            if token.raw {
                break;
            }
        }
        assert!(token.raw);
        let (_, raw_now) = crate::pipeline::host::select_raw_pso(token, &1u32, |_| Some(&2u32)).unwrap();
        assert!(raw_now);

        // Loss of the RR backend: this frame takes Stock and every program
        // selects the stock PSO; native filtering is restored because asked=false.
        let lost = chain.issue(9, Inputs { presents: 9, rr_denoising: false, rr_broken: false });
        assert!(!lost.raw);
        assert!(!chain.asked);
        assert_eq!(chain.reason, Reason::RrNotDenoising);
        let (pso, raw_now) = crate::pipeline::host::select_raw_pso(lost, &1u32, |_| Some(&2u32)).unwrap();
        assert_eq!((*pso, raw_now), (1, false));

        // After 120 presents of dwell and three clean confirming frames the
        // recovered RR backend can engage raw again.
        let held = chain.issue(10, at(60));
        assert_eq!(chain.reason, Reason::Dwell);
        assert!(!held.raw);
        let mut recovered = Token::STOCK;
        for entry in 11..=20u32 {
            let presents = 130 + u64::from(entry);
            recovered = chain.issue(entry, at(presents));
            complete_frame(&mut chain, entry);
            if recovered.raw {
                break;
            }
        }
        assert!(recovered.raw, "raw re-engages after backend recovery");
        let (pso, raw_now) =
            crate::pipeline::host::select_raw_pso(recovered, &1u32, |_| Some(&2u32)).unwrap();
        assert_eq!((*pso, raw_now), (2, true));
        let _ = frame;
    }

    #[test]
    fn raw_work_is_prepared_only_when_requested_and_not_refused() {
        assert!(!preparing_for(Mode::Off, false, false));
        assert!(!preparing_for(Mode::Off, true, false));
        assert!(preparing_for(Mode::Wanted, false, false), "requested before the arm decision");
        assert!(preparing_for(Mode::Arm, false, false));
        assert!(preparing_for(Mode::Wanted, true, true));
        assert!(!preparing_for(Mode::Wanted, false, true), "a refused arm does no raw work");
        assert!(!preparing_for(Mode::Arm, false, true));
    }

    #[test]
    fn failed_rr_evaluation_stands_the_next_raw_frame_down_and_dwells() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        assert!(chain.issue(1, STEADY).raw);
        chain.note_rr_eval(true);
        assert_eq!(chain.fall_pending, None, "a successful evaluation changes nothing");
        chain.note_rr_eval(false);
        assert_eq!(chain.fall_pending, Some(Reason::RrRefused));
        assert_eq!(chain.counters.raw_frames_without_rr, 1);
        let next = chain.issue(2, at(1));
        assert!(!next.raw);
        assert_eq!(chain.reason, Reason::RrRefused);
        assert_eq!(chain.counters.falls, 1);
        assert!(!chain.asked);
        // The dwell holds Stock even after presents advance less than 120.
        let held = chain.issue(3, at(119));
        assert!(!held.raw);
        assert_eq!(chain.reason, Reason::Dwell);
    }

    #[test]
    fn probe_reports_unarmed_and_engaged_states() {
        assert_eq!(Chain::new().current, Token::STOCK);
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        assert!(chain.issue(1, STEADY).raw);
        assert!(chain.current.raw);
    }

    #[test]
    fn roles_match_the_title_compute_programs() {
        assert_eq!(role_in(RESOLVE, &STOCK_ONLY), Some(Role::Resolve));
        assert_eq!(role_in(WATER_RESOLVE, &STOCK_ONLY), Some(Role::Water));
        assert_eq!(role_in(ALPHA_RESOLVE, &STOCK_ONLY), Some(Role::Alpha));
        assert_eq!(role_in(SSR_VARIANT, &STOCK_ONLY), Some(Role::SsrVariant));
        assert_eq!(role_in(COMPUTE_TRACE, &STOCK_ONLY), Some(Role::ComputeTrace));
        assert_eq!(role_in(SPATIAL_FILTER, &STOCK_ONLY), Some(Role::ComputeForm));
        for hash in STOCK_ONLY {
            assert_eq!(role_in(hash, &STOCK_ONLY), Some(Role::StockOnly), "{hash:016x}");
        }
        assert_eq!(role_in(OPAQUE, &STOCK_ONLY), Some(Role::Prepass));
        for hash in [WATER, WATER_SSR, CULL, MATERIAL] {
            assert_eq!(role_in(hash, &STOCK_ONLY), Some(Role::Sibling), "{hash:016x}");
        }
        assert_eq!(role_in(0x5701_473f_4641_b30f, &STOCK_ONLY), None);
        let amended = amend_stock_only(&STOCK_ONLY, "+4031c6c05fa7ec48,-71883e40620a567a").unwrap();
        assert_eq!(role_in(RESOLVE, &amended), Some(Role::StockOnly));
        assert_eq!(role_in(0x7188_3e40_620a_567a, &amended), None);
    }

    #[test]
    fn host_passes_are_required_before_raw_engages() {
        let mut chain = armed_chain(true, 0);
        let keep = chain.boot_keep;
        for hash in PROGRAMS {
            chain.ledger.sibling(hash, keep, keep, Ok(()));
        }
        // Siblings alone are not enough: energy/layer/distance host pipelines must exist.
        assert_eq!(chain.issue(1, STEADY).raw, false);
        assert_eq!(chain.reason, Reason::NotReady(Piece::HostPso(HostPass::Energy)));
        for pass in [HostPass::Energy, HostPass::Water, HostPass::Alpha] {
            chain.ledger.host(pass, true);
        }
        assert!(!chain.issue(2, at(1)).raw);
        assert_eq!(chain.reason, Reason::NotReady(Piece::HostPso(HostPass::Distance)));
        chain.ledger.host(HostPass::Distance, true);
        assert!(chain.issue(3, at(2)).raw);
        assert_eq!(chain.ledger.host_made(), 4);
    }

    #[test]
    fn blocked_marks_only_the_failed_token_and_expires_with_its_ring_slot() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let failed = chain.issue(1, STEADY);
        assert!(failed.raw);
        assert!(!chain.blocked(failed));
        chain.bind(OPAQUE, 1);
        chain.resolved(1, false);
        assert!(chain.blocked(failed));
        assert!(!chain.blocked(Token::STOCK));
        let mut present = 1u64;
        for frame in 2..=4u32 {
            let token = chain.issue(frame, at(present));
            present += 1;
            assert!(!chain.blocked(token));
            assert!(chain.blocked(failed), "failed token stays identified while its slot is held");
        }
        let reused = chain.issue(5, at(present));
        assert_ne!(reused.serial, failed.serial);
        assert!(!chain.blocked(failed), "slot reuse retires the blocked identity");
    }

    #[test]
    fn role_sights_are_recorded_and_stock_only_taints_a_raw_frame() {
        let mut chain = armed_chain(true, 0);
        ready_ledger(&mut chain);
        let token = chain.issue(1, STEADY);
        assert!(token.raw);
        assert_eq!(chain.sight(Some(1), Sight::Resolve), token);
        assert_eq!(chain.sight(Some(1), Sight::SsrVariant), token);
        chain.issue(2, at(1));
        assert!(matches!(chain.reason, Reason::Tainted(Taint::TitleDisobeyed)));
    }
}
