// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Bulb
{
    uint4 r0, r1, r2, r3, r4, r5;
    float3 to, l, f, u, r;
    float d2, along;
};

struct Beam
{
    float power;
    float over;
    float range;
    float3 way;
    float2 rim;
    float2 slide;
};

float Half(uint v) { return f16tof32(v); }
float High16(uint v) { return f16tof32(v >> 16); }

float3 Axis(uint a, uint b)
{
    float3 v = Lo3(a, b);
    return mad(rsqrt(mad(v.z, v.z, mad(v.x, v.x, mad(v.y, v.y, 0.0)))), v, 0.0);
}

float3 Side(float3 a, float3 b)
{
    return float3(mad(a.x, b.z, -(a.z * b.x)), mad(a.z, b.y, -(a.y * b.z)), mad(a.y, b.x, -(a.x * b.y)));
}

float3 Edge(float3 a, float3 b)
{
    float3 k = Side(a, b);
    return Near(mad(k.z, k.z, mad(k.y, k.y, k.x * k.x))) * k;
}

float3 Way(float3 v) { return v * rsqrt(Dot(v, v)); }

float Turn(float3 a, float3 b)
{
    float x = mad(a.z, b.z, mad(a.y, b.y, a.x * b.x));
    float m = abs(x);
    float k = mad(mad(mad(mad(mad(-0.00436013239, m, 0.0194674674), m, -0.0451302677), m, 0.087973088), m, -0.214532927), m, 1.57079637);
    float r = sqrt(1.0 - m);
    return x < 0.0 ? k * r : mad(-k, r, 3.14159274);
}

float Fade(uint word, float d2)
{
    float q = mad(Half(word), d2, 0.0);
    return saturate(mad(-q, q, 1.0));
}

Bulb Mount(uint at, uint4 r0, uint4 r1, float3 to, float d2)
{
    Bulb b;
    b.r0 = r0;
    b.r1 = r1;
    b.r2 = lampBuf.Load4(LAMP(at + 32));
    b.r3 = lampBuf.Load4(LAMP(at + 48));
    b.r4 = lampBuf.Load4(LAMP(at + 64));
    b.r5 = lampBuf.Load4(LAMP(at + 80));
    b.to = to;
    b.d2 = d2;
    b.l = Near(d2) * to;
    b.f = Axis(r1.y, r1.z);
    b.u = Axis(b.r2.x, b.r2.y);
    b.r = Side(b.u, b.f).yxz;
    b.along = Dot(to, b.f);
    return b;
}

float Shut(uint at, uint4 r1, uint count, float3 to, float gate)
{
    [branch] if ((r1.z & 1u << 24) == 0) return gate;
    float cut = 1.0;
    [loop] for (uint i = 0; i < count; i++)
    {
        float4 plane = asfloat(lampBuf.Load4(LAMP(at + 160 + 32 * i)));
        float s = saturate(mad(-to.z, plane.z, mad(-to.x, plane.x, -to.y * plane.y)) + plane.w);
        cut = (s * s) * cut;
    }
    return ((r1.z & 1u << 27) != 0 ? 1.0 - cut : cut) * gate;
}

Beam Shine(Bulb b, float3 p, float3 n, float share, float soft, bool sea)
{
    Beam o;
    uint kind = b.r1.z >> 30;
    float power = asfloat(b.r5.z), slope = Half(b.r3.w), base = asfloat(b.r3.z);
    float2 size = float2(Half(b.r2.w), High16(b.r2.w));
    float bulk = mad(size.x, size.x, 0.0);
    float fade = Fade(b.r0.w, b.d2);
    o.range = b.d2;
    o.way = b.l;
    o.rim = 0.0;
    o.slide = 0.0;
    o.power = 0.0;
    o.over = 1.0;
    [branch] if (kind == 1)
    {
        float hub = float(b.r4.x >> 24);
        float g = saturate(mad(max(0.0, mad(-b.along, 1.0, -High16(b.r5.w))), Half(b.r5.w), 0.0));
        float3 side = mad(-b.f, -b.along, -b.to);
        float3 e = mad(b.f, 0.00392156886 * hub, b.to);
        float wide = saturate(mad((g * g) * mad(Half(b.r4.y), 1.0, -High16(b.r4.y)), mad(g, -2.0, 3.0), High16(b.r4.y)) * sqrt(Dot(side, side)));
        float c = saturate(mad(saturate(mad(-b.f.z, b.l.z, mad(b.f.x, -b.l.x, -(b.f.y * b.l.y)))), Half(b.r1.w), High16(b.r1.w)));
        float c2 = c * c;
        o.over = bulk * (1.0 / ((bulk + soft) + Dot(e, e)));
        o.power = (((((fade * fade) * share) * saturate(mad(slope, b.d2, base))) * c) * mad(c2 * c2, mad(-c, c, mad(-c, c, 3.0)), mad(c, -c, c))) * mad(-(wide * wide), mad(wide, -2.0, 3.0), 1.0);
        o.power = (power * o.over) * o.power;
        o.way = e;
        o.slide.x = mad(-0.00392156886, hub, -b.along);
    }
    else if (kind == 3)
    {
        [branch] if (b.along < 0.0)
        {
            float s = mad(-b.to.z, b.u.z, mad(-b.to.x, b.u.x, -(b.to.y * b.u.y)));
            float t = mad(-b.to.z, b.r.z, mad(-b.to.x, b.r.x, -(b.to.y * b.r.y)));
            float3 m = mad(b.u, size.x, -mad(b.r, size.y, 0.0));
            float3 c1 = Way(mad(-b.r, size.y, mad(size.x, -b.u, b.to)));
            float3 c2 = Way(mad(b.r, size.y, mad(b.u, size.x, b.to)));
            float3 c3 = Way(m + b.to);
            float3 c4 = Way(b.to - m);
            float3 k1 = Edge(c3, c1), k2 = Edge(c2, c3), k3 = Edge(c4, c2), k4 = Edge(c1, c4);
            float solid = max(0.0, (((-6.28318548 + Turn(k1, k2)) + Turn(k2, k3)) + Turn(k3, k4)) + Turn(k4, k1));
            bool su = 0.0 <= s, sr = 0.0 <= t;
            float a = Dot(Way(mad(-(su ? size.x : -size.x), b.u, mad(-t, b.r, -b.to))), b.u);
            float d = Dot(Way(mad(-(sr ? size.y : -size.y), b.r, mad(-s, b.u, -b.to))), b.r);
            a = saturate(mad(su ? -a : a, Half(b.r1.w), High16(b.r1.w)));
            d = saturate(mad(sr ? -d : d, Half(b.r2.z), High16(b.r2.z)));
            float g = (fade * a) * d;
            o.power = (((((power * share) * saturate(mad(slope, b.d2, base))) * (-2.0 * a + 3.0)) * mad(d, -2.0, 3.0)) * (g * g)) * solid;
            float4 lean = float4(Dot(n, c3), Dot(n, c1), Dot(n, c2), Dot(n, c4));
            float4 front = saturate(lean), back = saturate(-lean);
            o.rim = float2(((front.x + front.y) + front.z) + front.w, ((back.x + back.y) + back.z) + back.w);
            o.slide = float2(s, t);
        }
    }
    else
    {
        [branch] if (kind == 2)
        {
            float3 pos = asfloat(b.r0.xyz);
            float3 rod = mad(size.y, b.f, 0.0);
            float3 from = mad(b.f, -(0.5 * size.y), pos);
            float t = saturate(Dot(p - from, rod) * (1.0 / Dot(rod, rod)));
            float3 c = mad(t, rod, from);
            float3 e = sea ? mad(t, rod, from - p) : c - p;
            o.range = Dot(e, e);
            o.rim.x = Dot(n, e * rsqrt(o.range));
            o.way = mad(pos - c, 0.00392156886 * float(b.r3.x >> 24), e);
            fade = Fade(b.r0.w, o.range);
        }
        o.over = bulk * (1.0 / (o.range + soft));
        o.power = (power * o.over) * (((fade * fade) * share) * saturate(mad(slope, o.range, base)));
    }
    return o;
}

float2 CurveAt(float cosine, float v)
{
    float s = sqrt(abs(cosine));
    s = cosine < 0.0 ? -s : s;
    return curveTex.SampleLevel(flatSamp, float2(mad(s, 0.5, 0.5), v), 0.0).xy;
}

float2 Curve(float cosine, float spread) { return CurveAt(cosine, sqrt(saturate(mad(0.0101010101, rsqrt(spread), -0.0101010101)))); }

float LampShade(uint slot, float3 p, float lean, float weight)
{
    uint at = slot * 136;
    uint2 head = shadeBuf.Load2(SHADE(at));
    float4 r0 = asfloat(shadeBuf.Load4(SHADE(at + 16)));
    float4 r1 = asfloat(shadeBuf.Load4(SHADE(at + 32)));
    float4 r2 = asfloat(shadeBuf.Load4(SHADE(at + 48)));
    float3 far = asfloat(shadeBuf.Load3(SHADE(at + 92)));
    float3 q = asfloat(gridBuf.Load3(GRID(220))) + (r2.yzw + p);
    float3 v = float3(mad(r0.z, q.z, mad(r0.x, q.x, r0.y * q.y)), mad(r1.y, q.z, mad(r0.w, q.x, r1.x * q.y)), mad(r2.x, q.z, mad(r1.z, q.x, r1.w * q.y)));
    uint map = min(head.y & 0x7ffffff, LAST_VIEW);
    float lit;
    [branch] if ((head.x & 3) == 3)
    {
        float k = 1.0 / v.z;
        Texture2D<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
        lit = tex.SampleCmpLevelZero(lessSamp, float2(mad(v.x * k, -0.5, 0.5), mad(v.y * k, 0.5, 0.5)), mad(far.x, sqrt(Dot(q, q)) - lean, -far.z));
    }
    else
    {
        float n = mad(v.z, v.z, mad(v.y, v.y, v.x * v.x));
        float3 w = -v * rsqrt(n);
        float3 a = abs(w);
        bool z = and(a.z >= a.x, a.z >= a.y);
        bool y = and(!z, a.y >= a.x);
        float m = select(z, w.z, select(y, w.y, w.x));
        float s = select(z, select(w.z < 0.0, -w.x, w.x), select(y, w.x, select(w.x < 0.0, w.z, -w.z)));
        float t = select(y, select(w.y < 0.0, -w.z, w.z), -w.y);
        uint face = select(z, 4u, select(y, 2u, 0u)) + select(m < 0.0, 1u, 0u);
        float k = 1.0 / abs(m * 2.0);
        Texture2DArray<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
        lit = tex.SampleCmpLevelZero(lessSamp, float3(mad(k, s, 0.5), mad(k, t, 0.5), float(face >> ((head.x >> 6) & 1))), mad(far.x, sqrt(n) - lean, -far.z));
    }
    if (STEPS) return mad(0.00392156886 * (-1.0 + mad(0.00392156886 * (-1.0 + lit), weight, 1.0)), weight, 1.0);
    float strength = 0.00392156886 * weight;
    return mad(strength, -1.0 + mad(strength, -1.0 + lit, 1.0), 1.0);
}

float3 Dye(uint word)
{
    float4 d = asfloat(dyeBuf.Load4(DYE((word & 511) << 4)));
    return d.w * d.xyz;
}

float3 LampTint(Bulb b, Beam o, uint at, uint4 r6, float3 dye, float3 cube, out float3 stain)
{
    uint kind = b.r1.z >> 30;
    uint first = b.r3.x & 0xffffff, second = b.r4.w & 0xffffff;
    float3 paint = 1.0;
    stain = 1.0;
    [branch] if ((first | second) != 0)
    {
        uint3 r7 = lampBuf.Load3(LAMP(at + 112));
        float2 uv = 0.0, uv2 = 0.0;
        float lod = mad(40.0, Half(b.r2.w), 0.0);
        bool flat = (kind & 1) != 0;
        [branch] if (kind == 1)
        {
            float k = 1.0 / mad(High16(b.r2.z), Dot(b.f, b.l), 0.0);
            uv.x = mad(mad(Half(r7.x), 0.5, 0.0), mad(Half(b.r2.z), Dot(b.r, b.l), 0.0) * k, 0.5);
            uv.y = mad(-mad(High16(r7.x), 0.5, 0.0), mad(Dot(b.u, b.l), Half(b.r2.z), 0.0) * k, 0.5);
            k = 1.0 / (1.0 + o.slide.x);
            uv2.x = mad(mad(mad(-o.way.z, b.r.z, mad(-o.way.x, b.r.x, -(o.way.y * b.r.y))), Half(r7.y), 0.0), k, Half(r7.z));
            uv2.y = mad(-mad(mad(-o.way.z, b.u.z, mad(-o.way.x, b.u.x, -(o.way.y * b.u.y))), High16(r7.y), 0.0), k, High16(r7.z));
            lod = float((b.r1.x >> 18) & 15) * saturate(mad(Half(b.r5.x), o.slide.x, 0.0));
        }
        else if (kind == 3)
        {
            float k = 1.0 / (1.0 - b.along);
            uv.x = mad(mad(mad(o.slide.y, High16(b.r5.x), 0.0), Half(r7.x), 0.0), k * 0.5, 0.5);
            uv.y = mad(-mad(mad(o.slide.x, Half(b.r5.x), 0.0), High16(r7.x), 0.0), k * 0.5, 0.5);
            uv2.x = mad(mad(o.slide.y, Half(r7.y), 0.0), k, Half(r7.z));
            uv2.y = mad(-mad(o.slide.x, High16(r7.y), 0.0), k, High16(r7.z));
            lod = float((b.r1.x >> 18) & 15) * saturate((-0.5 * b.along) * mad(High16(b.r5.x), 1.0, Half(b.r5.x)));
        }
        [branch] if (first != 0)
        {
            uint map = min(first, LAST_VIEW);
            float3 c;
            [branch] if (flat)
            {
                Texture2D<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
                [branch] if (kind == 1) c = tex.SampleLevel(borderSamp, uv, 0.0).xyz;
                else c = tex.SampleLevel(flatSamp, uv, 0.0).xyz;
            }
            else
            {
                TextureCube<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
                c = tex.SampleLevel(flatSamp, cube, 0.0).xyz;
            }
            uint t = b.r4.x & 0xffffff;
            if (t != 0) c = K(saturate(mad(0.00392156886, float3(t & 255, (t >> 8) & 255, t >> 16), 1.0 - c.y)), c.xxx);
            paint = mad(saturate(mad(Half(b.r3.y), o.range, asfloat(r6.y))), 1.0 - c, c);
        }
        [branch] if (second != 0)
        {
            uint map = min(second, LAST_VIEW);
            float3 c;
            [branch] if (flat)
            {
                Texture2D<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
                c = tex.SampleLevel(softSamp, uv2, lod).xyz;
            }
            else
            {
                TextureCube<float4> tex = ResourceDescriptorHeap[NonUniformResourceIndex(map)];
                c = tex.SampleLevel(wrapSamp, cube, lod).xyz;
            }
            stain = mad(-1.0 + c, 0.00392156886 * float((b.r5.y >> 9) & 255), 1.0);
        }
        if (first != 0) return Z(dye, paint);
    }
    return dye;
}

uint LampBit(uint cell, inout uint words, inout uint bits, inout uint from)
{
    [loop] while (bits == 0)
    {
        if (words == 0) return 0;
        uint k = firstbitlow(words);
        words &= words - 1;
        bits = cellBuf[cell + k + 1].x;
        from = (k << 5) + 24;
    }
    uint at = (from + firstbitlow(bits)) << 9;
    bits &= bits - 1;
    return at + 1;
}

float3 Lamps(Hit h, uint cell, uint head, float part, float3 sum)
{
    uint words = head & 127, bits = head & ~255u, from = 0u - 8u;
    float soft = 0.25 * h.soft, low = max(9.99999975e-05, 4.99999987e-05 * h.soft);
    bool wet = 0.0 < h.water;
    [loop] while (true)
    {
        uint at = LampBit(cell, words, bits, from);
        if (at == 0) break;
        at -= 1;
        uint4 r0 = lampBuf.Load4(LAMP(at)), r1 = lampBuf.Load4(LAMP(at + 16)), r6 = lampBuf.Load4(LAMP(at + 96));
        float3 to = asfloat(r0.xyz) - h.p;
        float d2 = Dot(to, to);
        uint kind = r1.z >> 30, slot = (r1.x >> 9) & 511;
        uint room = r6.z >> 16;
        float weight = float(r6.x >> 24);
        bool own = and(room != 0, and(room != 8189, room != 8191));
        bool open = or(h.room == 8190, or(room == h.room, and(!own, h.room == 8189)));
        bool cast = and(slot != 511, and((r6.w & 1u << 25) == 0, !(0.99000001 >= 0.00392156886 * weight)));
        if (((r1.z >> 17 | r6.w >> 24) & 1) != 0) continue;
        if (!or(open, cast)) continue;
        if (and(kind != 2, Fade(r0.w, d2) == 0.0)) continue;
        if (!open)
            if ((shadeBuf.Load(SHADE(slot * 136)) & 128) == 0) continue;

        Bulb b = Mount(at, r0, r1, to, d2);
        float gate = (r1.z & 1u << 20) != 0 ? h.indoor : 1.0;
        gate = (r1.z & 1u << 21) != 0 ? gate * (1.0 - h.indoor) : gate;
        gate = Shut(at, r1, b.r3.w >> 24, to, gate);
        float share = mad(Half((r1.x >> 17) & 0x7fe0), gate, 0.0) * saturate(mad(1.0 / low, Half(b.r2.w), 0.0));
        if (!(0.0 < share)) continue;
        float face = Dot(h.n, b.l);
        [branch] if (slot != 511)
        {
            share = LampShade(slot, h.p, and(0.0 >= face, h.glossy) ? 0.075 : 0.0, weight) * share;
            if (!(0.0 < share)) continue;
        }
        Beam o = Shine(b, h.p, h.n, share, soft, false);
        if (!(0.0 < o.power)) continue;
        float2 lit;
        [branch] if (kind == 3)
            lit = float2((0.0397887342 * o.power) * mad(4.0, saturate(face), o.rim.x), (0.0795774683 * o.power) * o.rim.y);
        else
            lit = o.power * Curve(kind == 2 ? o.rim.x : face, o.over);
        float3 v = kind == 2 ? o.way : b.l;
        float3 cube = CubeWay(float3(Dot(b.r, v), mad(-b.u.z, v.z, -mad(b.u.x, v.x, b.u.y * v.y)), Dot(b.f, v)));
        float3 stain;
        float3 dye = LampTint(b, o, at, r6, Dye(r1.x), cube, stain);
        bool sunk = (r1.z & 1u << 18) != 0;
        [branch] if (or(sunk, wet))
        {
            float run = sqrt(d2);
            run = wet ? min(max(0.100000001, (1.0 / max(9.99999975e-05, b.l.z)) * h.water), run) : run;
            float3 pass = exp2(Z(run, -1.44269502 * Dark(h.p.xy - viewCb[12].xy)));
            if (sunk != wet)
            {
                float c = max(0.0, sunk ? -b.l.z : b.l.z);
                float f = 1.0 - c;
                float f2 = f * f;
                pass = Z(sunk ? (c * c) * c : mad((f2 * f2) * f, -0.980000019, 0.980000019), pass);
            }
            dye = Z(pass, dye);
        }
        if ((b.r4.w & 0xffffff) != 0) dye = Z(dye, stain);
        lit.y = (0.00392156886 * lit.y) * float((b.r3.w >> 16) & 255);
        sum = mad(mad(h.glossy ? 0.318309873 * h.lobe.x : 0.318309873, lit.x, (h.glossy ? 0.954929531 * h.lobe.y : 0.0) * lit.y), dye * part, sum);
    }
    return sum;
}

float3 SeaLamps(float3 p, float len)
{
    float3 sum = 0.0;
    uint cell = LampCell(p);
    if (cell == 0xffffffff) return sum;
    cell <<= 3;
    uint head = cellBuf[cell].x;
    uint words = head & 127, bits = head & ~255u, from = 0u - 8u;
    float soft = 0.0250000004 * len, low = max(9.99999975e-05, 4.99999987e-06 * len);
    [loop] while (true)
    {
        uint at = LampBit(cell, words, bits, from);
        if (at == 0) break;
        at -= 1;
        uint4 r0 = lampBuf.Load4(LAMP(at)), r1 = lampBuf.Load4(LAMP(at + 16));
        if ((r1.z & (1u << 17 | 1u << 20)) != 0) continue;
        float3 to = asfloat(r0.xyz) - p;
        float d2 = Dot(to, to);
        Bulb b = Mount(at, r0, r1, to, d2);
        float share = mad(Half((r1.x >> 17) & 0x7fe0), Shut(at, r1, b.r3.w >> 24, to, 1.0), 0.0) * saturate(mad(1.0 / low, Half(b.r2.w), 0.0));
        Beam o = Shine(b, p, 0.0, share, soft, true);
        if (0.0 < o.power) sum = mad(0.0795774683 * o.power, Dye(r1.x), sum);
    }
    return sum;
}
