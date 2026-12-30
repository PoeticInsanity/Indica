// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer C : register(b0) {
    float4 c_size;
    float4 c_proj;
    float4 c_depth;
    float4 c_now0;
    float4 c_now1;
    float4 c_now2;
    float4 c_before0;
    float4 c_before1;
    float4 c_before2;
    float4 c_moved;
    float4 c_axis;
    uint4 c_grid;
};
Texture2D<float> t_depth : register(t0);
Texture2D<float2> t_vectors : register(t1);
RWTexture2D<float> u_out : register(u0);

bool finite(float v) { return (asuint(v) & 0x7f800000u) != 0x7f800000u; }

float3 before_sees(float3 v) { return float3(dot(v, c_before0.xyz), dot(v, c_before1.xyz), dot(v, c_before2.xyz)); }

float2 on_screen(float3 v) {
    float2 ndc = float2(c_proj.z * v.x, c_proj.w * v.y) / -v.z;
    return float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * c_size.xy;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 at = id.xy;
    if (any(at >= uint2(c_size.xy))) return;
    float d = t_depth[at];
    u_out[at] = d;
    float z = c_depth.y / (d + c_depth.x);
    if (d <= 0.0 || !finite(z) || z <= 0.0) return;
    float2 p = float2(at) + 0.5;
    float2 ndc = float2(2.0 * p.x / c_size.x - 1.0, 1.0 - 2.0 * p.y / c_size.y);
    float3 v = float3(ndc / c_proj.xy * z, -z);
    float3 there = v.x * c_now0.xyz + v.y * c_now1.xyz + v.z * c_now2.xyz;
    float3 still = before_sees(there + c_moved.xyz);
    float3 along = before_sees(there);
    float2 was = p + t_vectors[at] * c_size.zw;
    if (still.z >= -1e-4 || along.z >= -1e-4 || !finite(was.x) || !finite(was.y)) return;
    float2 from = on_screen(along);
    float2 way = on_screen(still) - from;
    float far = dot(way, way);
    float share = lerp(1.0, clamp(dot(was - from, way) / max(far, 1e-6), -1.0, 3.0), far / (far + 0.25));
    float then = clamp(lerp(-along.z, -still.z, share), 0.5 * z, 2.0 * z);
    u_out[at] = max(c_depth.y / then - c_depth.x, 0.0);
}
