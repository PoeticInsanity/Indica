// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define CELLS 320
#define GROUP 64
#define OUTSIDE (1u << 24)
#define LEAST 1e-4
#define ROOT_3 1.7320508
#define THIRD_OF_ROOT_3 0.57735026
#define LARGEST 3.40282347e+38
#define NUDGE(i) (((ud[1].z >> ((i) << 1)) & 3) << 2)

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer FrameCb : register(b128, space1) { float4 frameCb[4096]; };
cbuffer EyeCb : register(b129, space1) { float4 eyeCb[4096]; };
cbuffer PastCb : register(b130, space1) { float4 pastCb[4096]; };
ByteAddressBuffer sliceBuf : register(t128, space1);
ByteAddressBuffer thenBuf : register(t129, space1);
ByteAddressBuffer nowBuf : register(t130, space1);
ByteAddressBuffer viewBuf : register(t131, space1);
Texture3D<float4> wayTex : register(t0, space4);
Texture3D<float4> colourTex : register(t1, space4);
Texture3D<float4> oldWayTex : register(t2, space4);
Texture3D<float4> oldColourTex : register(t3, space4);
RWTexture3D<float4> colourOut : register(u0, space4);
RWTexture3D<float4> wayOut : register(u1, space4);
SamplerState smoothSamp : register(s0, space0);

groupshared uint2 cells[CELLS];

static const float SHARES[10] = {
    1.0, 0.5, 0.333251953125, 0.25, 0.199951171875, 0.1666259765625, 0.142822265625, 0.0, 0.111083984375, 0.0999755859375
};

struct Light
{
    float3 colour;
    float3 way;
    float luma;
};

float Luma(float3 c)
{
    return mad(0.0721, c.z, mad(0.2125, c.x, 0.7154 * c.y));
}

float3 Times(float a, float3 b)
{
    return select(or(a == 0.0, b == 0.0), 0.0, a * b);
}

Light Opened(uint2 cell)
{
    Light light;
    light.colour = f16tof32(uint3((cell.x >> 17) & 0x7ff0, (cell.x >> 6) & 0x7ff0, (cell.x << 5) & 0x7fe0));
    light.luma = Luma(light.colour);
    float3 way = float3(uint3(cell.y, cell.y >> 8, cell.y >> 16) & 255);
    light.way = ROOT_3 * max(LEAST, light.luma) * mad(way, 0.007843138, -1.0);
    return light;
}

float Weight(uint kind)
{
    return select((kind & 2) != 0, 10.0, 1.0);
}

[numthreads(4, 4, 4)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uint index : SV_GroupIndex)
{
    int3 size = int3(sliceBuf.Load3(NUDGE(0) + 1004));
    int3 corner = int3(group << 2) - int3(2, 2, 1);

    for (uint at = index; at < CELLS; at += GROUP)
    {
        int3 place = corner + int3(at & 7, (at >> 3) & 7, at >> 6);
        uint2 cell = uint2(0, OUTSIDE);
        if (all(and(place >= 0, place < size)))
        {
            uint3 lit = f32tof16(colourTex.Load(int4(place, 0)).xyz);
            uint4 way = uint4(round(255.0 * saturate(wayTex.Load(int4(place, 0)))));
            cell.x = (((lit.x >> 4) & 0x7ff) << 21) | (((lit.y >> 4) & 0x7ff) << 10) | ((lit.z >> 5) & 0x3ff);
            cell.y = way.x | (way.y << 8) | (way.z << 16) | (way.w << 24);
        }
        cells[at] = cell;
    }
    GroupMemoryBarrierWithGroupSync();

    int3 pixel = int3((group << 2) + local);
    if (any(pixel >= size))
        return;

    uint home = dot(local + uint3(2, 2, 1), uint3(1, 8, 64));
    uint2 own = cells[home];
    uint kind = own.y >> 24;
    float3 colour = 0.0, way = 0.0;
    float weight = 0.0, low = LARGEST, high = -LARGEST;
    if ((kind & 1) == 0)
    {
        Light light = Opened(own);
        weight = Weight(kind);
        colour = weight * light.colour;
        way = weight * light.way;
    }

    bool seen = or(asuint(pastCb[33].z) != 0, frameCb[147].x < -eyeCb[12].z);
    [unroll] for (int z = -1; z <= 0; z++)
    [unroll] for (int x = -2; x <= 2; x++)
    [unroll] for (int y = -2; y <= 2; y++)
    {
        int far = x * x + y * y + z * z;
        if (far == 0)
            continue;
        uint2 cell = cells[home + z * 64 + y * 8 + x];
        uint there = cell.y >> 24;
        uint apart = (there >> 3) & 1;
        if ((there & 1) == 0)
        {
            kind |= select(seen, (kind & apart) << 3, 0);
            if (apart == ((kind >> 3) & 1))
            {
                Light light = Opened(cell);
                float part = SHARES[far] * Weight(there);
                colour = mad(part, light.colour, colour);
                way = mad(part, light.way, way);
                weight += part;
                low = min(light.luma, low);
                high = max(light.luma, high);
            }
        }
    }

    float3 middle = 0.5 + float3(pixel);
    float4 slices = asfloat(sliceBuf.Load4(NUDGE(0) + 1016));
    float2 over = 1.0 / float2(size.xy);
    float2 screen = float2(mad(middle.x * over.x, 2.0, -1.0), mad(middle.y * over.y, -2.0, 1.0));
    float deep = slices.x * (exp2(slices.y * middle.z) - 1.0);
    float3 rowX = asfloat(viewBuf.Load3(NUDGE(3) + 16));
    float3 rowY = asfloat(viewBuf.Load3(NUDGE(3) + 28));
    float3 rowZ = asfloat(viewBuf.Load3(NUDGE(3) + 40));
    float3 there3 = deep * float3(
        mad(rowX.x, screen.x, mad(screen.y, rowX.y, rowX.z)),
        mad(rowY.x, screen.x, mad(screen.y, rowY.y, rowY.z)),
        mad(rowZ.x, screen.x, mad(screen.y, rowZ.y, rowZ.z)));
    float4 clip = pastCb[10] + mad(pastCb[9], there3.z, mad(pastCb[8], there3.y, pastCb[7] * there3.x));
    float inverse = 1.0 / clip.w;
    float2 spot = Times(inverse, float3(clip.xy, 0.0)).xy;
    float3 place = saturate(float3(
        mad(spot.x, 0.5, 0.5),
        mad(spot.y, -0.5, 0.5),
        slices.z * log2(mad(slices.w, clip.w, 1.0))));

    uint3 waySize, colourSize;
    oldWayTex.GetDimensions(waySize.x, waySize.y, waySize.z);
    oldColourTex.GetDimensions(colourSize.x, colourSize.y, colourSize.z);
    float4 old = oldWayTex.SampleLevel(smoothSamp, place + 0.001953125 / float3(max(waySize, 1)), 0);
    bool held = (uint(255.0 * old.w) & 1) == 0;
    float3 oldColour = 0.0, oldWay = 0.0;
    if (held)
    {
        oldColour = oldColourTex.SampleLevel(smoothSamp, place + 0.001953125 / float3(max(colourSize, 1)), 0).xyz;
        oldWay = Times(ROOT_3 * max(LEAST, Luma(oldColour)), mad(old.xyz, 2.0, -1.0));
    }
    float now = asfloat(nowBuf.Load(NUDGE(2)));
    float then = asfloat(thenBuf.Load(NUDGE(1) + 4));
    oldColour = Times(then, Times(now, oldColour));
    oldWay = Times(then, Times(now, oldWay));

    if (weight > 0.0)
    {
        float part = 1.0 / weight;
        float luma = Luma(oldColour);
        colour *= part;
        way *= part;
        kind &= ~1u;
        held = and(held, and(luma >= min(low, high), luma <= max(low, high)));
    }
    else
    {
        colour = 0.0;
        way = 0.0;
    }

    float share = pastCb[5].w;
    if (and(held, !(share <= 0.0)))
    {
        float part = select((kind & 1) == 0, share, 1.0);
        kind &= ~1u;
        colour = mad(part, oldColour - colour, colour);
        way = mad(part, oldWay - way, way);
    }

    float shade = THIRD_OF_ROOT_3 * (1.0 / max(LEAST, Luma(colour)));
    colourOut[pixel] = colour.xyzx;
    wayOut[pixel] = float4(saturate(mad(way, shade, 1.0) * 0.5), 0.0039215689 * float(kind));
}
