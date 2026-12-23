use super::Stage;
use windows::Win32::Graphics::Direct3D12::*;

pub(super) fn reorder(params: &mut [D3D12_ROOT_PARAMETER1]) -> Vec<u32> {
    let mut next = 0;
    let mut positions: Vec<u32> = (0..params.len() as u32).collect();
    for at in 0..params.len() {
        if params[at].ParameterType == D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS {
            params[next..=at].rotate_right(1);
            positions[next..=at].rotate_right(1);
            next += 1;
        }
    }
    let mut indices = vec![0; positions.len()];
    for (new, old) in positions.into_iter().enumerate() {
        indices[old as usize] = new as u32;
    }
    indices
}

pub(super) fn prepare(
    params: &mut [D3D12_ROOT_PARAMETER1],
    stages: &mut [Stage],
    compute: bool,
    mesh: bool,
    graphics: Option<&super::GraphicsState>,
) -> D3D12_ROOT_SIGNATURE_FLAGS {
    prioritize(params, stages);
    let rectangles = graphics.is_some_and(|s| s.topology.0 == super::RECTANGLES);
    let meshes = crate::host::made().is_none_or(crate::host::Host::mesh_shaders);
    deny_absent(compute, mesh, stages.len() > 1, rectangles, meshes)
}

fn prioritize(params: &mut [D3D12_ROOT_PARAMETER1], stages: &mut [Stage]) {
    if stages.len() < 2 {
        return;
    }
    let indices = reorder(params);
    for stage in stages {
        if let Some((index, _)) = &mut stage.user_data {
            *index = indices[*index as usize];
        }
        for views in [
            &mut stage.root_cbvs,
            &mut stage.root_srvs,
            &mut stage.root_uavs,
        ] {
            for (_, index) in views {
                *index = indices[*index as usize];
            }
        }
        for index in &mut stage.direct_cbvs {
            *index = indices[*index as usize];
        }
        for (_, _, index) in &mut stage.promoted_cbvs {
            *index = indices[*index as usize];
        }
        for (_, _, _, _, index) in &mut stage.promoted_srvs {
            *index = indices[*index as usize];
        }
        for (_, _, _, _, index) in stage.promoted_table_srvs.iter_mut().chain(&mut stage.promoted_table_uavs) {
            *index = indices[*index as usize];
        }
        for (_, _, _, index) in &mut stage.promoted_samplers {
            *index = indices[*index as usize];
        }
        for bundle in stage.promoted_bundle.iter_mut().chain(&mut stage.promoted_uav_bundle) {
            bundle.param = indices[bundle.param as usize];
        }
    }
}

pub(super) fn deny_absent(
    compute: bool,
    mesh: bool,
    pixel: bool,
    rectangles: bool,
    meshes: bool,
) -> D3D12_ROOT_SIGNATURE_FLAGS {
    let mut flags = D3D12_ROOT_SIGNATURE_FLAG_DENY_HULL_SHADER_ROOT_ACCESS
        | D3D12_ROOT_SIGNATURE_FLAG_DENY_DOMAIN_SHADER_ROOT_ACCESS;
    if meshes {
        flags |= D3D12_ROOT_SIGNATURE_FLAG_DENY_AMPLIFICATION_SHADER_ROOT_ACCESS;
    }
    if compute || mesh {
        flags |= D3D12_ROOT_SIGNATURE_FLAG_DENY_VERTEX_SHADER_ROOT_ACCESS;
    }
    if meshes && !mesh {
        flags |= D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS;
    }
    if !pixel {
        flags |= D3D12_ROOT_SIGNATURE_FLAG_DENY_PIXEL_SHADER_ROOT_ACCESS;
    }
    if !rectangles || mesh || compute {
        flags |= D3D12_ROOT_SIGNATURE_FLAG_DENY_GEOMETRY_SHADER_ROOT_ACCESS;
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amdxc_root_visibility_preserves_active_stages() {
        let vs = D3D12_ROOT_SIGNATURE_FLAG_DENY_VERTEX_SHADER_ROOT_ACCESS;
        let ps = D3D12_ROOT_SIGNATURE_FLAG_DENY_PIXEL_SHADER_ROOT_ACCESS;
        let ms = D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS;
        let gs = D3D12_ROOT_SIGNATURE_FLAG_DENY_GEOMETRY_SHADER_ROOT_ACCESS;
        let rectangles = deny_absent(false, false, true, true, true);
        assert_eq!(rectangles & (vs | ps | ms | gs), ms);
        let mesh = deny_absent(false, true, false, false, true);
        assert_eq!(mesh & (vs | ps | ms | gs), vs | ps | gs);
        let cs = deny_absent(true, false, false, false, true);
        assert_eq!(cs & (vs | ps | ms | gs), vs | ps | ms | gs);
    }

    #[test]
    fn a_card_without_mesh_shaders_hears_of_none() {
        let of_meshes = D3D12_ROOT_SIGNATURE_FLAG_DENY_AMPLIFICATION_SHADER_ROOT_ACCESS | D3D12_ROOT_SIGNATURE_FLAG_DENY_MESH_SHADER_ROOT_ACCESS;
        for (compute, pixel, rectangles) in [(false, true, false), (false, false, false), (false, true, true), (true, false, false)] {
            let [with, without] = [true, false].map(|meshes| deny_absent(compute, false, pixel, rectangles, meshes));
            assert_eq!(without & of_meshes, D3D12_ROOT_SIGNATURE_FLAG_NONE);
            assert_eq!(with, without | of_meshes);
        }
    }
}
