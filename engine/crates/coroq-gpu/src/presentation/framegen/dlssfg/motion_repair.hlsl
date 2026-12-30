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
Texture2D<float> t_costs : register(t2);
Texture2D<float4> t_verdict : register(t3);
#if PASS == 0
RWTexture2D<float> u_out : register(u0);
#elif PASS == 1
RWTexture2D<float4> u_out : register(u0);
#else
RWTexture2D<float2> u_out : register(u0);
RWByteAddressBuffer u_counts : register(u1);
groupshared uint g_counts[4];
#endif

static const float CAP = 64.0;

bool finite(float v) { return (asuint(v) & 0x7f800000u) != 0x7f800000u; }

bool sane(float2 t) {
    return finite(t.x) && finite(t.y) && abs(t.x) < 2.0 * c_size.x && abs(t.y) < 2.0 * c_size.y;
}

float3 out_of(float3 v, float3 r0, float3 r1, float3 r2) { return v.x * r0 + v.y * r1 + v.z * r2; }
float3 into(float3 v, float3 r0, float3 r1, float3 r2) { return float3(dot(v, r0), dot(v, r1), dot(v, r2)); }

float3 turned(float3 r, float s, float c) {
    float3 a = c_axis.xyz;
    return r * c + cross(a, r) * s + a * (dot(a, r) * (1.0 - c));
}

float3 seen(float2 p, float d) {
    float z = c_depth.y / (d + c_depth.x);
    float2 ndc = float2(2.0 * p.x / c_size.x - 1.0, 1.0 - 2.0 * p.y / c_size.y);
    float3 v = float3(ndc.x / c_proj.x * z, ndc.y / c_proj.y * z, -z);
    return out_of(v, c_now0.xyz, c_now1.xyz, c_now2.xyz) + c_moved.xyz;
}

bool shown(float3 o, float3 r0, float3 r1, float3 r2, out float2 u) {
    float3 v = into(o, r0, r1, r2);
    u = float2(0.0, 0.0);
    if (!finite(v.z) || -v.z <= 1e-4) return false;
    float2 ndc = float2(c_proj.z * v.x, c_proj.w * v.y) / -v.z;
    u = float2((ndc.x * 0.5 + 0.5) * c_size.x, (0.5 - ndc.y * 0.5) * c_size.y);
    return finite(u.x) && finite(u.y);
}

float3 ray(float2 p, float3 r0, float3 r1, float3 r2) {
    float2 ndc = float2(2.0 * p.x / c_size.x - 1.0, 1.0 - 2.0 * p.y / c_size.y);
    return out_of(float3(ndc.x / c_proj.z, ndc.y / c_proj.w, -1.0), r0, r1, r2);
}

uint2 texel_of(uint gx, uint gy) {
    uint w = (uint)c_size.x;
    uint h = (uint)c_size.y;
    return uint2(gx * w / c_grid.x + w / (2u * c_grid.x), gy * h / c_grid.y + h / (2u * c_grid.y));
}

#if PASS == 0
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint n = c_grid.z;
    if (id.x >= n) return;
    float s, c;
    sincos((float)id.x / (float)(n - 1u) * c_depth.z, s, c);
    float3 r0 = turned(c_now0.xyz, s, c);
    float3 r1 = turned(c_now1.xyz, s, c);
    float3 r2 = turned(c_now2.xyz, s, c);
    float sum = 0.0;
    [loop] for (uint gy = 0u; gy < c_grid.y; gy++) {
        [loop] for (uint gx = 0u; gx < c_grid.x; gx++) {
            uint2 at = texel_of(gx, gy);
            float2 t = t_vectors.Load(int3(at, 0)).xy * c_size.zw;
            if (sane(t)) {
                float2 p = float2(at) + 0.5;
                float2 u;
                float e = CAP;
                if (shown(seen(p, t_depth.Load(int3(at, 0)).r), r0, r1, r2, u)) e = min(length(u - p - t), CAP);
                sum += e;
            }
        }
    }
    u_out[uint2(id.x, 0u)] = sum;
}
#elif PASS == 1
[numthreads(1, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint n = c_grid.z;
    uint best = 0u;
    float least = 3.0e38;
    [loop] for (uint i = 0u; i < n; i++) {
        float e = t_costs.Load(int3(i, 0, 0)).r;
        if (e < least) { least = e; best = i; }
    }
    float part = (float)best / (float)(n - 1u);
    float s, c;
    sincos(part * c_depth.z, s, c);
    float3 r0 = turned(c_now0.xyz, s, c);
    float3 r1 = turned(c_now1.xyz, s, c);
    float3 r2 = turned(c_now2.xyz, s, c);
    float count = 0.0;
    float with_before = 0.0;
    float with_part = 0.0;
    [loop] for (uint gy = 0u; gy < c_grid.y; gy++) {
        [loop] for (uint gx = 0u; gx < c_grid.x; gx++) {
            uint2 at = texel_of(gx, gy);
            float2 t = t_vectors.Load(int3(at, 0)).xy * c_size.zw;
            if (sane(t)) {
                count += 1.0;
                float2 p = float2(at) + 0.5;
                float3 o = seen(p, t_depth.Load(int3(at, 0)).r);
                float2 u;
                if (shown(o, c_before0.xyz, c_before1.xyz, c_before2.xyz, u)) {
                    float2 v = u - p;
                    if (length(v - t) <= max(3.0, 0.03 * length(v))) with_before += 1.0;
                }
                if (shown(o, r0, r1, r2, u)) {
                    float2 v = u - p;
                    if (length(v - t) <= max(3.0, 0.03 * length(v))) with_part += 1.0;
                }
            }
        }
    }
    float whole = (float)(c_grid.x * c_grid.y);
    float a1 = with_before / max(count, 1.0);
    float af = with_part / max(count, 1.0);
    float odd = 1.0 - count / whole;
    float mode = 0.0;
    if (count < 24.0) mode = odd > 0.5 ? 2.0 : 0.0;
    else if (a1 >= 0.25 && a1 >= af - 0.05) mode = 0.0;
    else if (af >= 0.25) mode = 1.0;
    else if (odd >= 0.2 || c_depth.z >= 0.05) mode = 2.0;
    u_out[uint2(0u, 0u)] = float4(mode, part, a1, af);
}
#else
float2 corrected(uint2 at, out uint why) {
    why = 0u;
    float4 said = t_verdict.Load(int3(0, 0, 0));
    float2 raw = t_vectors.Load(int3(at, 0)).xy;
    float2 t = raw * c_size.zw;
    bool ok = sane(t);
    if (said.x < 0.5 && ok) return raw;
    float2 p = float2(at) + 0.5;
    float2 u;
    float2 v = ok ? t : float2(0.0, 0.0);
    if (shown(seen(p, t_depth.Load(int3(at, 0)).r), c_before0.xyz, c_before1.xyz, c_before2.xyz, u)) {
        float2 still = u - p;
        v = still;
        if (said.x > 0.5 && said.x < 1.5 && ok) {
            float s, c;
            sincos(said.y * c_depth.z, s, c);
            float3 dir = ray(p + t, turned(c_now0.xyz, s, c), turned(c_now1.xyz, s, c), turned(c_now2.xyz, s, c));
            float2 u2;
            if (shown(dir, c_before0.xyz, c_before1.xyz, c_before2.xyz, u2)) {
                float2 own = u2 - p;
                if (length(own - still) > max(6.0, 0.04 * length(still))) v = own;
            }
        }
    }
    if (!sane(v)) v = ok ? t : float2(0.0, 0.0);
    if (!ok) why = finite(t.x) && finite(t.y) ? 2u : 1u;
    else if (length(v - t) > 0.5) why = 3u;
    float2 result = v / c_size.zw;
    return finite(result.x) && finite(result.y) ? result : float2(0.0, 0.0);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint here : SV_GroupIndex, uint3 group : SV_GroupID) {
    if (here < 4u) g_counts[here] = 0u;
    GroupMemoryBarrierWithGroupSync();
    if (id.x < (uint)c_size.x && id.y < (uint)c_size.y) {
        uint why;
        u_out[id.xy] = corrected(id.xy, why);
        if (why != 0u) InterlockedAdd(g_counts[why], 1u);
    }
    GroupMemoryBarrierWithGroupSync();
    if (here == 0u && all(group.xy == 0u)) u_counts.InterlockedAdd(0u, 1u);
    if (here > 0u && here < 4u && g_counts[here] != 0u) u_counts.InterlockedAdd(4u * here, g_counts[here]);
}
#endif
