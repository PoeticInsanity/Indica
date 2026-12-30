// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint width;
    uint height;
    uint has_second;
};

Texture2D<uint> rays : register(t1);
Texture2D<float4> material : register(t2);
RWTexture2D<uint> lit : register(u0);
RWTexture2D<uint> second_lit : register(u1);

static const float MAX_ROUGH_DIFF = 0.1;
static const int NORMAL_DOT_MIN = 235009;

float3 decode_normal(uint p)
{
    float2 o = float2(p & 0xfffu, (p >> 12) & 0xfffu) * (2.0 / 4095.0) - 1.0;
    float z = 1.0 - abs(o.x) - abs(o.y);
    float t = saturate(-z);
    o.x += (o.x >= 0.0) ? -t : t;
    o.y += (o.y >= 0.0) ? -t : t;
    return normalize(float3(o.x, o.y, z));
}

uint pack_n10(float3 n)
{
    int3 q = int3(round(clamp(n, -1.0, 1.0) * 511.0));
    return (uint(q.x) & 1023u) | ((uint(q.y) & 1023u) << 10) | ((uint(q.z) & 1023u) << 20);
}

int3 unpack_n10(uint p)
{
    return int3(int(p << 22) >> 22, int(p << 12) >> 22, int(p << 2) >> 22);
}

void store_word(uint2 p, uint word)
{
    lit[p] = word;
    if (has_second != 0u)
        second_lit[p] = word;
}

#if defined(AVERAGE) || defined(WIDER)
Texture2D<float> eye_and_ray : register(t4);
Texture2D<float2> ray_alone : register(t5);

static const float TOO_NARROW = 0.16;
static const float WIDEST = 6.25;

float spread_of_its_light(uint2 p, float roughness)
{
    bool of_this_picture = notes.Load(TRACE_SEEN) == this_time() && all(notes.Load2(TRACE_GRID) == uint2(width, height));
    float ray = ray_alone[p].x;
    float part = ray < 0.0 ? 1.0 : saturate(ray / max(abs(eye_and_ray[p]), 0.001));
    float half_width = 0.5 * float(width) * asfloat(notes.Load(TRACE_RIGHT + 12u)) * roughness * roughness * part;
    return of_this_picture && isfinite(half_width) ? max(half_width * half_width - TOO_NARROW, 0.0) : 0.0;
}
#endif
