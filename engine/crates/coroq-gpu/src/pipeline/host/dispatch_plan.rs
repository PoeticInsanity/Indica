// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::RootType;
use coroq_shader::emit::{USER_GROUP_BASE, UserData};

use super::Stage;
use crate::submission::indirect::{Bound, bounded, split_flags};

const WINDOW_CULL: &str = "a1f6cdf8874960a9";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Named(u16);

impl Named {
    pub(crate) const WINDOW_CULL: Named = Named(1 << 0);
    pub(crate) const HAIR_RESOLVE: Named = Named(1 << 1);
    pub(crate) const REFLECTION_HITS: Named = Named(1 << 2);
    pub(crate) const EXPOSURE: Named = Named(1 << 3);
    pub(crate) const ARC_ORDER: Named = Named(1 << 4);
    pub(crate) const RAYLESS_LIGHT: Named = Named(1 << 5);
    pub(crate) const FAR_GATHER: Named = Named(1 << 6);
    pub(crate) const WATCHED: Named = Named(1 << 7);
    pub(crate) const DRAWN_TRACE: Named = Named(1 << 8);

    pub(crate) fn is(self, program: Named) -> bool {
        self.0 & program.0 != 0
    }

    fn of(hash: &str, structures: bool) -> Named {
        let programs = [
            (Named::WINDOW_CULL, hash == WINDOW_CULL),
            (Named::HAIR_RESOLVE, crate::textures::hair_tables::resolves(hash)),
            (Named::REFLECTION_HITS, hash == crate::presentation::upscale::rr::hit::RESOLVE),
            (Named::EXPOSURE, crate::host::arc::exposure::waited_for(hash)),
            (Named::ARC_ORDER, hash == crate::host::arc::ORDERED_AFTER),
            (Named::RAYLESS_LIGHT, hash.eq_ignore_ascii_case(crate::raytracing::absent::RESOLVE)),
            (Named::FAR_GATHER, crate::raytracing::irradiance::live_gather(hash, structures)),
            (Named::WATCHED, crate::diag::pass_watch::watches(hash)),
        ];
        Named(programs.iter().filter(|(_, named)| *named).fold(0, |all, (program, _)| all | program.0))
    }
}

#[derive(Default)]
pub(crate) struct DispatchPlan {
    pub(crate) group_base: Option<(u32, u32)>,
    pub(crate) bound: Option<Bound>,
    pub(crate) split_flags: u32,
    pub(crate) named: Named,
}

impl DispatchPlan {
    pub(super) fn of(stage: &Stage) -> DispatchPlan {
        let hash = stage.shader.hash.as_str();
        DispatchPlan {
            group_base: group_base(stage.user_data, &stage.translated().host.user_data),
            bound: bounded(hash),
            split_flags: split_flags(hash),
            named: Named::of(hash, stage.plan.structures),
        }
    }

    pub(super) fn of_drawn(stages: &[Stage]) -> DispatchPlan {
        use crate::presentation::upscale::rr::beer;
        let drawn = beer::asked() && stages.last().is_some_and(|stage| beer::filters_in_a_draw(&stage.shader.hash));
        DispatchPlan { named: if drawn { Named::DRAWN_TRACE } else { Named::default() }, ..DispatchPlan::default() }
    }
}

fn group_base(words_at: Option<(u32, u32)>, words: &[UserData]) -> Option<(u32, u32)> {
    let (param, _) = words_at?;
    let word = words.iter().find(|word| word.root == RootType::Other(USER_GROUP_BASE))?;
    Some((param, word.index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::arc::{self, exposure};
    use crate::presentation::upscale::rr::hit;
    use crate::raytracing::{absent, irradiance};

    #[test]
    fn a_program_is_named_only_for_what_its_own_dispatches_need() {
        for (hash, program) in [
            (WINDOW_CULL, Named::WINDOW_CULL),
            ("1c8165626a581de4", Named::HAIR_RESOLVE),
            ("54bcc8478432ba15", Named::HAIR_RESOLVE),
            (hit::RESOLVE, Named::REFLECTION_HITS),
            (exposure::SUMS, Named::EXPOSURE),
            (exposure::METERS, Named::EXPOSURE),
            (arc::ORDERED_AFTER, Named::ARC_ORDER),
            (absent::RESOLVE, Named::RAYLESS_LIGHT),
            (irradiance::GATHER_WITH_FAR, Named::FAR_GATHER),
            (irradiance::PRIMARY_WITH_FAR, Named::FAR_GATHER),
        ] {
            assert_eq!(Named::of(hash, true), program, "{hash}");
            assert!(Named::of(hash, true).is(program), "{hash}");
        }
        for hash in ["577248728544d74b", exposure::CLEARS, "unknown", ""] {
            assert_eq!(Named::of(hash, true), Named::default(), "{hash}");
        }
        assert!(!Named::default().is(Named::WINDOW_CULL));
    }

    #[test]
    fn a_far_gather_without_structures_is_ordered_like_any_program() {
        for hash in [irradiance::GATHER_WITH_FAR, irradiance::PRIMARY_WITH_FAR] {
            assert_eq!(Named::of(hash, false), Named::default(), "{hash}");
        }
    }

    #[test]
    fn the_first_groups_number_is_the_programs_own_word_for_it() {
        let word = |index, root| UserData { index, slot: 0, root: RootType::Other(root), dword: 0 };
        let words = [word(3, USER_GROUP_BASE + 1), word(5, USER_GROUP_BASE)];
        assert_eq!(group_base(Some((2, 6)), &words), Some((2, 5)));
        assert_eq!(group_base(Some((2, 6)), &words[..1]), None);
        assert_eq!(group_base(None, &words), None);
    }
}
