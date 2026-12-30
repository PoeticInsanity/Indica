// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[6]; };
cbuffer PassCb : register(b128, space1) { uint4 passCb[48]; };

Buffer<uint4> tileBuf : register(t0, space4);
Buffer<uint4> rayBuf : register(t1, space4);

RWByteAddressBuffer countBuf : register(u0, space4);
RWTexture2D<uint> pointTex : register(u1, space4);
RWTexture2D<float2> lengthOut : register(u2, space4);
RWTexture2D<uint> binOut : register(u3, space4);
RWBuffer<uint> hitOut : register(u4, space4);
RWBuffer<uint> materialOut : register(u5, space4);

static const uint LEFT_OUT = 1u << 29;
static const uint TRACED = 1u << 31;
static const uint NO_POINT = 0xffffffff;
static const uint NO_BIN = 0xffff;
static const float NO_LENGTH = -1.0;
static const uint3 NO_HIT = uint3(0xf8003c00, 0xfffe03ff, 0x0ffff800);

bool Waits(uint texel) { return and(texel != NO_POINT, (texel & (LEFT_OUT | TRACED)) == TRACED); }

[numthreads(32, 1, 1)]
void main(uint3 gid : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint tile = tileBuf[gid.x + ud[3].x].x, bin = passCb[39].x;
    bool missed = false;
    [branch] if (lane <= (tile >> 27) - 1)
    {
        uint ray = rayBuf[(tile & 0x7ffffff) + lane].x;
        uint2 at = uint2(ray & 0xffff, ray >> 16);
        missed = Waits(pointTex[at]);
        [branch] if (missed)
        {
#ifdef ROOM
            pointTex[at] = NO_POINT;
#else
            uint place = uint(mad(asfloat(passCb[min(ud[1].z, 2)].x), float(at.y), float(at.x)));
            lengthOut[at] = float2(NO_LENGTH, lengthOut[at].y);
            hitOut[3 * place] = NO_HIT.x;
            hitOut[3 * place + 1] = NO_HIT.y;
            hitOut[3 * place + 2] = NO_HIT.z;
            materialOut[place] = 0;
            if (bin != NO_BIN) binOut[at] = bin;
#endif
        }
    }
#ifndef ROOM
    uint many = WaveActiveCountBits(missed), before;
    if (and(many != 0, bin != NO_BIN) && WaveIsFirstLane()) countBuf.InterlockedAdd(4 * bin + ((ud[5].w >> 30) << 2), many, before);
#endif
}
