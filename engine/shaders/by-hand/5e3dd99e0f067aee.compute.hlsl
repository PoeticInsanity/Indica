// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "births.hlsli"

void Bear(Birth birth, uint partNumber, Part part, Emitter emitter, uint partShift)
{
    uint boneShift = (ud[2].z >> 22) & 12;
    uint remapShift = (ud[2].z >> 18) & 12;
    uint mixed = Mixed(birth.number + emitter.seed);
    float2 times = EmitterFloat2(392);
    float moment = mad(times.y, Times(float(birth.rank), 1.0 / float(birth.born), true), times.x);
#include "birthplace.hlsli"
    float2 speeds = EmitterFloat2(328);
    float3 heading = asfloat(EmitterWords(344));
    heading = Scaled(heading, mad(UNIT * Chance(mixed, 23), speeds.y - speeds.x, speeds.x));
    float squared = mad(heading.z, heading.z, mad(heading.x, heading.x, heading.y * heading.y));
    float speed = 0.0;
    if (asfloat(0x38d1b717) <= squared)
    {
        speed = sqrt(squared);
        precise float by = rsqrt(squared);
        precise float3 turned = Scaled(heading, by);
        heading = turned;
    }
    else
        heading = float3(0.0, 0.0, 1.0);

    uint rules = EmitterWords(600).x;
    float2 lives = EmitterFloat2(312);
    float life = mad(UNIT * Chance(mixed, 24), lives.y - lives.x, lives.x);
    float spent = rules & SPENT_BY_DRAW ? Times(UNIT * life, Chance(mixed, 25), true) : Times(EmitterFloat(552), moment, true);
    float2 frames = EmitterFloat2(400);
    uint frame = uint(floor(mad(UNIT * Chance(mixed, 26), frames.y - frames.x, frames.x + 0.5)));
    float3 push = rules & PUSHED_BY_SPEED ? Scaled(heading, speed) : facing;
    uint3 last = EmitterWords(1240);

    uint to = birth.slot * PARTICLE;
    uint shift = (ud[2].z >> 28) & 12;
    particleBuf.Store3(In(to, shift), asuint(world));
    particleBuf.Store3(In(to + 12, shift), asuint(world));
    particleBuf.Store3(In(to + 24, shift), asuint(push));
    particleBuf.Store4(In(to + 36, shift), asuint(float4(heading, speed)));
    particleBuf.Store4(In(to + 52, shift), uint4((partNumber & 0xff) | ((birth.source << 8) & 0xffff00) | FULL, mixed, 0, asuint(life)));
    particleBuf.Store2(In(to + 68, shift), uint2(asuint(spent), (frame << 8) | frame));
    particleBuf.Store3(In(to + 76, shift), uint3(last.x | (inside ? INSIDE : OUTSIDE), last.yz));
    particleBuf.Store2(In(to + 88, shift), uint2(Look(), EmitterWords(616).x));
}
