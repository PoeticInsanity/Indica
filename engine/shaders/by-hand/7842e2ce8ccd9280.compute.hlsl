// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "emitters.hlsli"

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer PartsCb : register(b128, space1) { uint4 partsCb[4096]; };
ByteAddressBuffer partBuf : register(t1, space4);
ByteAddressBuffer emitterBuf : register(t2, space4);
ByteAddressBuffer volumeBuf : register(t3, space4);
ByteAddressBuffer boneBuf : register(t4, space4);
ByteAddressBuffer remapBuf : register(t5, space4);
RWByteAddressBuffer totalBuf : register(u0, space4);

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
#ifdef OF_A_RUN
    launch = runBuf.Load2((ud[1].z + group.x) << 3);
#endif
    uint number = (GROUP << 6) + thread;
    uint shifts = ud[2].z;
    uint partShift = (shifts >> 26) & 12;
    if (PART_NUMBER >= partsCb[0].x)
        return;
    Part part = ReadPart(partBuf, PART_NUMBER, partShift);
    Emitter emitter = ReadEmitter(emitterBuf, OWNER, (shifts >> 24) & 12);
    if (number >= part.bones.x || !emitter.volumes)
        return;

    uint given = GivenBy(number, part, emitter, OWNER, partBuf, partShift, volumeBuf, (shifts >> 22) & 12, boneBuf,
        (shifts >> 20) & 12, remapBuf, (shifts >> 18) & 12);
    if (given)
        totalBuf.InterlockedAdd(In(OWNER << 2, (shifts >> 28) & 12), given);
}
