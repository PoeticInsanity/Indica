use super::{HostShader, Translator, current};
use current::{Container, FourCC, HwStage, native::StageIo, structure};
use std::sync::OnceLock;

pub(in crate::pipeline) const PROGRAMS: [u64; 5] = [
    0x40bc_5fd0_52ac_fdf4,
    0xf8f7_1293_0c60_6707,
    0x294e_7cdd_91eb_d1f1,
    0xbc76_c37f_9fa3_672b,
    0x12b0_005a_30bc_18a9,
];
const RULE: &[u8] = b"single-wave tile branches v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Off,
    FullRes,
    All,
}

fn requested(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("0") => Asked::Off,
        Some("1") => Asked::All,
        _ => Asked::FullRes,
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = requested(std::env::var("COROQ_WAVE64_EXACT").ok().as_deref());
        tracing::info!(
            forms = match asked {
                Asked::Off => "off (COROQ_WAVE64_EXACT=0): the installed traces",
                Asked::FullRes => "the full-resolution trace's whole-tile kernel (0 turns it off; 1 adds the full trace's kernel and the single-wave programs)",
                Asked::All => "both traces' whole-tile kernels and the single-wave programs (COROQ_WAVE64_EXACT=1)",
            },
            "ray-traced local shadows: whole-tile forms on hosts of 32-lane waves"
        );
        asked
    })
}

fn host() -> bool {
    current::emit::host_uses_wave32() && super::chosen() == Translator::Current
}

pub(in crate::pipeline) fn fullres_kernel() -> bool {
    asked() != Asked::Off && host()
}

pub(in crate::pipeline) fn all_kernels() -> bool {
    asked() == Asked::All && host()
}

pub(super) fn selected(translator: Translator, container: &[u8]) -> bool {
    if translator != Translator::Current || !all_kernels() {
        return false;
    }
    let digest = blake3::hash(container);
    PROGRAMS.contains(&u64::from_be_bytes(
        digest.as_bytes()[..8].try_into().unwrap(),
    ))
}

pub(super) fn rules(active: bool, base: [u8; 32]) -> [u8; 32] {
    if !active {
        return base;
    }
    let mut h = blake3::Hasher::new();
    h.update(RULE);
    h.update(&base);
    *h.finalize().as_bytes()
}

pub(in crate::pipeline) fn feed_context(h: &mut blake3::Hasher) {
    if all_kernels() {
        h.update(RULE);
        for hash in PROGRAMS {
            h.update(&hash.to_be_bytes());
        }
    }
}

pub(super) fn translate(container: &[u8]) -> Option<HostShader> {
    let c = Container::parse(container).ok()?;
    let native = current::native_programs(c.part(FourCC::DXIL)?.data)
        .ok()?
        .into_iter()
        .find(|p| p.stage == HwStage::Cs)?;
    emit(&c, &native)
}

pub(super) fn emit(c: &Container, native: &current::NativeProgram) -> Option<HostShader> {
    let StageIo::Cs(cs) = &native.io else {
        return None;
    };
    if !native.wave64 || cs.threads.iter().product::<u32>() != 64 {
        return None;
    }
    structure::without_live_quads(|| {
        let original = current::spill::build(native).ok()?;
        let queries = current::emit::host_queries()
            .then(|| current::emit::sites::substituted(c, native, &original))
            .flatten();
        let p = queries.as_ref().unwrap_or(&original);
        let ordinary = structure::structure(p).ok()?;
        let branches = ordinary
            .wave_any
            .iter()
            .enumerate()
            .filter_map(|(block, vote)| vote.map(|_| block))
            .collect();
        let wide = structure::structure_wide(p, &branches).ok()?;
        let io = current::io::raise(p, native).ok()?;
        let res = current::resource::track(p, &native.layout, native.stage, Some(&wide)).ok()?;
        let shader = current::emit::emit(c, native, p, &wide, &io, &res).ok()?;
        (current::emit::pinned_wave(&shader.dxil) != Some(64)).then_some(shader)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_full_resolution_kernel_is_on_unless_turned_off() {
        assert_eq!(requested(None), Asked::FullRes);
        assert_eq!(requested(Some("")), Asked::FullRes);
        assert_eq!(requested(Some(" on ")), Asked::FullRes);
        assert_eq!(requested(Some(" 0 ")), Asked::Off);
        assert_eq!(requested(Some("1")), Asked::All);
    }
}
