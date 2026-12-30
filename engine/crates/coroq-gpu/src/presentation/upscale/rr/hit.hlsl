// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
    uint flags;
    uint water_size;
    float near_plane;
    float far_plane;
    uint2 hit_size;
};

static const uint WATER_KEPT = 32u;
static const uint WATER_HIT = 64u;
static const uint FROM_THE_EYE = 1u;
static const float ROUGH_DISTANCE = 64.0;
static const float FARTHEST = 1000.0;
static const float SKY_DISTANCE = 65504.0;
static const float NEAREST = 0.05;
static const float MISSED = 9999.0;
static const uint FILTER_BILATERAL = 0u;
static const uint FILTER_NEAREST = 1u;
static const uint FILTER_LEGACY = 2u;

#if defined(SNAPSHOT)

Texture2D<float4> hit_source : register(t0);
RWTexture2D<float> hit_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    float d = abs(hit_source.Load(int3(id.xy, 0)).x);
    hit_out[id.xy] = (flags & FROM_THE_EYE) != 0u ? -d : d;
}

#elif defined(WATER_SNAPSHOT)

static const float TITLE_MISS = 10000.0;
static const uint NO_RAY = 0x20000000u;

Texture2D<float4> hit_source : register(t0);
Texture2D<uint> rays_in : register(t1);
RWTexture2D<float> hit_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    float raw = hit_source.Load(int3(id.xy, 0)).x;
    float met = raw >= 0.0 ? clamp(raw, NEAREST, TITLE_MISS) : TITLE_MISS;
    hit_out[id.xy] = (rays_in.Load(int3(id.xy, 0)) & NO_RAY) == 0u ? met : 0.0;
}

#else

Texture2D<float4> normals_in : register(t0);
Texture2D<float> hit_in : register(t1);
Texture2D<float> depth_in : register(t2);
Texture2D<uint4> water_in : register(t3);
Texture2D<float> water_hit_in : register(t4);
RWTexture2D<float> hit_out : register(u0);

float linear_depth(float d)
{
    float rz = (flags & 2u) != 0u ? d : 1.0 - d;
    bool valid = rz > 1e-6 && isfinite(rz);
    return valid ? (near_plane * far_plane) / (near_plane + rz * (far_plane - near_plane)) : 0.0;
}

int2 depth_tap(int2 q, uint2 traced, int2 full_max)
{
    return clamp(int2(((2u * uint2(q) + 1u) * size - 1u) / (2u * traced)), int2(0, 0), full_max);
}

float ray_length(float kept, float depth)
{
    float d = abs(kept);
    bool from_the_eye = kept < 0.0 && d < MISSED;
    bool of_this_surface = depth > 0.0 && d - depth >= -max(depth * 0.04, 0.08);
    bool told = isfinite(kept) && d > 0.001 && (!from_the_eye || of_this_surface);
    float ray = from_the_eye ? max(d - depth, NEAREST) : d;
    return told ? ray : 0.0;
}

float legacy(uint2 id, float4 g)
{
    bool surface = any(g.xyz != 0.0) && all(isfinite(g));
    float rough = surface ? saturate(g.w) : 1.0;
    float hit = ROUGH_DISTANCE;
    if ((flags & 1u) != 0u && rough < 0.48 && hit_size.x > 0u && hit_size.y > 0u)
    {
        int2 hit_max = int2(int(hit_size.x) - 1, int(hit_size.y) - 1);
        int2 full_max = int2(int(size.x) - 1, int(size.y) - 1);
        float2 uv = (float2(id.xy) + 0.5) / float2(size);
        int2 hc = clamp(int2(floor(uv * float2(hit_size))), int2(0, 0), hit_max);
        bool has_depth = (flags & 4u) != 0u;
        float zc = has_depth ? linear_depth(depth_in.Load(int3(id.xy, 0))) : 0.0;
        float eps = zc > 0.0 ? max(zc * 0.04, 0.08) : 1e9;
        float inv_sum = 0.0;
        float w_sum = 0.0;
        [unroll] for (int dy = -2; dy <= 2; ++dy)
        {
            [unroll] for (int dx = -2; dx <= 2; ++dx)
            {
                int2 q = clamp(hc + int2(dx, dy), int2(0, 0), hit_max);
                float zq = has_depth ? linear_depth(depth_in.Load(int3(depth_tap(q, hit_size, full_max), 0))) : 0.0;
                float d = ray_length(hit_in.Load(int3(q, 0)), zq);
                if (d <= 0.0)
                    continue;
                float w = (dx == 0 && dy == 0) ? 3.0 : 1.0 / (1.0 + 0.5 * float(dx * dx + dy * dy));
                if (has_depth && zc > 0.0 && (dx != 0 || dy != 0) && (zq <= 0.0 || abs(zq - zc) > eps))
                    continue;
                inv_sum += w / clamp(d, 0.12, ROUGH_DISTANCE);
                w_sum += w;
            }
        }
        if (inv_sum > 0.0)
            hit = lerp(ROUGH_DISTANCE, clamp(w_sum / inv_sum, 0.12, ROUGH_DISTANCE), saturate((0.48 - rough) / 0.12));
    }
    return hit;
}

float filtered(Texture2D<float> hits, uint2 traced, uint2 id, float4 g, uint mode)
{
    float rough = saturate(g.w);
    float3 normal = g.xyz;
    float max_hit = (isfinite(far_plane) && far_plane > 1.0) ? min(far_plane, FARTHEST) : FARTHEST;
    float hit = 0.0;
    if ((flags & 1u) != 0u && rough < 0.85 && traced.x > 0u && traced.y > 0u)
    {
        int2 hit_max = int2(int(traced.x) - 1, int(traced.y) - 1);
        int2 full_max = int2(int(size.x) - 1, int(size.y) - 1);
        float2 uv = (float2(id.xy) + 0.5) / float2(size);
        int2 hc = clamp(int2(floor(uv * float2(traced))), int2(0, 0), hit_max);
        bool has_depth = (flags & 4u) != 0u;
        if (mode == FILTER_NEAREST)
        {
            float zq = has_depth ? linear_depth(depth_in.Load(int3(depth_tap(hc, traced, full_max), 0))) : 0.0;
            float d = ray_length(hits.Load(int3(hc, 0)), zq);
            if (d > 0.0)
                hit = d >= MISSED ? max_hit : clamp(d, NEAREST, max_hit);
        }
        else
        {
            float zc = has_depth ? linear_depth(depth_in.Load(int3(id.xy, 0))) : 0.0;
            float eps = zc > 0.0 ? max(zc * 0.04, 0.08) : 1e9;
            float d_sum = 0.0;
            float w_sum = 0.0;
            bool center_miss = false;
            uint miss_count = 0u;
            [unroll] for (int dy = -1; dy <= 1; ++dy)
            {
                [unroll] for (int dx = -1; dx <= 1; ++dx)
                {
                    int2 q = hc + int2(dx, dy);
                    if (q.x < 0 || q.y < 0 || q.x > hit_max.x || q.y > hit_max.y)
                        continue;
                    int2 dq = depth_tap(q, traced, full_max);
                    float zq = has_depth ? linear_depth(depth_in.Load(int3(dq, 0))) : 0.0;
                    float d = ray_length(hits.Load(int3(q, 0)), zq);
                    if (d <= 0.0)
                        continue;
                    if (dx != 0 || dy != 0)
                    {
                        if (has_depth && zc > 0.0 && (zq <= 0.0 || abs(zq - zc) > eps))
                            continue;
                        float4 gq = normals_in.Load(int3(dq, 0));
                        if (!all(isfinite(gq)) || !any(gq.xyz != 0.0))
                            continue;
                        if (dot(normal, gq.xyz) < 0.90)
                            continue;
                    }
                    if (d >= MISSED)
                    {
                        if (dx == 0 && dy == 0)
                            center_miss = true;
                        miss_count += 1u;
                        continue;
                    }
                    float w = (dx == 0 && dy == 0) ? 4.0 : ((dx == 0 || dy == 0) ? 2.0 : 1.0);
                    d_sum += w * clamp(d, NEAREST, max_hit);
                    w_sum += w;
                }
            }
            if (center_miss)
                hit = max_hit;
            else if (w_sum > 0.0)
                hit = clamp(d_sum / w_sum, NEAREST, max_hit);
            else if (miss_count > 0u)
                hit = max_hit;
        }
    }
    return hit;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    bool on_water = (flags & WATER_KEPT) != 0u && water_in.Load(int3(id.xy, 0)).z != 0u;
    if (on_water && (flags & WATER_HIT) == 0u)
    {
        hit_out[id.xy] = 0.0;
        return;
    }
    float4 g = normals_in.Load(int3(id.xy, 0));
    uint mode = (flags >> 3u) & 3u;
    if (on_water)
    {
        uint2 traced = uint2(water_size & 0xFFFFu, water_size >> 16u);
        hit_out[id.xy] = all(isfinite(g)) ? filtered(water_hit_in, traced, id.xy, g, mode) : 0.0;
        return;
    }
    if (mode == FILTER_LEGACY)
    {
        hit_out[id.xy] = legacy(id.xy, g);
        return;
    }
    bool finite = all(isfinite(g));
    if (finite && !any(g.xyz != 0.0))
    {
        hit_out[id.xy] = (flags & 1u) != 0u ? SKY_DISTANCE : 0.0;
        return;
    }
    hit_out[id.xy] = finite ? filtered(hit_in, hit_size, id.xy, g, mode) : 0.0;
}

#endif
