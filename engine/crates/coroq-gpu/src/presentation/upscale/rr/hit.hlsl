// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
    uint flags;
    uint unused;
    float near_plane;
    float far_plane;
    uint2 hit_size;
};

static const float ROUGH_DISTANCE = 64.0;

#ifdef SNAPSHOT

Texture2D<float4> hit_source : register(t0);
RWTexture2D<float> hit_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    hit_out[id.xy] = hit_source.Load(int3(id.xy, 0)).x;
}

#else

Texture2D<float4> normals_in : register(t0);
Texture2D<float> hit_in : register(t1);
Texture2D<float> depth_in : register(t2);
RWTexture2D<float> hit_out : register(u0);

float linear_depth(float d)
{
    float rz = (flags & 2u) != 0u ? d : 1.0 - d;
    bool valid = rz > 1e-6 && isfinite(rz);
    return valid ? (near_plane * far_plane) / (near_plane + rz * (far_plane - near_plane)) : 0.0;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    float4 g = normals_in.Load(int3(id.xy, 0));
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
                float raw = hit_in.Load(int3(q, 0));
                float d = abs(raw);
                if (!isfinite(raw) || d <= 0.001)
                    continue;
                float w = (dx == 0 && dy == 0) ? 3.0 : 1.0 / (1.0 + 0.5 * float(dx * dx + dy * dy));
                if (has_depth && zc > 0.0 && (dx != 0 || dy != 0))
                {
                    int2 dq = clamp(int2(((2u * uint2(q) + 1u) * size - 1u) / (2u * hit_size)), int2(0, 0), full_max);
                    float zq = linear_depth(depth_in.Load(int3(dq, 0)));
                    if (zq <= 0.0 || abs(zq - zc) > eps)
                        continue;
                }
                inv_sum += w / clamp(d, 0.12, ROUGH_DISTANCE);
                w_sum += w;
            }
        }
        if (inv_sum > 0.0)
            hit = lerp(ROUGH_DISTANCE, clamp(w_sum / inv_sum, 0.12, ROUGH_DISTANCE), saturate((0.48 - rough) / 0.12));
    }
    hit_out[id.xy] = hit;
}

#endif
