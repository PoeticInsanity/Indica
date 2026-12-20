use coroq_shader::{ResourceType, RootType};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_SRV_DIMENSION_TEXTURE2D, D3D12_UAV_DIMENSION_TEXTURE2D,
};

use super::{Root, State};
use crate::device::object::This;
use crate::host::vendor_profile::{self, Lever};
use crate::pipeline::host::HostPipeline;
use crate::pipeline::translator::{self, Translator};
use crate::submission::descriptor::View;

const RESOLVE: &str = "9a33a94e28209a2f";
const RECORD_DISTANCE: u64 = 64;

type Extent = (u64, u32);

pub(super) struct Records {
    pub buffer_start: u64,
    pub address: u64,
    pub bytes: u64,
}

pub(super) struct FullRecord {
    pub address: u64,
    pub needs_split: bool,
}

fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let lever = Lever::GiUltraWater;
        let asked = vendor_profile::state(
            lever,
            std::env::var(lever.switch()).ok().as_deref(),
            vendor_profile::vendor(),
        ) == Some(true);
        let rules = translator::chosen() == Translator::Current;
        tracing::info!(
            on = asked && rules,
            "water reflections: the full-resolution temporal resolve takes the full-resolution record{} \
             (COROQ_GI_ULTRA_WATER)",
            if asked && !rules {
                ", not with COROQ_TRANSLATOR=next"
            } else {
                ""
            }
        );
        asked && rules
    })
}

fn needs_split((width, height): Extent) -> bool {
    let tiles = width.div_ceil(16).saturating_mul(u64::from(height.div_ceil(16)));
    tiles > u64::from(crate::submission::indirect::GROUPS_PER_PART / 4)
}

type Layout = (Extent, Extent, bool);

fn first_layout(seen: &[std::sync::OnceLock<Layout>], layout: Layout) -> bool {
    for slot in seen {
        let mut first = false;
        let saved = slot.get_or_init(|| {
            first = true;
            layout
        });
        if *saved == layout {
            return first;
        }
    }
    false
}

fn full_record(records: &Records, (start, bytes): (u64, u64), traced: Extent, written: Extent) -> Option<u64> {
    if traced != written || traced.0 == 0 || traced.1 == 0 || records.bytes < 12 {
        return None;
    }
    let offset = records.address.checked_sub(start)?;
    if offset % 4 != 0 || offset.checked_add(records.bytes)? > bytes {
        return None;
    }
    let at = records.address.checked_sub(RECORD_DISTANCE)?;
    (at >= start && at >= records.buffer_start).then_some(at)
}

fn view_handle(heap: &crate::submission::descriptor::Heap, table: u64, offset_dwords: u32) -> Option<u64> {
    let handle = table.checked_add(u64::from(offset_dwords) * 4)?;
    (heap.handle(heap.index(handle)?)? == handle).then_some(handle)
}

impl State {
    pub(super) fn water_arguments(
        &self,
        pipeline: &HostPipeline,
        records: &Records,
        span: (u64, u64),
    ) -> Option<FullRecord> {
        let stage = pipeline.stages.first()?;
        if !stage.shader.hash.eq_ignore_ascii_case(RESOLVE) || !enabled() {
            return None;
        }
        let &Root::Table(table) = self.roots_ref(true).get(1)? else {
            return None;
        };
        let heap = self.heap_of(table)?;
        if heap.samplers() {
            return None;
        }
        let extent = |offset: u32, kind| -> Option<Extent> {
            if !stage
                .translated()
                .used
                .iter()
                .any(|u| u.root == RootType::Table && u.slot == 1 && u.kind == kind && u.table_offset_dwords == offset)
            {
                return None;
            }
            let handle = view_handle(heap, table, offset)?;
            let view = crate::submission::descriptor::view(handle)?;
            let view = crate::submission::descriptor::host::placed_texture(&view).unwrap_or(view);
            let (resource, mip) = match (kind, view) {
                (ResourceType::Srv, View::Shader(r, None)) | (ResourceType::Uav, View::Unordered(r, _, None)) => (r, 0),
                (ResourceType::Srv, View::Shader(r, Some(d))) if d[1] == D3D12_SRV_DIMENSION_TEXTURE2D.0 as u32 => {
                    (r, d[4])
                }
                (ResourceType::Uav, View::Unordered(r, _, Some(d)))
                    if d[1] == D3D12_UAV_DIMENSION_TEXTURE2D.0 as u32 =>
                {
                    (r, d[2])
                }
                _ => return None,
            };
            let copy = crate::textures::resource::host_copy(resource as This)?;
            let desc = unsafe { copy.texture.GetDesc() };
            if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || mip >= u32::from(desc.MipLevels) {
                return None;
            }
            Some((
                desc.Width.checked_shr(mip)?.max(1),
                desc.Height.checked_shr(mip)?.max(1),
            ))
        };
        let traced = extent(104, ResourceType::Srv)?;
        let written = extent(128, ResourceType::Uav)?;
        let record = full_record(records, span, traced, written);
        static SEEN: [std::sync::OnceLock<Layout>; 16] = [const { std::sync::OnceLock::new() }; 16];
        if first_layout(&SEEN, (traced, written, record.is_some())) {
            let ray_ids = extent(48, ResourceType::Srv);
            let packed_output = extent(144, ResourceType::Uav);
            tracing::info!(
                ?traced,
                ?written,
                full_record = record.is_some(),
                split_grid = record.is_some() && needs_split(written),
                ?ray_ids,
                ?packed_output,
                "water reflections: temporal resolve"
            );
        }
        record.map(|address| FullRecord {
            address,
            needs_split: needs_split(written),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_resolve_preserves_tile_quarters_across_the_group_limit() {
        let part = crate::submission::indirect::GROUPS_PER_PART;
        assert!(!needs_split((127 * 16, 129 * 16)));
        assert!(needs_split((2048, 2048)));
        assert!(!needs_split((1920, 1080)));
        assert!(needs_split((3840, 2160)));
        for tiles in [16_383, 16_384, 240 * 135, 240 * 136] {
            let groups = tiles * 4;
            assert!(groups <= crate::submission::indirect::SPLIT * part);
            let mut seen = vec![0u8; tiles as usize];
            for base in (0..groups).step_by(part as usize) {
                for local in 0..part.min(groups - base) {
                    let group = local + base;
                    let mask = &mut seen[(group >> 2) as usize];
                    let quarter = 1 << (group & 3);
                    assert_eq!(*mask & quarter, 0);
                    *mask |= quarter;
                }
            }
            assert!(seen.iter().all(|&mask| mask == 0xf));
        }
    }

    #[test]
    fn water_views_require_complete_slots_in_the_bound_heap() {
        let heap = crate::submission::descriptor::test_view_heap();
        let table = heap.end() - 32 - 144 * 4;
        for offset in [48, 104, 128, 144] {
            assert_eq!(view_handle(&heap, table, offset), Some(table + u64::from(offset) * 4));
        }
        assert!(heap.index(heap.end() - 4).is_some());
        assert_eq!(view_handle(&heap, table + 28, 144), None);
        assert_eq!(view_handle(&heap, table + 32, 144), None);
        assert_eq!(view_handle(&heap, u64::MAX - 3, 104), None);
    }

    #[test]
    fn water_reports_distinct_layouts_and_record_changes_with_a_limit() {
        let seen = [const { std::sync::OnceLock::new() }; 3];
        let full = (1280, 720);
        let half = (640, 360);
        assert!(first_layout(&seen, (half, full, false)));
        assert!(!first_layout(&seen, (half, full, false)));
        assert!(first_layout(&seen, (full, full, false)));
        assert!(first_layout(&seen, (full, full, true)));
        assert!(!first_layout(&seen, (half, full, false)));
        assert!(!first_layout(&seen, ((960, 540), (1920, 1080), false)));
    }

    #[test]
    fn water_record_requires_equal_nonzero_extents_and_both_records_in_one_buffer() {
        let full = (1920, 1080);
        let args = |address, bytes, buffer_start| Records {
            address,
            bytes,
            buffer_start,
        };
        let record = |offset: u64, traced| full_record(&args(4096 + offset, 12, 4096), (4096, 96), traced, full);
        assert_eq!(record(64, full), Some(4096));
        assert_eq!(record(84, full), Some(4116));
        for offset in [0, 60, 65, 88] {
            assert_eq!(record(offset, full), None);
        }
        for traced in [(960, 540), (960, 1080), (1920, 540)] {
            assert_eq!(record(64, traced), None);
        }
        assert_eq!(full_record(&args(4160, 12, 4160), (4096, 96), full, full), None);
        assert_eq!(full_record(&args(64, 12, 0), (0, 96), (0, 0), (0, 0)), None);
        assert_eq!(full_record(&args(32, 12, 0), (0, 96), full, full), None);
        assert_eq!(full_record(&args(64, 8, 0), (0, 96), full, full), None);
        assert_eq!(full_record(&args(u64::MAX - 3, 12, 0), (0, u64::MAX), full, full), None);
    }
}
