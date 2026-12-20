// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{This, c_void};
use crate::host::HostList;
use crate::submission::barriers::{
    self, ACCESS_SHADER_RESOURCE, LAYOUT_UNORDERED_ACCESS, TextureBarrier,
};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D,
    D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE,
};
use windows::core::Interface;

pub(super) fn super_bias() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = super_bias_by(std::env::var("COROQ_DLSS_REACTIVE").ok().as_deref());
        tracing::info!(on, "DLSS Super Resolution: the title's reactive mask as the current-colour bias (COROQ_DLSS_REACTIVE)");
        on
    })
}

fn super_bias_by(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true"))
}

#[derive(Debug, PartialEq, Eq)]
enum Access {
    Omit,
    Read,
    Transition,
}

fn access(desc: &D3D12_RESOURCE_DESC, render: [u32; 2], alias: bool, layout: u32) -> Access {
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.MipLevels != 1
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
        || render.contains(&0)
        || desc.Width < u64::from(render[0])
        || desc.Height < render[1]
        || desc
            .Flags
            .contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
    {
        return Access::Omit;
    }
    if alias || barriers::layout_permits(layout, ACCESS_SHADER_RESOURCE) {
        Access::Read
    } else if layout == LAYOUT_UNORDERED_ACCESS {
        Access::Transition
    } else {
        Access::Omit
    }
}

pub(super) struct Mask<'a> {
    pub(super) resource: Option<*mut c_void>,
    list: &'a HostList,
    back: Option<TextureBarrier>,
}

impl Drop for Mask<'_> {
    fn drop(&mut self) {
        if let Some(back) = self.back.take() {
            barriers::record_textures(&self.list.list, &[back]);
        }
    }
}

pub(super) fn none(list: &HostList) -> Mask<'_> {
    Mask { list, resource: None, back: None }
}

pub(super) fn bind(list: &HostList, resource: This, render: [u32; 2]) -> Mask<'_> {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var_os("COROQ_DLSS_MASK_LAYOUT").is_none_or(|v| v != "0")
    });
    let mut mask = Mask {
        list,
        resource: None,
        back: None,
    };
    if !*ON {
        mask.resource = super::input(list, resource);
        return mask;
    }
    let Some((texture, alias)) = super::resolved_input(list, resource) else {
        return mask;
    };
    let Some(copy) = crate::textures::resource::host_copy_made(resource) else {
        return mask;
    };
    if copy.texture.as_raw() != texture.as_raw() {
        return mask;
    }
    let desc = unsafe { texture.GetDesc() };
    let layout = list.layout_here(&copy, 0);
    match access(&desc, render, alias, layout) {
        Access::Omit => return mask,
        Access::Read => {}
        Access::Transition => {
            let [there, back] =
                barriers::around(texture, barriers::WHOLE, layout, ACCESS_SHADER_RESOURCE);
            barriers::record_textures(&list.list, &[there]);
            mask.back = Some(back);
        }
    }
    mask.resource = Some(texture.as_raw());
    mask
}

#[cfg(test)]
mod super_bias_tests {
    use super::super_bias_by;

    #[test]
    fn the_reactive_mask_is_left_out_unless_asked() {
        assert!(!super_bias_by(None) && !super_bias_by(Some("0")) && !super_bias_by(Some("off")));
        assert!(super_bias_by(Some("1")) && super_bias_by(Some(" On ")));
    }
}
