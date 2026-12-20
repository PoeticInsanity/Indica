// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.

#ifndef SUN_AWAY_ALONE
#define SUN_AWAY_ALONE 1
#endif

#ifndef SUN_SPARSE
#define SUN_SPARSE 0
#endif

cbuffer UserData : register(b0, space0) { uint4 ud[4]; };

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);
RaytracingAccelerationStructure scene0 : register(t248, space1);
RaytracingAccelerationStructure scene1 : register(t249, space1);

SamplerState sampler_cloud : register(s1, space0);
SamplerState sampler_fibre : register(s2, space0);
SamplerState sampler_alpha : register(s3, space0);
#define SUN_SAMPLER_CLOUD sampler_cloud
#define SUN_SAMPLER_FIBRE sampler_fibre
#define SUN_SAMPLER_ALPHA sampler_alpha

#include "sun_surface.hlsli"

static const uint LIT = 0x0fffu;
static const uint DARK = 0x0f00u;

uint sun_pack(float vis)
{
    return 0x0f00u | uint(mad(255.0f, sqrt(clamp(vis, 0.0f, 1.0f)), 0.5f));
}

bool sun_same(float3 pos, float3 normal, float width, float3 other_pos, float3 other_normal)
{
    return (abs(dot(normal, other_pos - pos)) < width) && (dot(normal, other_normal) > 0.9f);
}

uint sun_coin(uint2 pair, uint frame)
{
    uint h = (pair.x * 0x8da6b343u) ^ ((pair.y >> 1u) * 0xd8163841u) ^ (frame * 0xcb1ab31fu);
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return h & 1u;
}

void sun_block_of(SunView v, uint group, uint lane)
{
    RWBuffer<float4> list = ResourceDescriptorHeap[v.list_slot];
    uint entry = WaveReadLaneFirst(asuint(list[min(v.list_base + (group >> 2u), 134217727u)].x));
    uint flags = (entry >> 16u) & 65535u;
    uint2 block = (uint2(entry & 255u, (entry >> 8u) & 255u) << 4u) + (uint2(group << 3u, group << 2u) & 8u);

    uint2 pair = block + uint2(lane & 7u, ((lane >> 3u) & 3u) << 1u);
    bool inside = (v.size.x > float(pair.x)) && (v.size.y > float(pair.y));
    bool shown = WaveActiveAnyTrue(inside);
    if (!shown)
    {
        return;
    }

    RWTexture2D<float4> info = ResourceDescriptorHeap[v.info_slot];
    uint prev_info = WaveReadLaneFirst(asuint(info[block >> 3u].x));
    bool tile_moving = (prev_info & 2u) != 0u;

#if SUN_SPARSE
    uint k = sun_coin(pair, v.frame);
#else
    uint k = (v.frame + lane) & 1u;
#endif
    uint2 p0 = pair + uint2(0u, k);
    uint2 p1 = pair + uint2(0u, k ^ 1u);
    Texture2D<float4> depths = ResourceDescriptorHeap[v.depths_slot];
    float d0 = depths.Load(int3(p0, 0)).x;
    float d1 = depths.Load(int3(p1, 0)).x;
    bool surf0 = inside && (0.0f != d0);
    bool surf1 = inside && (0.0f != d1);
    RWTexture2D<float4> words = ResourceDescriptorHeap[v.words_slot];
    if (inside && !surf0)
    {
        words[p0] = asfloat(LIT).xxxx;
    }
    if (inside && !surf1)
    {
        words[p1] = asfloat(LIT).xxxx;
    }

    float near = inside ? abs(sun_distance(v, d0)) : 0.0f;
    uint2 anchor = p0;
    float anchor_d = d0;
    if (inside && !surf0)
    {
        uint2 corner = p0 & ~1u;
        float best = depths.Load(int3(corner, 0)).x;
        anchor = corner;
        float d = depths.Load(int3(corner + uint2(1u, 0u), 0)).x;
        if (d > best) { best = d; anchor = corner + uint2(1u, 0u); }
        d = depths.Load(int3(corner + uint2(0u, 1u), 0)).x;
        if (d > best) { best = d; anchor = corner + uint2(0u, 1u); }
        d = depths.Load(int3(corner + uint2(1u, 1u), 0)).x;
        if (d > best) { best = d; anchor = corner + uint2(1u, 1u); }
        anchor_d = best;
    }
    bool layer = inside && sun_on_layer(v, flags, anchor, anchor_d);
    bool swapped = !surf0 && surf1;
    if (swapped)
    {
        p0 = p1;
        d0 = d1;
        surf0 = true;
        surf1 = false;
    }
    uint slice = v.frame & 7u;
    uint2 shift = uint2(97u, 73u) * (v.frame >> 3u);

    float vis0 = 0.0f;
    float vis1 = 0.0f;
    bool second = false;
    bool disagree = false;
    bool turn0_was_lit = false;
    uint probe_rays = (SUN_PARTS < 4) ? 2u : 1u;
    uint extra_rays = probe_rays - 1u;
    bool wave_hit_moved = false;
    bool wave_movable = false;
    bool wave_glossy = false;
    bool wave_skin = false;

    [loop] for (uint turn = 0u; turn < 2u; turn++)
    {
        bool mine = (turn == 0u) ? surf0 : second;
        uint2 px = (turn == 0u) ? p0 : p1;
        float dp = (turn == 0u) ? d0 : d1;
        float vis = 0.0f;

        if (WaveActiveAnyTrue(mine))
        {
            SunPixel s = (SunPixel)0;
            bool away = true;
            bool movable = false;
            bool glossy = false;
            bool skin = false;
            if (mine)
            {
                away = sun_surface_fast(v, px, dp, flags, layer, s, movable, glossy, skin);
            }
            bool turn_movable = WaveActiveAnyTrue((uint(mine) & uint(movable)) != 0u);
            bool turn_glossy = WaveActiveAnyTrue((uint(mine) & uint(glossy)) != 0u);
            bool turn_skin = WaveActiveAnyTrue((uint(mine) & uint(skin)) != 0u);
            wave_movable = (uint(wave_movable) | uint(turn_movable)) != 0u;
            wave_glossy = (uint(wave_glossy) | uint(turn_glossy)) != 0u;
            wave_skin = (uint(wave_skin) | uint(turn_skin)) != 0u;
            if (turn == 0u)
            {
                if (wave_movable)
                {
                    probe_rays = 8u;
                    extra_rays = 7u;
                }
                else if (tile_moving)
                {
                    probe_rays = 4u;
                    extra_rays = 3u;
                }
            }

            uint ray_count = (turn == 0u) ? probe_rays : (1u + extra_rays);
            float3 base_u = (mine && !away) ? sun_noise(v, px, slice, shift) : float3(0.5f, 0.5f, 0.5f);
            bool hit_m = false;
            bool first_faces = false;
#if !SUN_AWAY_ALONE
            bool opens = false;
#endif

            [loop] for (uint r_idx = 0u; r_idx < ray_count; r_idx++)
            {
                SunRay r = (SunRay)0;
                bool trace_me = false;
                if (mine && !away)
                {
                    r = sun_aim(v, s, base_u, r_idx);
                    trace_me = layer || sun_faces(s, r);
                }
                if (r_idx == 0u)
                {
                    first_faces = trace_me;
                }
#if !SUN_AWAY_ALONE
                if (r_idx == 0u)
                {
                    uint open_lane = (turn == 0u)
                        ? (uint(mine) & uint(!layer) & uint(trace_me))
                        : (uint(mine) & uint(layer ? sun_faces(s, r) : trace_me));
                    opens = WaveActiveAnyTrue(open_lane != 0u);
                }
                trace_me = mine && (layer || opens);
#endif
                bool reached = false;
                if (trace_me)
                {
                    SunReach res = sun_reaches(v, s, r);
                    reached = res.lit;
                    hit_m = hit_m || res.hit_moved;
                }
                vis += reached ? 1.0f : 0.0f;

                if ((turn == 0u) && (r_idx == (probe_rays - 1u)))
                {
                    wave_hit_moved = WaveActiveAnyTrue(hit_m);
                    bool opened = WaveActiveAnyTrue((uint(mine) & uint(!layer) & uint(first_faces) & uint(!swapped)) != 0u);
                    bool unlit = (uint(mine) & uint(!first_faces) & (uint(swapped) | uint(!opened))) != 0u;
                    bool any_reached = WaveActiveAnyTrue((uint(mine) & uint(vis > 0.0f)) != 0u);
                    bool any_unlit = WaveActiveAnyTrue((uint(mine) & (uint(vis < float(probe_rays)) | uint(unlit))) != 0u);
                    disagree = (uint(any_reached) & uint(any_unlit)) != 0u;
                    turn0_was_lit = any_reached;
                    if (disagree)
                    {
                        if (wave_skin)
                        {
                            extra_rays = 15u;
                            ray_count = 16u;
                        }
                        else if (tile_moving || wave_hit_moved || wave_movable || wave_glossy)
                        {
                            extra_rays = 7u;
                            ray_count = 8u;
                        }
                        else if (ray_count < 4u)
                        {
                            extra_rays = 3u;
                            ray_count = 4u;
                        }
                    }
                }
                else if ((turn == 1u) && !disagree && (ray_count < (wave_skin ? 16u : 8u)) && (r_idx == (probe_rays - 1u)))
                {
                    bool t1_hit_moved = WaveActiveAnyTrue(hit_m);
                    wave_hit_moved = (uint(wave_hit_moved) | uint(t1_hit_moved)) != 0u;
                    uint t1_diff_lane = turn0_was_lit
                        ? (uint(mine) & uint(vis < float(probe_rays)))
                        : (uint(mine) & uint(vis > 0.0f));
                    bool t1_disagree = WaveActiveAnyTrue(t1_diff_lane != 0u);
                    if (t1_disagree)
                    {
                        if (wave_skin)
                        {
                            ray_count = 16u;
                        }
                        else if (tile_moving || wave_hit_moved || wave_movable || wave_glossy)
                        {
                            ray_count = 8u;
                        }
                        else if (ray_count < 4u)
                        {
                            ray_count = 4u;
                        }
                    }
                }
            }

            bool turn_hit_moved = WaveActiveAnyTrue(hit_m);
            wave_hit_moved = (uint(wave_hit_moved) | uint(turn_hit_moved)) != 0u;

            if (mine)
            {
                vis = (ray_count > 1u) ? (vis * (1.0f / float(ray_count))) : vis;
                words[px] = asfloat(sun_pack(vis)).xxxx;
            }
        }

        if (turn == 0u)
        {
            vis0 = vis;
        }
        else
        {
            if (second)
            {
                vis1 = vis;
            }
            break;
        }

        float far = surf1 ? abs(sun_distance(v, d1)) : 0.0f;
        float inverse = 1.0f / far;
        bool similar = surf0 && !swapped && (0.1f > abs((-near) * inverse + 1.0f));
        second = surf1 && (disagree || !similar || (SUN_PARTS <= 2) || tile_moving || wave_movable);
        vis1 = vis0;
#if SUN_SPARSE
        Texture2D<float4> sparse_norm = ResourceDescriptorHeap[v.normal_slot];
        float3 here = 0.0f;
        float3 normal = 0.0f;
        float3 there = 0.0f;
        float3 across = 0.0f;
        float width = 0.0f;
        if (surf0)
        {
            float2 at = v.texel * (0.5f + float2(p0)) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f);
            there = abs(sun_distance(v, d0)) * sun_ahead(v, at);
            across = sun_octahedral(sparse_norm.Load(int3(p0, 0)).yzw);
        }
        if (surf1)
        {
            float2 at = v.texel * (0.5f + float2(p1)) * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f);
            here = far * sun_ahead(v, at);
            normal = sun_octahedral(sparse_norm.Load(int3(p1, 0)).yzw);
            width = 4.0f * v.tangent * far * v.texel.y;
        }
        bool found = surf0 && sun_same(here, normal, width, there, across);
        float word = vis0;
        uint step[4] = { 1u, 31u, 8u, 24u };
        [unroll] for (uint n = 0u; n < 4u; n++)
        {
            uint other = (lane + step[n]) & 31u;
            float3 p = WaveReadLaneAt(there, other);
            float3 q = WaveReadLaneAt(across, other);
            float their = WaveReadLaneAt(vis0, other);
            bool traced = WaveReadLaneAt(surf0, other);
            uint2 seen = WaveReadLaneAt(p0, other);
            int2 gap = int2(seen) - int2(p1);
            bool next = traced && (abs(gap.x) <= 1) && (abs(gap.y) <= 1) && sun_same(here, normal, width, p, q);
            if (!found && next)
            {
                found = true;
                word = their;
            }
        }
        if (disagree && surf1 && found)
        {
            second = false;
            vis1 = word;
        }
#endif
        if (surf1 && !second)
        {
            words[p1] = asfloat(sun_pack(vis1)).xxxx;
        }
        if (!WaveActiveAnyTrue(second))
        {
            break;
        }
    }

    bool any = WaveActiveAnyTrue(surf0);
    uint dark_lane = (uint(surf0) & uint(vis0 < 1.0f)) | (uint(surf1) & uint(vis1 < 1.0f));
    uint light_lane = (uint(surf0) & uint(vis0 > 0.0f)) | (uint(surf1) & uint(vis1 > 0.0f));
    bool dark = WaveActiveAnyTrue(dark_lane != 0u);
    bool light = WaveActiveAnyTrue(light_lane != 0u);
    if (WaveIsFirstLane())
    {
        uint bits = (any && !dark) ? 32u : ((any && !light) ? 128u : 0u);
        if (wave_hit_moved) bits |= 2u;
        info[block >> 3u] = asfloat(bits).xxxx;
    }
}

[WaveSize(32)]
[numthreads(32, 1, 1)]
void main(uint3 gid : SV_GroupID)
{
    uint lane = WaveGetLaneIndex();
    SunView v = sun_view(ud[1].y, ud[1].x, ud[0].x != 0u);
    uint first = ud[1].w;
    [loop] for (uint part = 0u; part < SUN_PARTS; part++)
    {
        sun_block_of(v, (gid.x + first) * SUN_PARTS + part, lane);
    }
}
