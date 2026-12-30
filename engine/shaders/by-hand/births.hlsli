// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "emitters.hlsli"

#define LANES 64
#define TURNS 256
#define MOST_TAKEN 16385
#define PARTICLE 96
#define UNIT 5.9604644775390625e-8
#define MIDDLE_OF_ALL 4
#define PUSHED_BY_SPEED 0x4000
#define SPENT_BY_DRAW 0x200
#define FULL 0x7f000000
#define OUTSIDE 8
#define INSIDE 16

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer PartsCb : register(b128, space1) { uint4 partsCb[4096]; };
ByteAddressBuffer lookBuf : register(t128, space1);
Buffer<float4> heldBuf : register(t0, space4);
ByteAddressBuffer emitterBuf : register(t2, space4);
ByteAddressBuffer boneBuf : register(t3, space4);
ByteAddressBuffer partBuf : register(t4, space4);
ByteAddressBuffer remapBuf : register(t5, space4);
ByteAddressBuffer looksBuf : register(t6, space4);
ByteAddressBuffer volumeBuf : register(t7, space4);
ByteAddressBuffer roomBuf : register(t8, space4);
RWByteAddressBuffer particleBuf : register(u0, space4);
RWByteAddressBuffer countBuf : register(u1, space4);

groupshared uint asked;
groupshared uint born;
groupshared uint firstSlot;
groupshared bool again;
groupshared uint givenBy[LANES];
groupshared int leftOf[LANES];
groupshared uint laneOf[LANES];
groupshared uint placeOf[LANES];
groupshared uint rankOf[LANES];

struct Birth
{
    uint number;
    uint source;
    uint rank;
    uint born;
    uint slot;
};

struct Turn
{
    uint2 lanes;
    uint left;
    uint listed;
    uint next;
};

float EmitterFloat(uint offset) { return asfloat(emitterBuf.Load(In(OWNER * EMITTER + offset, (ud[2].z >> 24) & 12))); }

float2 EmitterFloat2(uint offset) { return asfloat(emitterBuf.Load2(In(OWNER * EMITTER + offset, (ud[2].z >> 24) & 12))); }

uint3 EmitterWords(uint offset) { return emitterBuf.Load3(In(OWNER * EMITTER + offset, (ud[2].z >> 24) & 12)); }

uint Mixed(uint v)
{
    v = (v ^ (v >> 16) ^ 61) * 9;
    v = (v ^ (v >> 4)) * 0x27d4eb2d;
    return v ^ (v >> 15);
}

uint Spread(uint a, uint more)
{
    uint b = a * 0x915f77f5 + more;
    return (a ^ (a >> 16)) + (b ^ (b >> 16)) * 0x915f77f5;
}

uint Rolled(uint v, uint first, uint second)
{
    uint a = Spread(v * 0x915f77f5 + first, second);
    a = Spread((a ^ (a >> 16)) * 0x915f77f5 + 0xde475386, 0x22e0122b);
    a = (a ^ 61) * 9;
    a = (a ^ (a >> 4)) * 0x27d4eb2d;
    return a ^ (a >> 15);
}

float Chance(uint mixed, uint which)
{
    uint a = Stirred(SEED, which, SALT);
    uint b = Stirred(mixed, SEED, SALT);
    uint x = Stirred(SEED, a, b);
    uint y = Stirred(SEED, x, a);
    uint z = Stirred(SEED, Folded(y), Folded(x));
    return float((z & 0xffffff) ^ (z >> 12));
}

float3 Weights(uint rolled, bool middle)
{
    float u = float(rolled & 0xffff);
    float v = float(rolled >> 16);
    bool over = 1.0 < asfloat(0x37800080) * (u + v);
    float3 weights;
    weights.x = select(over, mad(asfloat(0xb7800080), u, 1.0), asfloat(0x37800080) * u);
    weights.y = select(over, mad(asfloat(0xb7800080), v, 1.0), asfloat(0x37800080) * v);
    weights.z = 1.0 - weights.x - weights.y;
    return select(middle, asfloat(0x3eaaaaab), weights);
}

float3 Scaled(float3 v, float by) { return float3(Times(v.x, by, true), Times(v.y, by, true), Times(v.z, by, true)); }

float3 Between(Corners at, float3 weights) { return mad(at.c, weights.z, mad(at.b, weights.y, Scaled(at.a, weights.x))); }

bool Turns(Rows rows) { return any(or(0.0 < rows.x, rows.x < 0.0)); }

bool Inside(float3 at, Part part, uint volumes, uint partShift)
{
    Rows rows = ReadRows(partBuf, part.at + 116, partShift);
    uint shift = (ud[2].z >> 14) & 12;
    bool inside = false;
    for (uint v = 0; v < min(volumes, TURNS); v++)
    {
        uint number = (OWNER << 4) + v;
        Sphere sphere = ReadSphere(volumeBuf, number, shift, rows);
        float3 above = asfloat(volumeBuf.Load3(In(number * VOLUME + 16, shift)));
        float3 below = asfloat(volumeBuf.Load3(In(number * VOLUME + 28, shift)));
        float3 way = at - sphere.middle;
        float3 scale = mad(below - above, select(0.0 > way, 1.0, 0.0), above);
        way = float3(Times(scale.x, way.x, true), Times(scale.y, way.y, true), Times(scale.z, way.z, true));
        inside = or(inside, mad(way.z, way.z, mad(way.x, way.x, way.y * way.y)) < sphere.reach);
    }
    return inside;
}

uint Look()
{
    uint look = lookBuf.Load(In(4, (ud[2].z << 2) & 12));
    if (look == NONE)
        return 0xffffff;
    uint word = looksBuf.Load(In(look << 2, (ud[2].z >> 16) & 12));
    return word < 0x1000000 ? (word & 0xffff0000) | (look & 0xffff) : word;
}

void Bear(Birth birth, uint partNumber, Part part, Emitter emitter, uint partShift);

uint2 Alone(uint lane) { return lane < 32 ? uint2(1u << lane, 0) : uint2(0, 1u << (lane & 31)); }

uint First(uint2 lanes) { return lanes.x ? firstbitlow(lanes.x) : 32 + firstbitlow(lanes.y); }

Turn Opening()
{
    uint told;
    countBuf.InterlockedAdd(In(OWNER << 2, (ud[2].z >> 26) & 12), asked, told);
    uint2 room = roomBuf.Load2(In(OWNER * 12, (ud[2].z >> 12) & 12));
    uint most = room.x - room.y + asuint(heldBuf.Load(min(OWNER, LAST_ENTRY)).x);
    firstSlot = room.y + told;
    born = told + asked > most ? (most >= told ? most - told : 0) : asked;

    Turn turn;
    turn.lanes = NONE;
    turn.left = 0;
    turn.listed = 0;
    turn.next = 0;
    for (uint lane = 0; lane < LANES; lane++)
        if (givenBy[lane])
        {
            leftOf[turn.listed] = int(givenBy[lane]);
            laneOf[turn.listed] = lane;
            turn.left += clamp(int(givenBy[lane]), 0, MOST_TAKEN);
            turn.listed++;
        }
    for (uint each = 0; each < LANES; each++)
        placeOf[each] = each % turn.listed;
    return turn;
}

void Share(inout Turn turn)
{
    uint2 found = 0;
    uint2 seeking = 0;
    for (uint2 all = turn.lanes; any(all); )
    {
        uint lane = First(all);
        uint2 alone = Alone(lane);
        all &= ~alone;
        if (leftOf[placeOf[lane]] > 0)
        {
            leftOf[placeOf[lane]]--;
            turn.left--;
            found |= alone;
        }
        else
            seeking |= alone;
    }
    while (any(seeking) && turn.left)
        for (uint2 all = seeking; any(all); )
        {
            uint lane = First(all);
            uint2 alone = Alone(lane);
            all &= ~alone;
            uint place = (placeOf[lane] ? placeOf[lane] : turn.listed) - 1;
            placeOf[lane] = place;
            if (leftOf[place] > 0)
            {
                leftOf[place]--;
                turn.left--;
                found |= alone;
                seeking &= ~alone;
            }
            else if (place == lane % turn.listed)
                seeking &= ~alone;
        }
    turn.lanes = found;
    for (uint each = 0; each < LANES; each++)
    {
        bool has = any(found & Alone(each)) && turn.next < born;
        rankOf[each] = has ? turn.next : NONE;
        turn.next += uint(has);
    }
    again = any(found) && turn.next < born;
}

[numthreads(LANES, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    asked = 0;
    GroupMemoryBarrierWithGroupSync();

#ifdef OF_A_RUN
    launch = runBuf.Load2((ud[1].z + group.x) << 3);
#endif
    uint number = (GROUP << 6) + thread;
    uint partNumber = PART_NUMBER;
    uint shifts = ud[2].z;
    uint partShift = (shifts >> 20) & 12;
    Part part = ReadPart(partBuf, partNumber, partShift);
    Emitter emitter = ReadEmitter(emitterBuf, OWNER, (shifts >> 24) & 12);
    uint given = 0;
    if (partNumber < partsCb[0].x && number < part.bones.x && emitter.volumes && int(part.flags) >= 0)
        given = GivenBy(number, part, emitter, OWNER, partBuf, partShift, volumeBuf, (shifts >> 14) & 12, boneBuf,
            (shifts >> 22) & 12, remapBuf, (shifts >> 18) & 12);
    givenBy[thread] = given;
    if (given)
        InterlockedAdd(asked, given);
    GroupMemoryBarrierWithGroupSync();
    if (!asked)
        return;

    Turn turn = (Turn)0;
    if (thread == 0)
        turn = Opening();
    for (uint round = 0; round < TURNS; round++)
    {
        if (thread == 0)
            Share(turn);
        GroupMemoryBarrierWithGroupSync();
        if (rankOf[thread] != NONE)
        {
            Birth birth;
            birth.number = number;
            birth.source = (GROUP << 6) + laneOf[placeOf[thread]];
            birth.rank = rankOf[thread];
            birth.born = born;
            birth.slot = firstSlot + birth.rank;
            Bear(birth, partNumber, part, emitter, partShift);
        }
        bool more = again;
        GroupMemoryBarrierWithGroupSync();
        if (!more)
            return;
    }
}
