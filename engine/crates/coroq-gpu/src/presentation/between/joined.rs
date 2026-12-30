// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::Patch;

pub(super) fn joined(mut patches: Vec<Patch>) -> Vec<Patch> {
    patches.retain(|patch| patch.was != patch.now);
    together(patches)
}

pub(super) fn together(mut patches: Vec<Patch>) -> Vec<Patch> {
    patches.sort_by_key(|patch| patch.at);
    let mut out: Vec<Patch> = Vec::with_capacity(patches.len());
    let (mut run, mut goes_on) = ([const { Vec::new() }; 2], false);
    for patch in patches {
        let ends = |last: &Patch| last.at + if goes_on { run[0].len() } else { last.was.len() } as u64;
        match (out.last().and_then(|last| ends(last).checked_sub(patch.at)), out.last_mut()) {
            (Some(known), Some(last)) => {
                if !goes_on {
                    begins(&mut run, last);
                    goes_on = true;
                }
                let known = patch.was.len().min(known as usize);
                run[0].extend_from_slice(&patch.was[known..]);
                run[1].extend_from_slice(&patch.now[known..]);
            }
            (_, last) => {
                last.into_iter().filter(|_| std::mem::take(&mut goes_on)).for_each(|last| is_over(&run, last));
                out.push(patch);
            }
        }
    }
    out.last_mut().into_iter().filter(|_| goes_on).for_each(|last| is_over(&run, last));
    out
}

fn begins(run: &mut [Vec<u8>; 2], first: &Patch) {
    for (run, bytes) in run.iter_mut().zip([&first.was, &first.now]) {
        run.clear();
        run.extend_from_slice(bytes);
    }
}

fn is_over([was, now]: &[Vec<u8>; 2], run: &mut Patch) {
    (run.was, run.now) = (was.as_slice().into(), now.as_slice().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(at: u64, was: &[u8], now: &[u8]) -> Patch {
        Patch { at, was: was.into(), now: now.into() }
    }

    #[test]
    fn each_byte_is_given_once_and_what_touches_is_one_patch() {
        let given = vec![
            patch(0x204, &[5, 6, 7, 8], &[50, 60, 70, 80]),
            patch(0x100, &[1, 2, 3, 4], &[9, 9, 9, 9]),
            patch(0x200, &[1, 2, 3, 4], &[10, 20, 30, 40]),
            patch(0x300, &[1, 2], &[1, 2]),
            patch(0x206, &[7, 8, 9, 10], &[70, 80, 90, 100]),
            patch(0x200, &[1, 2, 3, 4], &[10, 20, 30, 40]),
            patch(0x105, &[6], &[0]),
        ];
        let wanted = [
            patch(0x100, &[1, 2, 3, 4], &[9, 9, 9, 9]),
            patch(0x105, &[6], &[0]),
            patch(0x200, &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10], &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100]),
        ];
        assert_eq!(joined(given), wanted);
        assert!(joined(Vec::new()).is_empty());
    }

    #[test]
    fn a_patch_inside_another_adds_nothing() {
        let given = vec![patch(0x10, &[1; 8], &[2; 8]), patch(0x12, &[1; 2], &[2; 2]), patch(0x18, &[3], &[4])];
        assert_eq!(joined(given), [patch(0x10, &[1, 1, 1, 1, 1, 1, 1, 1, 3], &[2, 2, 2, 2, 2, 2, 2, 2, 4])]);
    }
}
