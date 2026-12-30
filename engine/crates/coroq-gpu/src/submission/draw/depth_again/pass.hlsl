// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Launch : register(b0) {
    uint2 read;
    uint2 written;
    uint2 taps;
    uint levels;
};

#ifdef OF_THE_DEPTH
Texture2D<float> depth : register(t0);
#else
RWTexture2D<float> before : register(u0);
#endif
RWTexture2D<float> map[4] : register(u1);

groupshared float held[64];

static const float NOTHING = 3.402823466e+38;

#ifdef OF_THE_DEPTH
float farthest(uint2 texel) {
    uint2 along = texel * read, pixel = along / written, rest = along % written;
    pixel += uint2(512 * rest.x >= 255 * written.x, 512 * rest.y >= 255 * written.y);
    float kept = NOTHING;
    for (uint y = 0; y < taps.y; y++)
        for (uint x = 0; x < taps.x; x++)
            kept = min(kept, depth[min(pixel + uint2(x, y), read - 1)]);
    return kept;
}
#else
float farthest(uint2 texel) {
    float kept = NOTHING;
    for (uint n = 0; n < 4; n++) {
        uint2 from = 2 * texel + uint2(n & 1, n >> 1);
        if (all(from < read))
            kept = min(kept, before[from]);
    }
    return kept;
}
#endif

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint slot : SV_GroupIndex) {
    float kept = NOTHING;
    if (all(id.xy < written))
        kept = farthest(id.xy);
    map[0][id.xy] = kept;
    held[slot] = kept;
    [unroll]
    for (uint n = 1; n < 4; n++) {
        GroupMemoryBarrierWithGroupSync();
        uint apart = 1u << (n - 1);
        if (all((id.xy & (2 * apart - 1)) == 0) && n < levels) {
            kept = min(min(held[slot], held[slot + apart]), min(held[slot + 8 * apart], held[slot + 9 * apart]));
            held[slot] = kept;
            map[n][id.xy >> n] = kept;
        }
    }
}
