// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer SceneCb : register(b128, space1) { float4 sceneCb[4096]; };
cbuffer ConesCb : register(b129, space1) { float4 conesCb[4096]; };

Texture2D<float4> conesTex : register(t0, space4);

RWTexture2D<float4> conesOut : register(u0, space4);

#define GROUP 8
#define REACH 4
#define SIDE (GROUP + 2 * REACH)

groupshared float4 beside[SIDE * SIDE];

float Zero(float a, float b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }

float4 Read(int2 at, float2 size)
{
    float2 cone = conesTex.Load(int3(at, 0)).xy;
    bool inside = and(-1 < (at.x | at.y), !or(size.y <= float(at.y), size.x <= float(at.x)));
    cone = select(inside, cone, 0.0);
    return float4(cone, exp2(-5.77078009 * cone.x), 1.0 / max(0.00100000005, cone.y));
}

[numthreads(GROUP, GROUP, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint2 pixel = (group.xy << 3) + local.xy;
    float4 size = conesCb[32];
    float depth = conesTex.Load(int3(pixel, 0)).y;
    int2 corner = int2(group.xy << 3) - REACH;
    [unroll] for (uint i = 0; i < 4; i++) {
        uint2 to = 2 * local.xy + uint2(i & 1, i >> 1);
        beside[to.y * SIDE + to.x] = Read(corner + int2(to), size.xy);
    }
    GroupMemoryBarrierWithGroupSync();

    float sum = 0.0;
    float weight = 0.0;
    if (0.0 < depth) {
        float spread = saturate(Zero((sceneCb[5].y * size.y) * 0.5, 1.0 / depth));
        [unroll] for (int x = -REACH; x <= REACH; x++) {
            [unroll] for (int y = -REACH; y <= REACH; y++) {
                float4 cone = beside[(local.y + REACH + y) * SIDE + (local.x + REACH + x)];
                float away = 1.0 / mad(sqrt(mad(float(y), float(y), float(x * x))), spread, 1.0);
                float near = (0.0 < cone.y ? away : 0.0) * saturate(-Zero(abs(cone.y - depth), cone.w) * 20.0 + 1.0);
                weight = mad(near, cone.z, weight);
                sum = mad(Zero(near, cone.z), cone.x, sum);
            }
        }
    }
    float open = 0.0 < weight ? Zero(sum, 1.0 / weight) : 1.0;
    if (ud[1].z == 1)
        open = mad(size.w, mad(open, open, -1.0), 1.0);
    conesOut[pixel] = float4(open, depth, 0.0, 0.0);
}
