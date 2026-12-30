// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use coroq_shader::ResourceType;

use crate::device::object::This;
use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::{TextureSide, TextureUse};
use crate::submission::descriptor::stage::Names;

#[cfg(feature = "diagnostics")]
use super::memo::{Asker, resolved_check};
use super::tables::Lasts;
use super::{CAST_USE, STORES};

#[derive(Clone, Copy)]
pub(super) enum Readiness {
    Read,
    Any,
    Held { writes: bool },
    Object,
    Texture(usize),
}

impl Readiness {
    pub(super) fn lasts(self) -> Lasts {
        match self {
            Readiness::Read | Readiness::Any | Readiness::Texture(_) => Lasts::Counts,
            Readiness::Held { .. } => Lasts::List,
            Readiness::Object => Lasts::Opening,
        }
    }

    pub(super) fn again(lasts: Lasts, taken: &crate::submission::descriptor::stage::Taken) -> Option<Readiness> {
        Some(match lasts {
            Lasts::List => Readiness::Held { writes: false },
            Lasts::Opening => Readiness::Object,
            Lasts::Counts if !taken.look().texture => Readiness::Read,
            Lasts::Counts if naming_asks_nothing(taken.look().names) => Readiness::Any,
            Lasts::Counts => Readiness::Texture(taken.copy()?),
        })
    }
}

pub(super) fn still_ready(list: &HostList, texture: usize) -> bool {
    own_writes_only() && list.still_reads(texture, SHADER_READ)
}

fn own_writes_only() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_TEXTURE_OWN_WRITES").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "draws: a promoted view of a texture is asked again after {} (COROQ_TEXTURE_OWN_WRITES)",
            if on { "a write of that texture" } else { "a write of any texture of its list" }
        );
        on
    })
}

#[cfg(test)]
thread_local! {
    pub(super) static STREAMED_ASKED_AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn streamed_stay_ready() -> bool {
    #[cfg(test)]
    if STREAMED_ASKED_AGAIN.get() {
        return false;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAMED_READY").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "draws: a view of a streamed texture, for which a list has nothing to make ready, {} (COROQ_STREAMED_READY)",
            if on { "is asked for once by each list" } else { "is asked for again at every bind" }
        );
        on
    })
}

pub(super) fn naming_asks_nothing(names: Names) -> bool {
    match names {
        Names::Nothing => true,
        Names::Streamed => streamed_stay_ready(),
        Names::Memory => false,
    }
}

pub(super) fn answer_validity(steady: Option<Readiness>) -> Lasts {
    steady.map_or(Lasts::Counts, Readiness::lasts)
}

const SHADER_READ: u32 = 0x40 | 0x80;

fn depth_read_sticky() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DEPTH_READ_STICKY").as_deref().map(str::trim) != Ok("0");
        tracing::info!(
            on,
            "draws: a depth texture made readable for a list's shaders {} (COROQ_DEPTH_READ_STICKY)",
            if on { "stays so until the list writes a texture" } else { "is made so again at every bind" }
        );
        on
    })
}

fn stays_readable(side: &TextureSide, placed: bool, flags: u32, rest: Option<u32>, sticky: bool) -> bool {
    const DEPTH_STENCIL: u32 = 0x2;
    !placed
        && side.alias.is_none()
        && if sticky {
            rest.is_none_or(|state| state & SHADER_READ == SHADER_READ) && !side.cast && side.twin.is_none()
        } else {
            flags & DEPTH_STENCIL == 0
        }
}

pub(super) struct Written {
    view: View,
    texture: TextureUse,
}

impl Written {
    fn of(view: &View) -> Option<Written> {
        let &View::Unordered(resource, ..) = view else { return None };
        if crate::textures::resource::made_for_views(resource as This) {
            return None;
        }
        let texture = crate::submission::descriptor::host::texture_use(view).filter(|texture| texture.side.copy.is_some())?;
        Some(Written { view: view.clone(), texture })
    }

    fn again(&self, list: &HostList) -> Option<Readiness> {
        readable_as(list, ResourceType::Uav, &self.view, None, Some(&self.texture))
    }
}

pub(super) type WrittenViews = crate::host::FastMap<(u32, u32), Written>;

pub(super) fn readable_again(
    written: &mut WrittenViews,
    list: &HostList,
    kind: ResourceType,
    view: &View,
    entry: (u32, u32),
) -> Option<Readiness> {
    if kind != ResourceType::Uav {
        return readable(list, kind, view, None);
    }
    if let Some(known) = written.get(&entry) {
        return known.again(list);
    }
    match Written::of(view) {
        Some(known) => written.entry(entry).or_insert(known).again(list),
        None => readable(list, kind, view, None),
    }
}

pub(super) fn readable(
    list: &HostList,
    kind: ResourceType,
    view: &View,
    staged: Option<&crate::submission::descriptor::stage::Taken>,
) -> Option<Readiness> {
    readable_as(list, kind, view, staged, staged.and_then(crate::submission::descriptor::stage::Taken::texture))
}

fn readable_as(
    list: &HostList,
    kind: ResourceType,
    view: &View,
    staged: Option<&crate::submission::descriptor::stage::Taken>,
    kept: Option<&TextureUse>,
) -> Option<Readiness> {
    #[cfg(feature = "diagnostics")]
    use crate::submission::descriptor::host::drawstat;
    #[cfg(feature = "diagnostics")]
    let _timed = drawstat::span(drawstat::READABLE, drawstat::READABLE_T);
    crate::textures::events::retry::drawn(view);
    crate::textures::events::timing_picked(view);
    #[cfg(feature = "diagnostics")]
    crate::textures::events::picked(view);
    #[cfg(feature = "diagnostics")]
    if let View::Shader(resource, _) = view
        && crate::submission::descriptor::host::is_texture_view(view)
    {
        crate::textures::events::drawn_object(*resource as crate::device::object::This);
    }
    #[cfg(feature = "diagnostics")]
    let mut found = drawstat::OTHER;
    const UNORDERED_ACCESS: u32 = 0x8;
    let look = staged.map(crate::submission::descriptor::stage::Taken::look);
    if naming_asks_nothing(look.map_or_else(|| Names::of(view), |look| look.names)) {
        #[cfg(feature = "diagnostics")]
        drawstat::add(found, 1);
        return Some(Readiness::Any);
    }
    let mut steady = None;
    #[cfg(feature = "diagnostics")]
    if let Some(kept) = kept {
        use crate::submission::descriptor::host::texture_check;
        drawstat::add(drawstat::TEXTURE_KEPT, 1);
        texture_check::compare(view, kept);
    }
    let fresh_placed;
    let placed = match kept {
        Some(kept) => kept.placed.as_ref(),
        None => {
            fresh_placed = crate::submission::descriptor::host::placed_texture(view);
            fresh_placed.as_ref()
        }
    };
    let view = placed.unwrap_or(view);
    let fresh;
    let copy = match staged.and_then(crate::submission::descriptor::stage::Taken::answer) {
        Some((resolved, _stamp, _range)) => {
            #[cfg(feature = "diagnostics")]
            {
                drawstat::add(drawstat::RESOLVED_STAGED, 1);
                let (shadow, address, len) = resolved;
                let now = crate::submission::descriptor::host::buffer_copy(view);
                resolved_check::compare(
                    Asker::TableView.words(),
                    "the staged view",
                    address,
                    len,
                    _stamp,
                    Some(_range),
                    Some((shadow, address, len)),
                    now.as_ref().map(|(s, a, l)| (&**s, *a, *l)),
                );
            }
            resolved.0.used_again();
            Some(resolved)
        }
        None if kept.is_some() => None,
        None => {
            #[cfg(feature = "diagnostics")]
            if crate::submission::descriptor::host::buffer_range(view).is_some_and(|r| r.1 > 0) {
                drawstat::add(drawstat::FINDS + Asker::TableView as usize, 1);
            }
            fresh = crate::submission::descriptor::host::buffer_copy(view);
            fresh.as_ref().map(|(copy, address, len)| (&**copy, *address, *len))
        }
    };
    if let Some((shadow, address, len)) = copy {
        crate::memory::census_paths::bound(shadow, address, len);
        let who = match kind {
            ResourceType::Srv => Who::TableSrv,
            ResourceType::Uav => Who::TableUav,
            ResourceType::Cbv => Who::TableCbv,
            _ => Who::TableOther,
        };
        let declared = kind == ResourceType::Uav && !shadow.writes_stay();
        if shadow.only_held() {
            let _first = shadow.owned_use(list, address, len, Ask::sized(who, len));
            steady = match (shadow.uploaded(), declared) {
                (_, true) => None,
                (true, false) => Some(Readiness::Object),
                (false, false) => Some(Readiness::Held { writes: shadow.writes_stay() }),
            };
            #[cfg(feature = "diagnostics")]
            {
                found = drawstat::BUFFER_OWNED;
                drawstat::add(if _first { drawstat::OWNED_FIRST } else { drawstat::OWNED_AGAIN }, 1);
                drawstat::add(drawstat::OWNED_OBJECT, u64::from(matches!(steady, Some(Readiness::Object))));
            }
        } else {
            shadow.refresh(list, address, len, Ask::sized(who, len));
            if !declared {
                steady = Some(Readiness::Read);
            }
            #[cfg(feature = "diagnostics")]
            {
                found = drawstat::BUFFER_REFRESH;
                drawstat::add(drawstat::REFRESHES, 1);
            }
        }
        #[cfg(feature = "diagnostics")]
        drawstat::add(drawstat::UNORDERED_DECLARED, u64::from(declared));
        if kind == ResourceType::Uav {
            if STORES.get() {
                shadow.gpu_writes(list, address, len);
            } else {
                #[cfg(feature = "diagnostics")]
                {
                    crate::diag::copy_counts::add(crate::diag::copy_counts::C::GpuWritesLeftOut, 1);
                    crate::diag::copy_counts::add(crate::diag::copy_counts::C::GpuWritesLeftOutBytes, len);
                }
            }
            if shadow.fed() && crate::host::middle::asked() && !super::Writer::now().stores {
                steady = None;
            }
        } else {
            list.follows_a_read(shadow);
        }
        if crate::host::middle::asks_each_time(shadow.is_filled_once()) {
            steady = None;
        }
    }
    #[cfg(feature = "diagnostics")]
    if found == drawstat::OTHER && view.is_buffer() {
        found = drawstat::BUFFER_NONE;
    }
    let mut asked = None;
    let shows_buffer = look.is_some_and(|look| !look.texture);
    match (view, kind) {
        (View::Shader(resource, _), ResourceType::Srv) if !shows_buffer => {
            #[cfg(feature = "diagnostics")]
            if found == drawstat::OTHER {
                found = drawstat::TEXTURE;
            }
            let this = *resource as This;
            let side = match kept {
                Some(kept) => &kept.side,
                None => &*asked.insert(crate::submission::descriptor::host::TextureSide::of(view, placed.is_some())),
            };
            list.hair_trace.view(view, side);
            if let Some(copy) = &side.copy {
                crate::textures::resource::shown_again(copy);
            }
            #[cfg(feature = "diagnostics")]
            drawstat::add(drawstat::TEXTURE_RESOLVED, u64::from(side.copy.is_some()));
            let alias = side.alias.map(|source| source as This);
            let aliased = alias.is_some_and(|source| crate::textures::host_copies::alias(list, this, source));
            let read_through = side.copy.as_ref().is_some_and(|copy| copy.reads_through());
            let aliased = aliased
                || (read_through
                    && crate::memory::alias_pool::written_through(this as usize, crate::textures::resource::address_of(this))
                        .is_some_and(|writer| crate::textures::host_copies::read_through(list, this, writer as This)));
            #[cfg(feature = "diagnostics")]
            if !aliased
                && let Some(copy) = &side.copy
                && copy.title_written()
            {
                crate::textures::host_copies::used(this);
            }
            #[cfg(not(feature = "diagnostics"))]
            let _ = aliased;
            if let Some(copy) = &side.copy {
                let written_here = side.cast && CAST_USE.with_borrow_mut(|c| c.read(*resource));
                if !written_here {
                    list.uses(this, copy, SHADER_READ);
                }
                if !read_through
                    && !crate::host::middle::asks_each_time(copy.is_filled_once())
                    && stays_readable(side, placed.is_some(), copy.flags(), copy.rest(), depth_read_sticky())
                {
                    steady = Some(Readiness::Texture(std::sync::Arc::as_ptr(copy) as usize));
                }
            }
            #[cfg(feature = "diagnostics")]
            if let Some(copy) = &side.copy {
                let d = unsafe { copy.texture.GetDesc() };
                crate::diag::tan_pool::record_texture_read(*resource as usize, &d);
                if d.Flags.0 & 7 == 0 {
                    tracing::trace!(
                        resource = format_args!("{resource:#x}"),
                        ?d,
                        "texture read: a shader reads a texture the title fills"
                    );
                }
            }
        }
        (View::Unordered(resource, _, _), ResourceType::Uav) => {
            #[cfg(feature = "diagnostics")]
            if found == drawstat::OTHER {
                found = drawstat::TEXTURE_UNORDERED;
            }
            #[cfg(feature = "diagnostics")]
            crate::diag::capture::track_dumped_target(*resource as This);
            let side = match kept {
                Some(kept) => &kept.side,
                None => &*asked.insert(crate::submission::descriptor::host::TextureSide::of(view, placed.is_some())),
            };
            list.hair_trace.view(view, side);
            if let Some(copy) = &side.copy {
                crate::textures::resource::shown_again(copy);
            }
            #[cfg(feature = "diagnostics")]
            if let Some(copy) = &side.copy {
                drawstat::add(drawstat::TEXTURE_RESOLVED, 1);
                let d = unsafe { copy.texture.GetDesc() };
                crate::diag::tan_pool::record_texture_write(*resource as usize, &d);
            }
            if let Some(copy) = &side.copy {
                list.uses(*resource as This, copy, UNORDERED_ACCESS);
                match &side.twin {
                    Some(twin) => list.holds_twin(twin),
                    None => CAST_USE.with_borrow_mut(|c| c.wrote(*resource)),
                }
            }
        }
        _ => {}
    }
    #[cfg(feature = "diagnostics")]
    drawstat::add(found, 1);
    steady
}

#[cfg(test)]
mod tests {
    use super::{SHADER_READ, stays_readable};
    use crate::submission::descriptor::host::TextureSide;
    use crate::submission::draw::{DEPTH_READ, DEPTH_WRITE};

    const DEPTH_STENCIL: u32 = 0x2;

    #[test]
    fn a_depth_texture_read_stays_ready_unless_the_switch_is_off() {
        let side = TextureSide::default();
        assert!(!stays_readable(&side, false, DEPTH_STENCIL, None, false));
        assert!(stays_readable(&side, false, DEPTH_STENCIL, None, true));
        for sticky in [false, true] {
            assert!(stays_readable(&side, false, 0, None, sticky));
            assert!(!stays_readable(&side, true, 0, None, sticky));
        }
    }

    #[test]
    fn only_a_write_ends_what_a_read_made_ready() {
        use crate::host::use_class;
        assert_eq!(use_class(DEPTH_READ), use_class(SHADER_READ));
        assert_ne!(use_class(DEPTH_WRITE), use_class(SHADER_READ));
    }

    #[test]
    fn a_texture_that_goes_back_to_its_rest_stays_ready_only_if_it_rests_readable() {
        let side = TextureSide::default();
        for flags in [0, DEPTH_STENCIL] {
            for rest in [0, 0x8, DEPTH_WRITE, DEPTH_READ, 0x40, 0x80, 0x800] {
                assert!(!stays_readable(&side, false, flags, Some(rest), true), "{rest:#x}");
            }
            for rest in [SHADER_READ, SHADER_READ | DEPTH_READ] {
                assert!(stays_readable(&side, false, flags, Some(rest), true), "{rest:#x}");
            }
        }
    }

    #[test]
    fn a_cast_or_aliased_texture_is_made_readable_at_every_bind() {
        for flags in [0, DEPTH_STENCIL] {
            let cast = TextureSide { cast: true, ..TextureSide::default() };
            assert!(!stays_readable(&cast, false, flags, None, true));
            let aliased = TextureSide { alias: Some(1), ..TextureSide::default() };
            for sticky in [false, true] {
                assert!(!stays_readable(&aliased, false, flags, None, sticky));
            }
        }
    }
}
