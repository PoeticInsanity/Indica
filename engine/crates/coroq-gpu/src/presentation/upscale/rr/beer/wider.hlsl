// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

Texture2D<uint> averaged : register(t0);

static const int REACH = 2;
static const int STRIDE = 4;
static const float WIDEST_AGAIN = 56.0;

groupshared uint tile_light[1024];
groupshared float tile_rough[1024];
groupshared uint tile_n[1024];
groupshared uint tile_widened;

[numthreads(16, 16, 1)]
void main(uint3 gid : SV_GroupID, uint3 gtid : SV_GroupThreadID, uint3 dtid : SV_DispatchThreadID)
{
    uint tid = gtid.y * 16u + gtid.x;
    if (tid == 0u)
        tile_widened = 0u;
    GroupMemoryBarrierWithGroupSync();

    int2 dims = int2(width, height);
    int2 base = int2(gid.xy) * 16 - 8;
    [unroll]
    for (uint oy = 0; oy < 32; oy += 16)
    {
        [unroll]
        for (uint ox = 0; ox < 32; ox += 16)
        {
            uint lx = (gtid.x + 8u + ox) & 31u;
            uint ly = (gtid.y + 8u + oy) & 31u;
            int2 coord = base + int2(lx, ly);
            uint light = 0u;
            float roughness = -1.0;
            uint npack = 0u;
            if (all(coord >= 0) && all(coord < dims))
            {
                light = averaged[uint2(coord)];
                uint word = rays[uint2(coord)];
                float4 mat = material[uint2(coord)];
                if (word != 0xffffffffu && (word & 0x20000000u) == 0u && isfinite(mat.a) && mat.a >= 0.0 && mat.a <= 1.0)
                {
                    uint3 b = uint3(saturate(mat.rgb) * 255.0 + 0.5);
                    roughness = mat.a;
                    npack = pack_n10(decode_normal(b.r | (b.g << 8) | (b.b << 16)));
                }
            }
            tile_light[ly * 32u + lx] = light;
            tile_rough[ly * 32u + lx] = roughness;
            tile_n[ly * 32u + lx] = npack;
        }
    }
    uint own = (gtid.y + 8u) * 32u + gtid.x + 8u;
    float r0 = tile_rough[own];
    bool own_inside = all(dtid.xy < uint2(width, height));
    float spread = own_inside && r0 >= 0.0 ? clamp(spread_of_its_light(dtid.xy, r0) - WIDEST, 0.0, WIDEST_AGAIN) : 0.0;
    if (spread > 0.0)
        InterlockedAdd(tile_widened, 1u);
    GroupMemoryBarrierWithGroupSync();

    if (tid == 0u && tile_widened != 0u)
        notes.InterlockedAdd(AVERAGED_AGAIN, tile_widened);
    if (!own_inside)
        return;

    uint shown = tile_light[own];
    if (spread > 0.0)
    {
        int3 n0 = unpack_n10(tile_n[own]);
        float bend = 511.0 * (2.0 * r0 * r0 + 0.004);
        float4 around = 0.0;
        for (int y = -REACH; y <= REACH; ++y)
        {
            for (int x = -REACH; x <= REACH; ++x)
            {
                int2 apart = int2(x, y) * STRIDE;
                uint at = uint(int(own) + apart.y * 32 + apart.x);
                if (tile_rough[at] < 0.0 || abs(tile_rough[at] - r0) > MAX_ROUGH_DIFF)
                    continue;
                int3 n = unpack_n10(tile_n[at]);
                if (dot(n, n0) < NORMAL_DOT_MIN)
                    continue;
                int3 turned = n - n0;
                float near = exp(-0.5 * (float(dot(apart, apart)) / spread + float(dot(turned, turned)) / (bend * bend)));
                around += near * float4(unpack_title_rgb9e5(tile_light[at]), 1.0);
            }
        }
        if (around.a > 0.0)
            shown = pack_title_rgb9e5(around.rgb / around.a);
    }
    store_word(dtid.xy, shown);
}
