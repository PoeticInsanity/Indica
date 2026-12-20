// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "../../../../../../shaders/replace/trace_shadow_rays.hlsli"

cbuffer Pass : register(b0, space0)
{
    uint slot;
    float tmax;
    uint2 unused;
    float4 origin;
    float4 direction;
};
RWByteAddressBuffer traced : register(u0, space0);
SamplerState body_sampler : register(s0, space0);

[numthreads(1, 1, 1)]
void main()
{
    ShadowRaysPass shadow_pass = (ShadowRaysPass)0;
    ShadowRaysHit hit = shadow_rays_miss(tmax);
    if (heap_structure_at(slot))
    {
        RaytracingAccelerationStructure structure = ResourceDescriptorHeap[slot];
        hit = shadow_rays_trace(structure, origin.xyz, 0.0f, direction.xyz, tmax, shadow_pass, body_sampler);
    }
    traced.Store4(0, uint4(hit.hit ? 1u : 0u, asuint(hit.t), hit.primitive, hit.kind));
}
