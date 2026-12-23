// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::fmt::Write as _;

const LANES: i64 = -1;
const COPIED_BY_A_WARP: i64 = 512;

type Constants<'a> = HashMap<&'a str, i64>;

fn register(said: &str) -> Option<&str> {
    let name = said.strip_prefix('%').unwrap_or(said);
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(said)
}

fn address(said: &str) -> Option<&str> {
    register(said.strip_prefix('[')?.strip_suffix(']')?)
}

fn operands<const N: usize>(said: &str) -> Option<[&str; N]> {
    said.strip_suffix(';')?.split(',').map(str::trim).collect::<Vec<_>>().try_into().ok()
}

fn constant(said: &str) -> Option<(&str, i64)> {
    let [name, value] = operands(said)?;
    Some((register(name)?, value.parse().ok()?))
}

fn elected(said: &str, constants: &Constants) -> Option<String> {
    let [chosen, lanes] = operands(said)?;
    let chosen = register(chosen.strip_prefix("_|")?)?;
    (*constants.get(lanes)? == LANES).then(|| format!("setp.eq.u32 {chosen}, 0, 0;\n"))
}

fn copied(said: &str, constants: &Constants) -> Option<String> {
    let [to, from, size, barrier] = operands(said)?;
    let (to, from, _) = (address(to)?, address(from)?, address(barrier)?);
    let size = *constants.get(size)?;
    if size <= 0 || size > 1 << 12 || size % COPIED_BY_A_WARP != 0 {
        return None;
    }
    let mut lines = format!(
        "{{\n\
         .reg .b32 cq_l, cq_d, cq_a, cq_b, cq_c, cq_e;\n\
         .reg .b64 cq_o, cq_s;\n\
         mov.u32 cq_l, %laneid;\n\
         shl.b32 cq_l, cq_l, 4;\n\
         cvt.u64.u32 cq_o, cq_l;\n\
         add.s64 cq_s, {from}, cq_o;\n\
         add.s32 cq_d, {to}, cq_l;\n"
    );
    for at in (0..size).step_by(COPIED_BY_A_WARP as usize) {
        let _ = write!(
            lines,
            "ld.global.v4.u32 {{cq_a, cq_b, cq_c, cq_e}}, [cq_s+{at}];\n\
             st.shared.v4.u32 [cq_d+{at}], {{cq_a, cq_b, cq_c, cq_e}};\n"
        );
    }
    lines.push_str("}\n");
    Some(lines)
}

fn arrived(said: &str, constants: &Constants) -> Option<String> {
    let [token, barrier, count] = operands(said)?;
    let (token, barrier) = (register(token)?, address(barrier)?);
    (*constants.get(count)? == 1).then(|| format!("mbarrier.arrive.shared.b64 {token}, [{barrier}];\n"))
}

fn waited(said: &str) -> Option<String> {
    let [done, barrier, token] = operands(said)?;
    let (done, barrier, token) = (register(done)?, address(barrier)?, register(token)?);
    Some(format!("mbarrier.test_wait.shared.b64 {done}, [{barrier}], {token};\n"))
}

fn added(said: &str) -> Option<String> {
    let [to, first, second, third, fourth] = operands(said)?;
    let to = address(to)?;
    let values = [first.strip_prefix('{')?, second, third, fourth.strip_suffix('}')?];
    let mut lines = String::new();
    for (i, value) in values.into_iter().enumerate() {
        let _ = writeln!(lines, "red.global.add.noftz.f16x2 [{to}+{}], {};", 4 * i, register(value.trim())?);
    }
    Some(lines)
}

fn kept_positive(said: &str) -> Option<String> {
    let [to, a, b] = operands(said)?;
    let (to, a, b) = (register(to)?, register(a)?, register(b)?);
    Some(format!("min.s32 {to}, {a}, {b};\nmax.s32 {to}, {to}, 0;\n"))
}

fn older(word: &str, said: &str, generation: u32, constants: &Constants) -> Option<Option<String>> {
    Some(match word {
        ".version" => (said == "9.4").then(|| ".version 8.7\n".to_owned()),
        ".target" => (said == "sm_120").then(|| format!(".target sm_{generation}\n")),
        "elect.sync" => elected(said, constants),
        "cp.async.bulk.shared::cta.global.mbarrier::complete_tx::bytes" => copied(said, constants),
        "mbarrier.expect_tx.relaxed.cta.shared::cta.b64" => {
            operands(said).and_then(|[barrier, size]| address(barrier).zip(constants.get(size))).map(|_| String::new())
        }
        "mbarrier.arrive.shared::cta.b64" => arrived(said, constants),
        "mbarrier.try_wait.shared::cta.b64" => waited(said),
        "red.global.v4.f16x2.add.noftz" => added(said),
        "fence.acquire.gpu;" | "fence.release.gpu;" => Some("fence.acq_rel.gpu;\n".to_owned()),
        "min.relu.s32" => kept_positive(said),
        _ => return None,
    })
}

pub(super) fn rewrite(text: &str, generation: u32) -> Result<(String, usize), String> {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut constants = Constants::new();
    let mut places = 0;
    for (at, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        let (word, said) = trimmed.split_once(' ').unwrap_or((trimmed, ""));
        match word {
            ".visible" => constants.clear(),
            "mov.b32" => constants.extend(constant(said)),
            _ => {}
        }
        match older(word, said, generation, &constants) {
            None => {
                out.push_str(line);
                out.push('\n');
            }
            Some(lines) => {
                out.push_str(&lines.ok_or_else(|| format!("line {} is not one that is known: {trimmed:.120}", at + 1))?);
                places += 1;
            }
        }
    }
    Ok((out, places))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten(text: &str) -> String {
        rewrite(text, 89).unwrap().0
    }

    #[test]
    fn the_target_and_the_version_are_those_of_the_card() {
        let head = "\n.version 9.4\n.target sm_120\n.address_size 64\n";
        assert_eq!(rewrite(head, 89), Ok(("\n.version 8.7\n.target sm_89\n.address_size 64\n".to_owned(), 2)));
        assert_eq!(rewritten(head).replace("sm_89", "sm_120"), rewrite(head, 120).unwrap().0);
        assert!(rewrite(".target sm_100\n", 89).is_err());
        assert!(rewrite(".version 10.1\n", 89).is_err());
    }

    #[test]
    fn a_copy_started_by_one_lane_is_shared_by_all_of_them() {
        let text = "mov.b32 %r75, -1;\n\
                    elect.sync _|P_OUT, %r75;\n\
                    mov.b32 %r77, 1024;\n\
                    cp.async.bulk.shared::cta.global.mbarrier::complete_tx::bytes [%r76], [%rd34], %r77, [%r78];\n\
                    mbarrier.expect_tx.relaxed.cta.shared::cta.b64 [%r78], %r77;\n";
        let out = rewritten(text);
        assert!(out.contains("setp.eq.u32 P_OUT, 0, 0;\n"));
        assert!(out.contains("add.s64 cq_s, %rd34, cq_o;\nadd.s32 cq_d, %r76, cq_l;\n"));
        assert_eq!(out.matches("ld.global.v4.u32").count(), 2);
        assert!(out.contains("[cq_s+512]") && out.contains("[cq_d+512]") && !out.contains("+1024]"));
        assert!(!["elect", "bulk", "expect_tx"].iter().any(|word| out.contains(word)));
    }

    #[test]
    fn the_barrier_counts_the_threads_only() {
        let text = "mov.b32 %r80, 1;\n\
                    mbarrier.arrive.shared::cta.b64 %rd37, [%r79], %r80;\n\
                    mbarrier.try_wait.shared::cta.b64 P_OUT, [%r82], %rd37;\n";
        assert_eq!(
            rewritten(text),
            "mov.b32 %r80, 1;\nmbarrier.arrive.shared.b64 %rd37, [%r79];\nmbarrier.test_wait.shared.b64 P_OUT, [%r82], %rd37;\n"
        );
    }

    #[test]
    fn the_other_newer_forms_have_an_older_one() {
        assert_eq!(
            rewritten("red.global.v4.f16x2.add.noftz [%rd3], {%r1, %r2, %r3, %r4};\n"),
            "red.global.add.noftz.f16x2 [%rd3+0], %r1;\nred.global.add.noftz.f16x2 [%rd3+4], %r2;\n\
             red.global.add.noftz.f16x2 [%rd3+8], %r3;\nred.global.add.noftz.f16x2 [%rd3+12], %r4;\n"
        );
        assert_eq!(rewritten("fence.acquire.gpu;\nfence.release.gpu;"), "fence.acq_rel.gpu;\n".repeat(2));
        assert_eq!(rewritten("min.relu.s32 %r1, %r2, %r3;"), "min.s32 %r1, %r2, %r3;\nmax.s32 %r1, %r1, 0;\n");
    }

    #[test]
    fn anything_that_does_not_read_as_expected_is_refused() {
        for text in [
            "elect.sync _|P_OUT, %r75;",
            "mov.b32 %r75, 255;\nelect.sync _|P_OUT, %r75;",
            "mov.b32 %r75, -1;\n.visible .entry other(\nelect.sync _|P_OUT, %r75;",
            "mov.b32 %r7, 520;\ncp.async.bulk.shared::cta.global.mbarrier::complete_tx::bytes [%r1], [%rd2], %r7, [%r3];",
            "mov.b32 %r7, 0;\ncp.async.bulk.shared::cta.global.mbarrier::complete_tx::bytes [%r1], [%rd2], %r7, [%r3];",
            "mov.b32 %r8, 2;\nmbarrier.arrive.shared::cta.b64 %rd3, [%r1], %r8;",
            "mbarrier.expect_tx.relaxed.cta.shared::cta.b64 [%r78], %r77;",
            "red.global.v4.f16x2.add.noftz [%rd3], {%r1, %r2, %r3};",
            "min.relu.s32 %r1, %r2;",
            "mbarrier.try_wait.shared::cta.b64 P_OUT, [%r82+4], %rd37;",
        ] {
            assert!(rewrite(text, 89).is_err(), "{text}");
        }
    }

    #[test]
    fn everything_else_is_kept_as_it_is() {
        let text = "\t{ cvt.rn.f16.f32 %rs1, %r68;}\nst.shared::cta.v4.u32 [%r71], { %r72,%r72,%r72,%r72};\n@%p9 bra $L__BB0_8;\n";
        assert_eq!(rewrite(text, 89), Ok((text.to_owned(), 0)));
    }
}
