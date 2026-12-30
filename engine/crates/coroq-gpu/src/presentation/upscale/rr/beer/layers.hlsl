// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
    uint has_second;
};

Texture2D<float4> samples : register(t0);
Texture2D<uint> owners : register(t1);
RWTexture2D<uint> lit : register(u0);
RWTexture2D<uint> second_lit : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (any(id.xy >= size) || owners[id.xy] == 0xffffffffu)
        return;
    uint word = pack_title_rgb9e5(layer_radiance(samples[id.xy].rgb));
    lit[id.xy] = word;
    if (has_second != 0u)
        second_lit[id.xy] = word;
}
