// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "flights.hlsli"

#define EDGE 48
#define MOST_DOT 0x3f7ff972
#define ALONE 1

ByteAddressBuffer edgeBuf : register(t12, space4);
ByteAddressBuffer edgeListBuf : register(t13, space4);
Texture3D<uint> edgeTex : register(t14, space4);

float3 Thrown(Start start, float3 way, float pull) { return mad(way, pull, Scaled(start.facing, start.along)); }

uint Settled(uint v)
{
    v = (v ^ 61) * 9;
    v = (v ^ (v >> 4)) * 0x27d4eb2d;
    return v ^ (v >> 15);
}

float3 Unit(float3 v) { return Scaled(v, rsqrt(mad(v.z, v.z, mad(v.x, v.x, v.y * v.y)))); }

float3 Crossed(float3 a, float3 b)
{
    return float3(mad(a.y, b.z, -Times(a.z, b.y, true)), mad(a.z, b.x, -Times(a.x, b.z, true)),
        mad(a.x, b.y, -Times(a.y, b.x, true)));
}

float3 Leaned(float3 normal, uint roll, float degrees)
{
    uint hash = Stirred(SEED, roll, SALT);
    uint key = Stirred(SEED, Stirred(SEED, roll, 0x4cdf5a75), SALT);
    float3 other = Unit(mad(float3(Three(key, hash, 12)), asfloat(0x34000000), -1.0));
    if (!(abs(FromTheMiddle(other, normal)) < asfloat(MOST_DOT)))
        other = float3(0.0, 0.0, 1.0);
    float3 aside = Unit(Crossed(other, normal));
    aside = Unit(Crossed(normal, aside));
    float angle = Angle(mad(asfloat(0x3b360b60), degrees, -trunc(asfloat(0x3b360b60) * degrees)));
    return mad(cos(angle), normal, -Scaled(aside, sin(angle)));
}

bool AtAnEdge(float3 at)
{
    float2 cells = EmitterFloat2(336);
    uint2 cell = uint2(int2(floor(float2(Times(cells.x, at.x, true), Times(cells.y, at.y, true))))) & EmitterWord(356);
    uint packed = edgeTex.Load(int4(cell, 0, 0));
    uint listed = packed >> 20;
    uint first = packed & 0xfffff;
    uint left = 2;
    float deep = 0.0;
    float most = asfloat(0x3dcccccd);
    for (uint each = first; each < first + listed; each++)
    {
        uint edge = edgeListBuf.Load(In(each << 2, (ud[2].z >> 2) & 12)) * EDGE;
        uint shift = (ud[2].z >> 4) & 12;
        float4 middle = asfloat(edgeBuf.Load4(In(edge, shift)));
        float4 flat = asfloat(edgeBuf.Load4(In(edge + 16, shift)));
        float4 rest = asfloat(edgeBuf.Load4(In(edge + 32, shift)));
        float3 way = at - middle.xyz;
        float3 above = float3(flat.x, flat.z, rest.x);
        float3 below = float3(flat.y, flat.w, rest.y);
        float3 scale = mad(select(0.0 > way, 1.0, 0.0), below, Each(select(0.0 <= way, 1.0, 0.0), above));
        way = Each(scale, way);
        float depth = middle.w - sqrt(mad(way.z, way.z, mad(way.x, way.x, Times(way.y, way.y, true))));
        if (!(0.0 <= depth))
            continue;
        bool counted = asuint(rest.w);
        left--;
        if (!counted || !left)
            return false;
        deep = depth;
        most = rest.z;
    }
    return left == ALONE && deep < most;
}

void Bear(Birth birth, uint partNumber, Part part, Emitter emitter, uint partShift)
{
    uint mixed = Mixed(birth.number + emitter.seed);
    uint roll = Settled(Spread(mixed * 0x915f77f5 + 0x143ba30d, 0x91809a36));
    float3 weights = Weights(Settled(Spread(roll * 0x915f77f5 + 0xde475386, 0x22e0122b)), emitter.flags & MIDDLE_OF_ALL);
    Triangle found = TriangleOf(birth.source, part, emitter, boneBuf, (ud[2].z >> 22) & 12, remapBuf,
        (ud[2].z >> 18) & 12, true);
    float3 at = mad(found.at.c, weights.z, mad(found.at.a, weights.x, Scaled(found.at.b, weights.y)));
    float3 normal = Unit(found.across);
    float4 leans = asfloat(emitterBuf.Load4(In(OWNER * EMITTER + 424, (ud[2].z >> 24) & 12)));
    float lean = mad(UNIT * (leans.w - leans.z), Chance(roll, 13), leans.z);
    if (asuint(lean))
        normal = Leaned(normal, roll, lean);
    normal = SpeedOf(normal, float3(0.0, 0.0, 1.0)).way;

    Rows place = ReadRows(partBuf, part.at + 68, partShift);
    Start start;
    start.facing = FromTheMiddle(place, normal);
    start.along = mad(UNIT * (leans.y - leans.x), Chance(roll, 14), leans.x);
    float2 off = EmitterFloat2(408);
    start.at = mad(mad(UNIT * (off.y - off.x), Chance(mixed, 15), off.x), start.facing, Placed(place, at));
    start.inside = AtAnEdge(start.at);
    Fly(birth, mixed, emitter, start);
}
