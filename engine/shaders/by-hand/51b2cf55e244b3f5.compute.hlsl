// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer RuleCb : register(b128, space1) { uint4 ruleCb[4096]; };

ByteAddressBuffer viewBuf : register(t128, space1);
ByteAddressBuffer gridBuf : register(t129, space1);
ByteAddressBuffer headBuf : register(t0, space4);
Buffer<uint4> noteBuf : register(t1, space4);

RWBuffer<uint4> noteOut : register(u0, space4);

#define REACH 8
#define STEPS (2 * REACH + 1)
#define LAST_TEXEL 134217727

#define VIEW(o) (((ud[2].y & 3) << 2) + (o))
#define GRID(o) ((ud[2].y & 12) + (o))
#define HEAD(i) ((i) * 12 + ((ud[2].y >> 28) & 12))

float3 Turned(uint bits)
{
    float x = mad(0.00784313772, float(bits & 255), -1.0);
    float y = mad(0.00784313772, float((bits >> 8) & 255), -1.0);
    float z = mad(0.00784313772, float((bits >> 16) & 255), -1.0);
    float k = rsqrt(mad(z, z, mad(x, x, y * y)));
    return float3(k * x, k * y, z * k);
}

[numthreads(32, 1, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint probe = ((group.x + ud[2].x) << 5) + local.x;
    uint3 grid = gridBuf.Load3(GRID(1796));
    uint3 head = headBuf.Load3(HEAD(probe));
    float3 a = asfloat(viewBuf.Load3(VIEW(16)));
    float3 b = asfloat(viewBuf.Load3(VIEW(28)));
    float3 c = asfloat(viewBuf.Load3(VIEW(40)));
    float2 unit = asfloat(viewBuf.Load2(VIEW(76)));
    uint own = noteBuf[min(probe, LAST_TEXEL)].y;
    uint4 old = noteOut[min(probe, LAST_TEXEL)];

    uint seen = grid.y * grid.x;
    float depth = asfloat(head.y);
    if (seen * ruleCb[31].y <= probe || !(0.0 <= depth))
        return;

    bool down = ud[1].z != 0;
    uint2 pixel = uint2(head.x & 8191, (head.x >> 13) & 8191);
    uint2 tile = pixel / grid.z;
    bool counts[STEPS];
    uint2 heads[STEPS];
    uint notes[STEPS];
    [unroll] for (uint i = 0; i < STEPS; i++) {
        uint2 at = tile + (down ? uint2(0, i - REACH) : uint2(i - REACH, 0));
        counts[i] = and(and(at.x < grid.x, at.y < grid.y), or(i != REACH, seen <= probe));
        uint other = counts[i] ? grid.x * at.y + at.x : probe;
        heads[i] = headBuf.Load2(HEAD(other) + 4);
        notes[i] = noteBuf[min(other, LAST_TEXEL)].y;
    }

    float3 n = Turned(head.z);
    float x = mad(unit.x + unit.x, 0.5 + float(pixel.x), -1.0);
    float y = mad(-(unit.y + unit.y), 0.5 + float(pixel.y), 1.0);
    float3 pos = depth * float3(mad(a.x, x, mad(y, a.y, a.z)), mad(b.x, x, mad(y, b.y, b.z)), mad(c.x, x, mad(y, c.y, c.z)));
    float flat = mad(pos.x, n.x, pos.y * n.y);
    float off = abs(flat + (pos.z * n.z - mad(pos.z, n.z, flat)));
    float inverse = 1.0 / depth;
    off = or(off == 0.0, inverse == 0.0) ? 0.0 : off * inverse;
    float level = exp2(-10000.0 * (off * off));
    float per = 1.0 / max(0.00100000005, depth);

    float low = 0.0666666701 * float(own & 15);
    float high = 0.0666666701 * float(own >> 4);
    float total = 1.0;
    [unroll] for (uint k = 0; k < STEPS; k++) {
        float far = asfloat(heads[k].x);
        float3 m = Turned(heads[k].y);
        float facing = saturate(mad(n.z, m.z, mad(n.x, m.x, n.y * m.y)));
        float gap = abs(depth - far);
        gap = saturate(or(gap == 0.0, per == 0.0) ? 0.0 : gap * per);
        float w = (facing * (1.0 / mad(float(abs(int(k) - REACH)), 0.5, 1.0))) * saturate(-gap * 1.33333337 + 1.0);
        float part = or(w == 0.0, level == 0.0) ? 0.0 : w * level;
        bool taken = and(counts[k], 0.0 <= far);
        total = taken ? mad(w, level, total) : total;
        low = taken ? mad(0.0666666701 * float(notes[k] & 15), part, low) : low;
        high = taken ? mad(0.0666666701 * float(notes[k] >> 4), part, high) : high;
    }
    if (0.0 < total) {
        float each = 1.0 / total;
        low = low == 0.0 ? 0.0 : low * each;
        high = high == 0.0 ? 0.0 : high * each;
    }

    uint kind = head.z >> 24;
    if (ud[1].z == 1 && ((kind & 3) == 1 || (kind & 7) == 2))
        high = 0.0;
    uint note = down ? uint(255.0 * max(low, high)) : uint(15.0 * high) << 4 | uint(15.0 * low);
    noteOut[min(probe, LAST_TEXEL)] = uint4(old.x, note, old.zw);
}
