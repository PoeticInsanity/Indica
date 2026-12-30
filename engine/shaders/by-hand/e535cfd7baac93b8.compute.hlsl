// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define THIRD 0.333333343
#define STILL 0.00999999978
#define PER_COUNT 0.0714285746
#define BOTH_MARKS 0x20020
#define SPREAD 0x801

cbuffer StatsCb : register(b128, space1) { float4 statsCb[4096]; };
Texture2D<float4> markTex : register(t0, space4);
Texture2D<float4> coverTex : register(t1, space4);
Texture2D<float4> motionTex : register(t2, space4);
Texture2D<float4> coarseTex : register(t3, space4);
Texture2D<float4> pastTex : register(t4, space4);
RWTexture2D<float4> statsTex : register(u0, space4);
RWTexture2D<float4> trustTex : register(u1, space4);
SamplerState softSamp : register(s0, space0);
SamplerState sharpSamp : register(s1, space0);

float Highest(float4 four)
{
    return max(max(four.x, four.y), max(four.z, four.w));
}

float HighestAround(uint2 at)
{
    uint2 size;
    coverTex.GetDimensions(size.x, size.y);
    float2 per = rcp(float2(size));
    float2 near = per * float2(at);
    float2 far = per * float2(at + 1);
    float4 first = coverTex.GatherRed(sharpSamp, near);
    float2 right = coverTex.GatherRed(sharpSamp, float2(far.x, near.y)).yz;
    float2 below = coverTex.GatherRed(sharpSamp, float2(near.x, far.y)).xy;
    float last = coverTex.GatherRed(sharpSamp, far).y;
    float most = max(Highest(first), Highest(float4(right, below)));
    return f16tof32(f32tof16(max(most, last)));
}

uint4 Marks(float2 uv)
{
    uint4 bytes = uint4(255.0 * markTex.GatherAlpha(sharpSamp, uv));
    return bytes * SPREAD & BOTH_MARKS;
}

float2 Shares(float2 uv, float2 per)
{
    uint4 low = Marks(mad(-0.5, per, uv));
    uint4 high = Marks(mad(per, 0.5, uv));
    uint sides = low.x + low.z + high.x + high.z;
    uint sum = low.y * 4 + sides * 2 + high.y + low.w;
    return PER_COUNT * float2(sum >> 5 & 15, sum >> 17);
}

[numthreads(8, 8, 1)]
void main(uint2 id : SV_DispatchThreadID)
{
    float2 per = statsCb[0].zw;
    float2 uv = per * (0.5 + float2(id));
    float most = HighestAround(id);
    float coarse = Highest(coarseTex.GatherRed(softSamp, uv));
    float2 shares = Shares(uv, per);
    float2 move = motionTex.Load(int3(id, 0)).xy;
    float moved = any(abs(move) > STILL) ? 1.0 : 0.0;
    float past = pastTex.SampleLevel(softSamp, mad(per * move, moved, uv), 0.0).x;
    float held = THIRD + past;
    float open = 1.0 - most;
    float full = held * open;
    float trust = mad(mad(-held, open, min(statsCb[10].w, full)), coarse, full);
    uint marks = asuint(statsCb[5].w);
    statsTex[id] = float4((marks & 1) != 0 ? shares.x : 0.0, most, coarse, (marks & 2) != 0 ? shares.y : 0.0);
    trustTex[id] = trust;
}
