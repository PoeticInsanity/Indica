// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Each : register(b1)
{
    uint2 size;
};

RWTexture2D<float4> tiles : register(u0);
RWTexture2D<float4> speeds : register(u1);
RWByteAddressBuffer kept : register(u2);

uint place(uint2 at)
{
    return 4 * (at.y * size.x + at.x);
}

#if defined(KEEPS)

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (any(id.xy >= size))
        return;
    float4 speed = speeds[id.xy];
    kept.Store(place(id.xy), f32tof16(speed.w) | f32tof16(speed.z) << 16);
}

#else

static const float SMEARS_FROM = 4.0;
static const float SLOWEST = 0.5;
static const float AS_FAR = 0.1;
static const int REACH = 3;

groupshared float3 held[64];

float in_the_title_s(int2 at, float far)
{
    float longest = 0.0;
    for (int y = -REACH; y <= REACH; y += REACH) {
        for (int x = -REACH; x <= REACH; x += REACH) {
            uint word = kept.Load(place(uint2(clamp(at + int2(x, y), int2(0, 0), int2(size) - 1))));
            if (abs(f16tof32(word >> 16) - far) <= AS_FAR * abs(far))
                longest = max(longest, f16tof32(word & 0xffff));
        }
    }
    return longest;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 tile : SV_GroupID, uint n : SV_GroupIndex)
{
    held[n] = 0.0;
    if (all(id.xy < size)) {
        float4 speed = speeds[id.xy];
        if (speed.w >= SLOWEST * SMEARS_FROM) {
            float longest = in_the_title_s(int2(id.xy), speed.z);
            if (longest >= SMEARS_FROM && speed.w < longest && speed.w >= SLOWEST * longest) {
                speed.xy *= longest / speed.w;
                speed.w = longest;
                speeds[id.xy] = speed;
                held[n] = speed.xyw;
            }
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (n != 0)
        return;
    float3 longest = 0.0;
    for (uint k = 0; k < 64; ++k) {
        if (held[k].z > longest.z)
            longest = held[k];
    }
    float4 told = tiles[tile.xy];
    if (longest.z > told.z)
        tiles[tile.xy] = float4(longest, told.w);
}

#endif
