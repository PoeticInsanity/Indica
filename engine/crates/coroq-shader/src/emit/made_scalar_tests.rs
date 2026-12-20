use super::made::find;
use crate::ir::Program;
use crate::structure::{self, Structured};

const fn sop1(op: u32, sdst: u32, ssrc0: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | op << 8 | ssrc0
}
const fn sopp(op: u32, at: u32, to: u32) -> u32 {
    0xBF80_0000 | op << 16 | (((to as i32 - at as i32 - 4) / 4) as u32 & 0xFFFF)
}
const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | vsrc1 << 9 | src0
}
const fn vop3(op: u32, dst: u32, src0: u32, src1: u32) -> [u32; 2] {
    [0xD400_0000 | op << 16 | dst, src1 << 9 | src0]
}
const fn int(n: u32) -> u32 {
    128 + n
}
const VCC: u32 = 106;
const EXEC: u32 = 126;
const S_MOV_B64: u32 = 0x04;
const S_CBRANCH_VCCNZ: u32 = 0x07;
const V_MOV_B32: u32 = 0x01;
const V_CMP_EQ_U32: u32 = 0xc2;
const V_CMPX_EQ_U32: u32 = 0xd2;
const S_ENDPGM: u32 = 0xBF81_0000;

fn program(words: &[u32], listing: &[&str]) -> (Program, Structured) {
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let text: Vec<String> = crate::gfx10::decode(&code)
        .unwrap()
        .iter()
        .map(|i| i.text(true))
        .collect();
    assert_eq!(text, listing);
    let p = crate::ir::build(&code, true, 8).unwrap();
    let st = structure::structure(&p).unwrap();
    (p, st)
}

fn tests(words: &[u32], listing: &[&str]) -> Vec<usize> {
    let (p, st) = program(words, listing);
    let all = super::lower::all_lane_blocks(&st).unwrap();
    let mut at: Vec<usize> = find(&p, &st, &all)
        .tests
        .iter()
        .map(|&b| p.blocks[b].insts.last().unwrap().machine.offset)
        .collect();
    at.sort_unstable();
    at
}

#[test]
fn a_branch_on_a_compare_of_scalars_is_one_test_for_the_wave() {
    let [lo, hi] = vop3(V_CMP_EQ_U32, VCC, 2, int(0));
    let of_scalars = [
        lo,
        hi,
        sopp(S_CBRANCH_VCCNZ, 0x08, 0x10),
        vop1(V_MOV_B32, 1, 2),
        S_ENDPGM,
    ];
    assert_eq!(
        tests(
            &of_scalars,
            &[
                "v_cmp_eq_u32 vcc, s2, 0",
                "s_cbranch_vccnz label_0010",
                "v_mov_b32 v1, s2",
                "s_endpgm"
            ]
        ),
        [0x08]
    );
    let of_a_lane_value = [
        vopc(V_CMP_EQ_U32, int(0), 0),
        sopp(S_CBRANCH_VCCNZ, 0x04, 0x0c),
        vop1(V_MOV_B32, 1, 2),
        S_ENDPGM,
    ];
    assert_eq!(
        tests(
            &of_a_lane_value,
            &[
                "v_cmp_eq_u32 vcc, 0, v0",
                "s_cbranch_vccnz label_000C",
                "v_mov_b32 v1, s2",
                "s_endpgm"
            ]
        ),
        Vec::<usize>::new()
    );
    let under_an_unproven_guard = [
        sop1(S_MOV_B64, 0, EXEC),
        vopc(V_CMPX_EQ_U32, int(0), 0),
        lo,
        hi,
        sopp(S_CBRANCH_VCCNZ, 0x10, 0x18),
        vop1(V_MOV_B32, 1, 2),
        sop1(S_MOV_B64, EXEC, 0),
        S_ENDPGM,
    ];
    assert_eq!(
        tests(
            &under_an_unproven_guard,
            &[
                "s_mov_b64 s[0:1], exec",
                "v_cmpx_eq_u32 exec, 0, v0",
                "v_cmp_eq_u32 vcc, s2, 0",
                "s_cbranch_vccnz label_0018",
                "v_mov_b32 v1, s2",
                "s_mov_b64 exec, s[0:1]",
                "s_endpgm",
            ],
        ),
        Vec::<usize>::new()
    );
}

#[test]
fn a_branch_named_a_test_is_structured_on_the_compare_alone() {
    let [lo, hi] = vop3(V_CMP_EQ_U32, VCC, 2, int(0));
    let words = [
        lo,
        hi,
        sopp(S_CBRANCH_VCCNZ, 0x08, 0x10),
        vop1(V_MOV_B32, 1, 2),
        S_ENDPGM,
    ];
    let (p, st) = program(
        &words,
        &[
            "v_cmp_eq_u32 vcc, s2, 0",
            "s_cbranch_vccnz label_0010",
            "v_mov_b32 v1, s2",
            "s_endpgm",
        ],
    );
    let b = (0..p.blocks.len())
        .find(|&b| {
            p.blocks[b]
                .insts
                .last()
                .is_some_and(|i| i.name() == "s_cbranch_vccnz")
        })
        .unwrap();
    let wide = std::collections::HashSet::new();
    let tested = structure::structure_wide_tests(&p, &wide, &[b].into_iter().collect()).unwrap();
    let structure::LaneExit::Branch { when, .. } = tested.exits[b] else {
        panic!("a branch")
    };
    assert!(matches!(
        tested.bools.support(when)[..],
        [structure::Atom::Uniform(_)]
    ));
    let structure::LaneExit::Branch { when, .. } = st.exits[b] else {
        panic!("a branch")
    };
    assert!(!matches!(
        st.bools.support(when)[..],
        [structure::Atom::Uniform(_)]
    ));
}
