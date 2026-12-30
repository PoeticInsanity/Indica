// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

Texture2D<float4> samples : register(t0);
Texture2D<float4> exposure : register(t3);
ByteAddressBuffer scales_buf : register(t6);
ByteAddressBuffer frame_buf : register(t7);

static const float3 LUMA = float3(0.2125, 0.7154, 0.0721);
static const int WINDOW = 4;

groupshared float2 tile_yr[1024];
groupshared uint tile_n[1024];
groupshared float w2_tile[576];
groupshared uint tile_has_traced;
groupshared uint tile_black;
groupshared uint tile_without_word;

#ifdef AVERAGE
static const uint MEANS_FROM = 0u;
static const uint MEANS_SIDE = 24u;

groupshared uint tile_rgb[1024];
groupshared uint tile_averaged;
#else
static const uint MEANS_FROM = 4u;
static const uint MEANS_SIDE = 16u;
#endif

groupshared float w1m_tile[MEANS_SIDE * MEANS_SIDE];

uint mean_at(uint wx, uint wy)
{
    return (wy - MEANS_FROM) * MEANS_SIDE + (wx - MEANS_FROM);
}

uint hash_u32(uint x)
{
    x ^= x >> 16;
    x *= 0x7feb352du;
    x ^= x >> 15;
    x *= 0x846ca68bu;
    x ^= x >> 16;
    return x;
}

void store_sample(uint2 p, float3 rgb)
{
    store_word(p, pack_title_rgb9e5(rgb));
}

[numthreads(16, 16, 1)]
void main(uint3 gid : SV_GroupID, uint3 gtid : SV_GroupThreadID, uint3 dtid : SV_DispatchThreadID)
{
    int2 dims = int2(width, height);
    int2 base = int2(gid.xy) * 16 - 8;

    float in_scale = asfloat(scales_buf.Load(0u));
    float out_scale = asfloat(scales_buf.Load(4u));
    float s1_const = asfloat(frame_buf.Load(0x190u));
    float s2_const = asfloat(frame_buf.Load(0x90u));
    float spatial_taps = asfloat(frame_buf.Load(0x74u));

    float exp_v = exposure[uint2(0, 0)].r;
    bool valid_params = isfinite(exp_v) && exp_v > 0.0
        && isfinite(in_scale) && in_scale > 0.0
        && isfinite(out_scale) && out_scale > 0.0
        && isfinite(s1_const) && s1_const >= 0.0
        && isfinite(s2_const) && s2_const > 0.0;
    valid_params = valid_params && isfinite(in_scale * out_scale)
        && isfinite(s1_const * in_scale * exp_v) && isfinite(s2_const * in_scale * exp_v);
    float s1 = valid_params ? max(s1_const * in_scale * exp_v, 0.0) : 0.0;
    float s2 = valid_params ? max(s2_const * in_scale * exp_v, 0.0) : 0.0;
    float out_mul = valid_params ? (in_scale * out_scale) : 1.0;
    uint group_size = (isfinite(spatial_taps) && spatial_taps >= 1.0)
        ? (1u + min(uint(round(min(spatial_taps, 24.0))), 24u))
        : 3u;

    uint tid = gtid.y * 16u + gtid.x;
    if (tid == 0u)
    {
        tile_has_traced = 0u;
        tile_black = 0u;
        tile_without_word = 0u;
#ifdef AVERAGE
        tile_averaged = 0u;
#endif
    }
    GroupMemoryBarrierWithGroupSync();

    uint own_word = 0xffffffffu;
    bool own_inside = all(dtid.xy < uint2(width, height));
    float3 own_rgb = own_inside ? samples[dtid.xy].rgb : 0.0;
    [unroll]
    for (uint oy = 0; oy < 32; oy += 16)
    {
        [unroll]
        for (uint ox = 0; ox < 32; ox += 16)
        {
            uint lx = (gtid.x + 8u + ox) & 31u;
            uint ly = (gtid.y + 8u + oy) & 31u;
            int2 coord = base + int2(lx, ly);
            bool inside = coord.x >= 0 && coord.y >= 0 && coord.x < dims.x && coord.y < dims.y;
            float2 yr = float2(0.0, -1.0);
            uint npack = 0u;
#ifdef AVERAGE
            uint packed = 0u;
#endif
            if (inside)
            {
                uint word = rays[uint2(coord)];
                if (ox == 0u && oy == 0u)
                    own_word = word;
                if (word != 0xffffffffu && (word & 0x20000000u) == 0u)
                {
                    float4 mat = material[uint2(coord)];
                    if (isfinite(mat.a) && mat.a >= 0.0 && mat.a <= 1.0)
                    {
                        bool own = ox == 0u && oy == 0u;
                        float3 c = own ? own_rgb : samples[uint2(coord)].rgb;
                        c = finite_radiance(c);
                        if (own)
                            InterlockedOr(tile_has_traced, 1u);
                        uint3 b = uint3(saturate(mat.rgb) * 255.0 + 0.5);
                        yr = float2(dot(c, LUMA), mat.a);
                        npack = pack_n10(decode_normal(b.r | (b.g << 8) | (b.b << 16)));
#ifdef AVERAGE
                        packed = pack_title_rgb9e5(c);
#endif
                    }
                }
            }
            tile_yr[ly * 32u + lx] = yr;
            tile_n[ly * 32u + lx] = npack;
#ifdef AVERAGE
            tile_rgb[ly * 32u + lx] = packed;
#endif
        }
    }
    bool filled = own_word != 0xffffffffu && (own_word & 0x20000000u) != 0u;
    if (own_inside && filled)
        InterlockedAdd(tile_black, 1u);
    if (own_inside && own_word == 0xffffffffu)
        InterlockedAdd(tile_without_word, 1u);
    float2 own_yr = tile_yr[(gtid.y + 8u) * 32u + gtid.x + 8u];
#ifdef AVERAGE
    float spread = own_inside && own_yr.y >= 0.0 ? min(spread_of_its_light(dtid.xy, own_yr.y), WIDEST) : 0.0;
    if (spread > 0.0)
        InterlockedAdd(tile_averaged, 1u);
#endif
    GroupMemoryBarrierWithGroupSync();

    if (tid == 0u)
    {
        if (tile_black != 0u)
            notes.InterlockedAdd(BLACK, tile_black);
        if (tile_without_word != 0u)
            notes.InterlockedAdd(WITHOUT_WORD, tile_without_word);
#ifdef AVERAGE
        if (tile_averaged != 0u)
            notes.InterlockedAdd(AVERAGED, tile_averaged);
#endif
        if (all(gid.xy == 0u))
            notes.InterlockedAdd(RESOLVED, 1u);
    }

    bool valid_roughness = own_yr.y >= 0.0;
    if (tile_has_traced == 0u || !valid_params)
    {
        if (own_inside)
            store_sample(dtid.xy, filled ? 0.0 : own_rgb);
        return;
    }

    for (uint idx = tid; idx < 576u; idx += 256u)
    {
        uint wy = idx / 24u;
        uint wx = idx - wy * 24u;
        uint lx = wx + 4u;
        uint ly = wy + 4u;
        float2 yr0 = tile_yr[ly * 32u + lx];
        if (yr0.y < 0.0)
        {
            w2_tile[wy * 24u + wx] = -1.0;
            continue;
        }
        float y0 = yr0.x;
        float r0 = yr0.y;
        int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
        float w1_0 = 1.0 / (1.0 + s1 * y0);
        float sum_wy = w1_0 * y0;
        float sum_w1 = w1_0;
        uint cnt = 1u;

        int2 gpos = base + int2(lx, ly);
        uint h0 = hash_u32(uint(gpos.x) * 1973u ^ uint(gpos.y) * 9277u ^ 17u);
        uint start = h0 % 81u;
        uint stride = 11u + 3u * ((h0 >> 8) & 15u);

        for (uint step = 0u; step < 81u && cnt < group_size; ++step)
        {
            uint k = (start + step * stride) % 81u;
            if (k == 40u)
                continue;
            int dy = int(k / 9u) - 4;
            int dx = int(k % 9u) - 4;
            uint nx = uint(int(lx) + dx);
            uint ny = uint(int(ly) + dy);
            float2 yrn = tile_yr[ny * 32u + nx];
            if (yrn.y < 0.0 || abs(yrn.y - r0) > MAX_ROUGH_DIFF)
                continue;
            if (dot(unpack_n10(tile_n[ny * 32u + nx]), n0) < NORMAL_DOT_MIN)
                continue;
            float w1n = 1.0 / (1.0 + s1 * yrn.x);
            sum_wy += w1n * yrn.x;
            sum_w1 += w1n;
            cnt += 1u;
        }
        float a = sum_wy / sum_w1;
        w2_tile[wy * 24u + wx] = 1.0 / (1.0 + s2 * a);
        if (all(uint2(wx, wy) - MEANS_FROM < MEANS_SIDE))
            w1m_tile[mean_at(wx, wy)] = sum_w1 / float(cnt);
    }
    GroupMemoryBarrierWithGroupSync();

    if (dtid.x >= width || dtid.y >= height)
        return;
    uint lx = gtid.x + 8u;
    uint ly = gtid.y + 8u;
    uint wx = gtid.x + 4u;
    uint wy = gtid.y + 4u;
    float2 yr0 = own_yr;
    if (!valid_roughness)
    {
        store_sample(dtid.xy, filled ? 0.0 : own_rgb);
        return;
    }

    float y0 = yr0.x;
    float r0 = yr0.y;
    int3 n0 = unpack_n10(tile_n[ly * 32u + lx]);
    float sum_w2 = 0.0;
    float cnt_w2 = 0.0;
#ifdef AVERAGE
    float4 around = 0.0;
    float bend = 511.0 * (2.0 * r0 * r0 + 0.004);
#endif
    for (int dy = -WINDOW; dy <= WINDOW; ++dy)
    {
        for (int dx = -WINDOW; dx <= WINDOW; ++dx)
        {
            float w2n = w2_tile[(uint(int(wy) + dy)) * 24u + (uint(int(wx) + dx))];
            if (w2n <= 0.0)
                continue;
            uint nx = uint(int(lx) + dx);
            uint ny = uint(int(ly) + dy);
            if (abs(tile_yr[ny * 32u + nx].y - r0) > MAX_ROUGH_DIFF)
                continue;
            if (dot(unpack_n10(tile_n[ny * 32u + nx]), n0) < NORMAL_DOT_MIN)
                continue;
            sum_w2 += w2n;
            cnt_w2 += 1.0;
#ifdef AVERAGE
            if (spread > 0.0)
            {
                uint at = ny * 32u + nx;
                int3 turned = unpack_n10(tile_n[at]) - n0;
                float near = exp(-0.5 * (float(dx * dx + dy * dy) / spread + float(dot(turned, turned)) / (bend * bend)));
                float w1n = 1.0 / (1.0 + s1 * tile_yr[at].x);
                float weight = w1n / w1m_tile[mean_at(uint(int(wx) + dx), uint(int(wy) + dy))] * w2n;
                around += near * float4(weight * unpack_title_rgb9e5(tile_rgb[at]), 1.0);
            }
#endif
        }
    }
    float w1_0 = 1.0 / (1.0 + s1 * y0);
    float w1_m = w1m_tile[mean_at(wx, wy)];
    float w2_0 = w2_tile[wy * 24u + wx];
    float w2_m = cnt_w2 > 0.0 ? (sum_w2 / cnt_w2) : w2_0;
    float factor = (w1_0 / w1_m) * (w2_0 / w2_m) * out_mul;
    float3 shown = finite_radiance(own_rgb) * factor;
#ifdef AVERAGE
    if (around.a > 0.0)
        shown = around.rgb / (around.a * w2_m) * out_mul;
#endif
    store_sample(dtid.xy, shown);
}
