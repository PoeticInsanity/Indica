// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Spot
{
    float3 at;
    float3 base;
    float edge;
    uint level;
};

struct Find
{
    uint at;
    uint seat;
    bool found;
};

struct Cube
{
    uint4 row;
    uint2 up;
    uint4 word0, word1;
};

float3 Rung(uint i, float3 p, bool kept)
{
    float4 a = asfloat(gridBuf.Load4(GRID((kept ? 1668 : 1588) + (i << 4))));
    float b = asfloat(gridBuf.Load(GRID((kept ? 1600 : 1680) + (i << 4))));
    float3 scale = kept ? float3(b, b, a.w) : float3(a.w, a.w, b);
    return and(KEPT, and(!kept, i == 0)) ? a.xyz + scale * p : mad(scale, p, a.xyz);
}

Spot Locate(float3 p, bool kept)
{
    uint last = gridBuf.Load(GRID(1840)) - 1;
    uint2 wide = gridBuf.Load2(GRID(1420));
    float3 q0 = Rung(0, p, kept), q1 = Rung(1, p, kept), q2 = Rung(2, p, kept), q3 = Rung(3, p, kept), q4 = Rung(4, p, kept);
    float e0 = Most(abs(q0)), e1 = Most(abs(q1)), e2 = Most(abs(q2)), e3 = Most(abs(q3)), e4 = Most(abs(q4));
    bool in0 = or(e0 < 1.0, last == 0), in1 = or(e1 < 1.0, last == 1), in2 = or(e2 < 1.0, last == 2), in3 = or(e3 < 1.0, last == 3);
    Spot s;
    s.level = select(in0, 0u, select(in1, 1u, select(in2, 2u, select(in3, 3u, 4u))));
    s.edge = select(s.level == last, select(in0, e0, select(in1, e1, select(in2, e2, select(in3, e3, e4)))), 0.0);
    float3 q = select(in0, q0, select(in1, q1, select(in2, q2, select(in3, q3, q4))));
    q = max(0.0, mad(float3(wide.xxy), mad(q, 0.5, 0.5), -0.5));
    s.at = Frac(q);
    s.base = floor(q);
    return s;
}

float Lean(float x, float y, float3 n, bool back) { return back ? mad(y, n.y, x * n.x) : mad(x, n.x, y * n.y); }

uint Corner(float3 f, float3 dice, float3 n, bool back)
{
    bool3 c = dice < f;
    float3 low = -f, high = 1.0 - f;
    float3 a = select(c, high, low), b = select(c, low, high);
    float aa = Lean(a.x, a.y, n, back), ba = Lean(b.x, a.y, n, back), ab = Lean(a.x, b.y, n, back), bb = Lean(b.x, b.y, n, back);
    uint flip = select(0.0 > mad(b.z, n.z, ba), 3u, 5u);
    flip = select(0.0 > mad(a.z, n.z, bb), flip, 6u);
    flip = select(0.0 > mad(b.z, n.z, aa), flip, 1u);
    flip = select(0.0 > mad(a.z, n.z, ab), flip, 2u);
    flip = select(0.0 > mad(a.z, n.z, ba), flip, 4u);
    flip = select(0.0 > mad(a.z, n.z, aa), flip, 0u);
    return (select(c.x, 4u, 0u) | select(c.y, 2u, 0u) | select(c.z, 1u, 0u)) ^ flip;
}

float3 Beyond(Spot s, uint2 wide) { return min(s.base + 1.0, float2(wide).xxy - 1.0); }

Cube Words(Buffer<uint4> words, Spot s, float3 next, uint2 wide)
{
    uint3 c0 = uint3(s.base), c1 = uint3(next);
    uint slab = wide.y * wide.x;
    uint2 x = (slab * wide.x) * s.level + slab * uint2(c0.x, c1.x), y = wide.y * uint2(c0.y, c1.y);
    Cube c;
    c.row = uint4(x.x + y.x, x.x + y.y, x.y + y.x, x.y + y.y);
    c.up = uint2(c0.z, c1.z);
    c.word0 = uint4(words[c.row.x + c.up.x].x, words[c.row.y + c.up.x].x, words[c.row.z + c.up.x].x, words[c.row.w + c.up.x].x);
    c.word1 = uint4(words[c.row.x + c.up.y].x, words[c.row.y + c.up.y].x, words[c.row.z + c.up.y].x, words[c.row.w + c.up.y].x);
    return c;
}

uint Four(uint4 v, uint i) { return select((i & 2) != 0, select((i & 1) != 0, v.w, v.z), select((i & 1) != 0, v.y, v.x)); }
uint WordAt(Cube c, uint k) { return select((k & 1) != 0, Four(c.word1, k >> 1), Four(c.word0, k >> 1)); }
uint SeatAt(Cube c, uint k) { return Four(c.row, k >> 1) + select((k & 1) != 0, c.up.y, c.up.x); }

uint Eight(bool4 even, bool4 odd)
{
    uint4 a = select(even, uint4(1, 4, 16, 64), 0u), b = select(odd, uint4(2, 8, 32, 128), 0u);
    return ((a.x | b.x) | (a.y | b.y)) | ((a.z | b.z) | (a.w | b.w));
}

uint Next(uint mask, uint pick) { return select(((mask >> pick) & 1) != 0, pick, firstbitlow(mask)); }

float2 Tile(uint word) { return float2(uint2(word & 127, (word >> 7) & 1023) * 10u + 1u); }
float2 Middle(uint word) { return float2(uint2(word & 127, (word >> 7) & 1023) * 10u + 5u); }

uint2 Want(uint room)
{
    uint keep = select(room == 8190, 0x20000000u, select(room > 8188, 0xa0000000u, 0xbffe0000u));
    uint same = select(room > 8189, 0u, select(room == 8189, 0x80000000u, (room + (room & 4096)) << 17));
    return uint2(keep, same);
}

bool4 Mine(uint4 word, uint2 want) { return (word & want.x) == want.y; }

Find Search(Buffer<uint4> words, Texture2D<float4> reach, bool kept, Spot s, uint pick, float3 near, float3 hit, float3 n, uint room, bool solid, float least)
{
    uint2 wide = gridBuf.Load2(GRID(1420));
    float2 atlas = asfloat(gridBuf.Load2(GRID(1748)));
    float4 a = asfloat(gridBuf.Load4(GRID((kept ? 1508 : 1428) + (s.level << 4))));
    float b = asfloat(gridBuf.Load(GRID((kept ? 1440 : 1520) + (s.level << 4))));
    float3 scale = kept ? float3(b, b, a.w) : float3(a.w, a.w, b);
    float2 part = 1.0 / float2(wide);
    float3 next = Beyond(s, wide);
    Cube cube = Words(words, s, next, wide);
    float3 m0 = mad(scale, mad((0.5 + s.base) * part.xxy, 2.0, -1.0), a.xyz);
    float3 m1 = mad(scale, mad((0.5 + next) * part.xxy, 2.0, -1.0), a.xyz);
    float3 e0 = m0 - hit, e1 = m1 - hit;
    float3 t0 = mad(-0.0425, abs(e0), e0 * n), t1 = mad(-0.0425, abs(e1), e1 * n);
    float4 t = float4(t0.x + t0.y, t0.x + t1.y, t1.x + t0.y, t1.x + t1.y);
    uint2 want = Want(room);
    uint mask = Eight(and(Mine(cube.word0, want), t > -t0.z), and(Mine(cube.word1, want), t > -t1.z));
    [branch] if (room == 8191) mask &= Eight((cube.word0 & 0x1ffe0000) != 0, (cube.word1 & 0x1ffe0000) != 0);
    uint k = Next(mask, pick);
    float cap = (3.46410155 * scale.x) * part.x;
    Find r;
    r.at = 0;
    r.seat = 0;
    r.found = false;
    [loop] while (mask != 0)
    {
        mask &= ~(1u << k);
        uint word = WordAt(cube, k);
        float3 m = select(uint3(k & 4, k & 2, k & 1) != 0, m1, m0);
        float3 d = m - near;
        float d2 = Dot(d, d);
        float inv = Near(d2);
        float len = sqrt(d2);
        float2 o = Fold(float3(d.xy * inv, -(d.z * inv)), select(d.xy > 0.0, 0x80000000u, 0u));
        float4 g = abs(reach.GatherRed(softSamp, atlas * mad(4.0, o, Middle(word))));
        g = select(solid, min(g, cap), select(g >= len, 1.0, 0.0));
        float2 f = float2(Frac(mad(o.x, 4.0, 3.5)), Frac(mad(o.y, 4.0, 3.5)));
        float top = mad(g.z - g.w, f.x, g.w);
        float seen = mad(mad(f.x, g.y - g.x, g.x) - top, f.y, top);
        float3 e = m - hit;
        float3 v = Near(Dot(e, e)) * e;
        float w = mad(v.z, n.z, mad(v.x, n.x, v.y * n.y));
        bool open = true;
        if (solid) open = seen >= len;
        else w = (least > 0.0 ? max(least, seen) : seen) * w;
        if (and(open, 0.0736806318 <= w))
        {
            r.at = SeatAt(cube, k);
            r.seat = word & 0x1ffff;
            r.found = 0.0736806318 < w;
            break;
        }
        k = firstbitlow(mask);
    }
    return r;
}

float Bare(bool found, float open, float edge, float roof, uint room)
{
    float past = saturate(19.9999962 * (-0.949999988 + edge));
    float far = select(room != 8189, roof * past, 0.0);
    return select(and(found, 1.0 > open), select(0.0 < open, 1.0, 0.0), select(1.0 < edge, far, 0.0));
}

struct Bump
{
    float x, y, z, xz, yz, xy, xxyy, k;
};

Bump Shape(float3 n, bool back)
{
    Bump s;
    s.x = 1.02332771 * n.x;
    s.y = 1.02332771 * n.y;
    s.z = 1.02332771 * n.z;
    s.xz = (0.858085215 * n.x) * n.z;
    s.yz = (0.858085215 * n.y) * n.z;
    s.xy = (0.858085215 * n.x) * n.y;
    s.xxyy = 0.429042608 * mad(n.x, n.x, -(n.y * n.y));
    s.k = back ? 0.785398185 * mad(0.946175992 * n.z, n.z, -0.315391988) : mad(n.z * n.z, 0.743124902, -0.247708291);
    return s;
}

float3 Flow(uint seat, Bump s, float scale)
{
    uint at = LOBE(seat * 56);
    uint4 a = lobeBuf.Load4(at), b = lobeBuf.Load4(at + 16), c = lobeBuf.Load4(at + 32);
    uint2 d = lobeBuf.Load2(at + 48);
    float3 v;
    v.x = mad(f16tof32(a.x), 0.886227548, 0.0);
    v.x = mad(f16tof32(a.y >> 16), s.x, v.x);
    v.x = mad(f16tof32(a.z), s.y, v.x);
    v.x = mad(f16tof32(b.x), s.z, v.x);
    v.x = mad(f16tof32(b.z), s.xz, v.x);
    v.x = mad(f16tof32(b.w >> 16), s.xxyy, v.x);
    v.x = mad(f16tof32(c.x), s.yz, v.x);
    v.x = mad(f16tof32(c.z), s.xy, v.x);
    v.x = mad(f16tof32(d.x), s.k, v.x);
    v.y = mad(f16tof32(a.x >> 16), 0.886227548, 0.0);
    v.y = mad(f16tof32(a.z >> 16), s.y, v.y);
    v.y = mad(f16tof32(a.w >> 16), s.x, v.y);
    v.y = mad(f16tof32(b.x >> 16), s.z, v.y);
    v.y = mad(f16tof32(b.z >> 16), s.xz, v.y);
    v.y = mad(f16tof32(c.x >> 16), s.yz, v.y);
    v.y = mad(f16tof32(c.y >> 16), s.xxyy, v.y);
    v.y = mad(f16tof32(c.z >> 16), s.xy, v.y);
    v.y = mad(f16tof32(d.x >> 16), s.k, v.y);
    v.z = mad(f16tof32(a.y), 0.886227548, 0.0);
    v.z = mad(f16tof32(a.w), s.y, v.z);
    v.z = mad(f16tof32(b.y), s.z, v.z);
    v.z = mad(f16tof32(b.y >> 16), s.x, v.z);
    v.z = mad(f16tof32(b.w), s.xz, v.z);
    v.z = mad(f16tof32(c.y), s.yz, v.z);
    v.z = mad(f16tof32(c.w), s.xy, v.z);
    v.z = mad(f16tof32(c.w >> 16), s.xxyy, v.z);
    v.z = mad(f16tof32(d.y), s.k, v.z);
    v = exp2(log2(Z(scale, max(0.0, v))) * 0.5);
    return v * v;
}

float3 SkyFlow(float3 p, Bump s, float scale)
{
    float3 g = asfloat(gridBuf.Load3(GRID(1996)));
    float2 uv = mad(g.z, p.xy, g.xy);
    float4 a = skyLowTex.SampleLevel(flatSamp, float3(uv, 0.0), 0.0);
    float4 b = skyLowTex.SampleLevel(flatSamp, float3(uv, 1.0), 0.0);
    float4 c = skyLowTex.SampleLevel(flatSamp, float3(uv, 2.0), 0.0);
    float4 d = skyLowTex.SampleLevel(flatSamp, float3(uv, 3.0), 0.0);
    float4 e = skyLowTex.SampleLevel(flatSamp, float3(uv, 4.0), 0.0);
    float4 f = skyLowTex.SampleLevel(flatSamp, float3(uv, 5.0), 0.0);
    float3 k = skyLowTex.SampleLevel(flatSamp, float3(uv, 6.0), 0.0).xyz;
    float3 v;
    v.x = mad(k.x, s.k, mad(f.x, s.xy, mad(e.x, s.yz, mad(d.w, s.xxyy, mad(d.x, s.xz, mad(c.x, s.z, mad(b.x, s.y, mad(0.886227548, a.x, a.w * s.x))))))));
    v.y = mad(k.y, s.k, mad(f.y, s.xy, mad(e.w, s.xxyy, mad(e.y, s.yz, mad(d.y, s.xz, mad(c.y, s.z, mad(b.w, s.x, mad(b.y, s.y, 0.886227548 * a.y))))))));
    v.z = mad(k.z, s.k, mad(f.w, s.xxyy, mad(f.z, s.xy, mad(e.z, s.yz, mad(d.z, s.xz, mad(c.w, s.x, mad(c.z, s.z, mad(b.z, s.y, 0.886227548 * a.z))))))));
    return max(0.0, scale * v);
}
