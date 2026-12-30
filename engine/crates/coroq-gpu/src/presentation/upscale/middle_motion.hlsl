// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Of : register(b0)
{
    float4 to_title[3];
    float4 to_former[3];
    uint2 size;
    float2 to_pixels;
    float share;
    uint keeps;
};
Texture2D<float> depth : register(t0);
Texture2D<float4> drawn : register(t1);
RWTexture2D<float4> given : register(u0);
RWByteAddressBuffer told : register(u1);
RWTexture2D<float> deep : register(u2);

struct Way
{
    float2 straight;
    float2 exact;
};

Way way(float4 at, float4 to[3])
{
    float deeper = dot(to[2], at);
    Way of;
    of.straight = float2(dot(to[0], at), dot(to[1], at)) - at.xy * deeper;
    of.exact = of.straight / max(1.0 + deeper, 0.1);
    return of;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (any(id.xy >= size))
        return;
    if (keeps != 0)
        deep[id.xy] = depth[id.xy];
    float4 at = float4(float2(id.xy) + 0.5, 1.0, depth[id.xy]);
    float4 vectors = drawn[id.xy];
    float2 shown = vectors.xy * to_pixels;
    Way title = way(at, to_title);
    Way former = way(at, to_former);
    float far = length(former.exact);
    float stands = saturate(2.0 - length(shown - former.exact) / max(0.5, 0.03 * far));
    float rides = saturate(2.0 - length(shown) / (0.2 * max(far, 1.0))) * saturate(far - 1.0);
    float2 exact = title.exact - share * former.exact;
    float2 straight = title.straight - share * former.straight;
    float2 to = share * shown + (1.0 - rides) * lerp(straight, exact, stands);
    given[id.xy] = float4(to / to_pixels, vectors.zw);
    if (far > 1.0 && all((id.xy & 15) == 7))
    {
        told.InterlockedAdd(0, 1);
        if (rides >= 0.5)
            told.InterlockedAdd(8, 1);
        else if (stands >= 0.5)
            told.InterlockedAdd(4, 1);
    }
}
