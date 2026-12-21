use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use coroq_shader::native::StageIo;
use coroq_shader::{Container, FourCC, HwStage, NativeProgram, ResourceType, RootType};

pub(crate) const SWITCH: &str = "COROQ_FAST_SHADERS";

pub(super) const FOLDER: &str = "fast";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TableCbv {
    user_data: u8,
    slot: u8,
    offset: u32,
    lower_bound: u32,
}

const fn cbv(user_data: u8, slot: u8, offset: u32, lower_bound: u32) -> TableCbv {
    TableCbv { user_data, slot, offset, lower_bound }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Compute { threads: [u32; 3], rsrc2: u32 },
    Mesh { threads: u32, lds_bytes: u32, max_vertices: u32, max_primitives: u32 },
}

struct Known {
    name: &'static str,
    stage: HwStage,
    len: usize,
    sha256: &'static str,
    wave64: bool,
    vgprs: u16,
    shape: Shape,
    table_cbvs: &'static [TableCbv],
}

const FINAL_GATHER_CBVS: [TableCbv; 3] = [cbv(4, 0, 0xf60, 11), cbv(5, 1, 0x220, 0), cbv(5, 1, 0x240, 3)];

static KNOWN: [Known; 5] = [
    Known {
        name: "screen probe temporal resolve",
        stage: HwStage::Cs,
        len: 7552,
        sha256: "7a784d90aa8cfd01545f1dc8a0af083208bd5f5070fc6b5348bcfa295c6c3776",
        wave64: false,
        vgprs: 64,
        shape: Shape::Compute { threads: [8, 4, 1], rsrc2: 0x98c },
        table_cbvs: &[cbv(4, 0, 0xf00, 16), cbv(4, 0, 0xf60, 11), cbv(5, 1, 0x360, 0), cbv(5, 1, 0x380, 3)],
    },
    Known {
        name: "screen probe final gather",
        stage: HwStage::Cs,
        len: 14_848,
        sha256: "c8a4ba19399c205d5c9da67edcbfac8fc39f3b13f8ef4d7a27ed1d18104c97fc",
        wave64: false,
        vgprs: 64,
        shape: Shape::Compute { threads: [8, 4, 1], rsrc2: 0x88c },
        table_cbvs: &FINAL_GATHER_CBVS,
    },
    Known {
        name: "screen probe final gather with transmission",
        stage: HwStage::Cs,
        len: 18_240,
        sha256: "def348b3b52b37542342643e637d3b29325a2053097cd3965ea92bf014e9b195",
        wave64: false,
        vgprs: 80,
        shape: Shape::Compute { threads: [8, 4, 1], rsrc2: 0x88c },
        table_cbvs: &FINAL_GATHER_CBVS,
    },
    Known {
        name: "deformable rigid skinning with velocity",
        stage: HwStage::Cs,
        len: 13_056,
        sha256: "189fcef54597506f7e19cb3ae76a4e6a60528ef15d5e48e68004025977245ff9",
        wave64: false,
        vgprs: 128,
        shape: Shape::Compute { threads: [32, 1, 1], rsrc2: 0x96 },
        table_cbvs: &[],
    },
    Known {
        name: "skinned shadow cascade",
        stage: HwStage::Ms,
        len: 3096,
        sha256: "b739dc7bb7d17d22c0c9604727864edb41e3d74716e98186293b4a0cd212996e",
        wave64: true,
        vgprs: 48,
        shape: Shape::Mesh { threads: 128, lds_bytes: 512, max_vertices: 128, max_primitives: 128 },
        table_cbvs: &[],
    },
];

pub(super) fn known_programs() -> usize {
    KNOWN.len()
}

pub(super) fn stem(sha256: &str) -> &str {
    &sha256[..16]
}

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| super::asked_by(std::env::var(SWITCH).ok().as_deref()))
}

pub(super) fn program_id(code: &[u8]) -> u32 {
    code.iter().fold(0x811c_9dc5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

static ALIASES: Mutex<Option<HashMap<(String, &'static str), String>>> = Mutex::new(None);

static NOTED: Mutex<Option<HashSet<(String, &'static str)>>> = Mutex::new(None);

pub(super) fn alias(hash: &str, stage: &'static str) -> Option<String> {
    if !enabled() {
        return None;
    }
    let aliases = ALIASES.lock().unwrap_or_else(|e| e.into_inner());
    aliases.as_ref()?.get(&(hash.to_owned(), stage)).cloned()
}

pub fn identify(hash: &str, stage: &'static str, container: &[u8]) {
    if !wanted() {
        return;
    }
    let Some(program) = main_program(container) else {
        return;
    };
    identify_program(hash, stage, &program);
}

pub fn identify_program(hash: &str, stage: &'static str, program: &NativeProgram) {
    let debug = tracing::enabled!(tracing::Level::DEBUG);
    if !(enabled() || debug) {
        return;
    }
    let len = program.code.len();
    let sized: Vec<&Known> = KNOWN.iter().filter(|k| k.stage == program.stage && k.len == len).collect();
    if sized.is_empty() && !debug {
        return;
    }
    if !first_time(hash, stage) {
        return;
    }
    let fnv32 = program_id(&program.code);
    let Some(sha256) = crate::platform::sha256(&program.code) else {
        return;
    };
    tracing::debug!(
        hash,
        stage,
        len,
        fnv32 = %format_args!("{fnv32:08x}"),
        sha256 = %sha256,
        "shader identity"
    );
    let Some(known) = sized.into_iter().find(|k| k.sha256 == sha256) else {
        return;
    };
    let differs = abi_differs(known, program);
    let form = stem(known.sha256).to_owned();
    let present = super::fast_form(&form, stage).is_some();
    let used = enabled() && present && differs.is_none();
    if used {
        ALIASES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert((hash.to_owned(), stage), form.clone());
    }
    let abi = differs.as_deref().unwrap_or("as listed");
    let fast_form = if present { format!("{form}.{stage}") } else { "none".to_owned() };
    if differs.is_some() {
        tracing::warn!(
            hash,
            stage,
            program = known.name,
            fnv32 = %format_args!("{fnv32:08x}"),
            abi,
            fast_form = %fast_form,
            "shader replacements: a known program's code with another interface, its translation runs ({SWITCH})"
        );
    } else {
        tracing::info!(
            hash,
            stage,
            program = known.name,
            len,
            fnv32 = %format_args!("{fnv32:08x}"),
            sha256 = %stem(&sha256),
            fast_form = %fast_form,
            used,
            "shader replacements: a program known by its code identity ({SWITCH})"
        );
    }
}

fn wanted() -> bool {
    enabled() || tracing::enabled!(tracing::Level::DEBUG)
}

fn first_time(hash: &str, stage: &'static str) -> bool {
    NOTED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert((hash.to_owned(), stage))
}

fn main_program(container: &[u8]) -> Option<NativeProgram> {
    let c = Container::parse(container).ok()?;
    coroq_shader::native_programs(c.part(FourCC::DXIL)?.data)
        .ok()?
        .into_iter()
        .find(|p| matches!(p.stage, HwStage::Vs | HwStage::Ps | HwStage::Ms | HwStage::Cs))
}

fn table_cbvs(program: &NativeProgram) -> Vec<TableCbv> {
    let mut found: Vec<TableCbv> = program
        .used
        .iter()
        .filter(|u| u.kind == ResourceType::Cbv && u.root == RootType::Table && u.dwords == 4)
        .map(|u| cbv(u.user_data, u.slot, u.table_offset_dwords * 4, u.lower_bound))
        .collect();
    found.sort_unstable();
    found
}

fn abi_differs(known: &Known, program: &NativeProgram) -> Option<String> {
    if program.wave64 != known.wave64 {
        return Some(format!("{} lanes", if program.wave64 { 64 } else { 32 }));
    }
    if program.vgprs != known.vgprs {
        return Some(format!("{} VGPRs", program.vgprs));
    }
    match (known.shape, &program.io) {
        (Shape::Compute { threads, rsrc2 }, StageIo::Cs(cs)) => {
            if cs.threads != threads {
                return Some(format!("{:?} threads", cs.threads));
            }
            if cs.rsrc2 != rsrc2 {
                return Some(format!("COMPUTE_PGM_RSRC2 {:#x}", cs.rsrc2));
            }
        }
        (Shape::Mesh { threads, lds_bytes, max_vertices, max_primitives }, StageIo::Ms(ms)) => {
            let got = (ms.threads, ms.lds_bytes, ms.max_vertices, ms.max_primitives);
            if got != (threads, lds_bytes, max_vertices, max_primitives) {
                return Some(format!(
                    "{} threads, {} LDS bytes, {} vertices, {} primitives",
                    got.0, got.1, got.2, got.3
                ));
            }
        }
        _ => return Some("another stage's interface".to_owned()),
    }
    let mut listed = known.table_cbvs.to_vec();
    listed.sort_unstable();
    let found = table_cbvs(program);
    (found != listed).then(|| format!("table constant views {found:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use coroq_shader::UsedResource;
    use coroq_shader::native::ComputeIo;

    fn table_cbv(user_data: u8, slot: u8, offset: u32, lower_bound: u32) -> UsedResource {
        UsedResource {
            kind: ResourceType::Cbv,
            root: RootType::Table,
            table_offset_dwords: offset / 4,
            lower_bound,
            stride: 0,
            dwords: 4,
            user_data,
            slot,
        }
    }

    fn resolve() -> NativeProgram {
        NativeProgram {
            stage: HwStage::Cs,
            wave64: false,
            vgprs: 64,
            layout: Vec::new(),
            used: vec![
                table_cbv(5, 1, 0x380, 3),
                table_cbv(4, 0, 0xf00, 16),
                table_cbv(5, 1, 0x360, 0),
                table_cbv(4, 0, 0xf60, 11),
            ],
            io: StageIo::Cs(ComputeIo { rsrc2: 0x98c, threads: [8, 4, 1] }),
            code: vec![0; 7552],
        }
    }

    #[test]
    fn program_ids_are_fnv1a_32() {
        assert_eq!(program_id(b""), 0x811c_9dc5);
        assert_eq!(program_id(b"a"), 0xe40c_292c);
        assert_eq!(program_id(b"foobar"), 0xbf9c_f968);
    }

    #[test]
    fn known_programs_have_unique_digests_and_forms() {
        let mut stems = HashSet::new();
        for k in &KNOWN {
            assert_eq!(k.sha256.len(), 64, "{}", k.name);
            assert!(k.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')), "{}", k.name);
            assert!(stems.insert(stem(k.sha256)), "{}", k.name);
        }
    }

    #[test]
    fn the_interface_is_checked_beside_the_code() {
        let known = &KNOWN[0];
        assert_eq!(abi_differs(known, &resolve()), None);
        let mut wide = resolve();
        wide.wave64 = true;
        assert!(abi_differs(known, &wide).is_some());
        let mut other = resolve();
        other.io = StageIo::Cs(ComputeIo { rsrc2: 0x98c, threads: [8, 8, 1] });
        assert!(abi_differs(known, &other).is_some());
        let mut moved = resolve();
        moved.used[0] = table_cbv(5, 1, 0x3a0, 3);
        assert!(abi_differs(known, &moved).is_some());
        let mut registers = resolve();
        registers.vgprs = 80;
        assert!(abi_differs(known, &registers).is_some());
        assert!(abi_differs(&KNOWN[4], &resolve()).is_some());
    }
}
