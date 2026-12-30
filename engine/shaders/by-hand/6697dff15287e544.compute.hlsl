// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer FogCb : register(b128, space1) { float4 fogCb[4096]; };
cbuffer AirCb : register(b129, space1) { float4 airCb[4096]; };
cbuffer ViewCb : register(b130, space1) { float4 viewCb[4096]; };
cbuffer GridCb : register(b131, space1) { float4 gridCb[4096]; };

ByteAddressBuffer frameBuf : register(t128, space1);
ByteAddressBuffer sceneBuf : register(t129, space1);
ByteAddressBuffer eyeBuf : register(t130, space1);
ByteAddressBuffer lightBuf : register(t131, space1);

ByteAddressBuffer lampBuf : register(t0, space4);
ByteAddressBuffer shadeBuf : register(t1, space4);
ByteAddressBuffer dyeBuf : register(t2, space4);
ByteAddressBuffer wallBuf : register(t3, space4);
Texture3D<float4> detailTex : register(t4, space4);
Buffer<float4> volumeBuf : register(t5, space4);
Texture2D<float4> airTex : register(t6, space4);
Texture3D<uint4> cellTex : register(t7, space4);
Texture3D<float4> warpTex : register(t8, space4);
Texture2D<float4> mistTex : register(t9, space4);
Texture3D<float4> throughTex : register(t10, space4);
Buffer<float4> maskBuf : register(t11, space4);
Texture2D<float4> farTex : register(t12, space4);
Texture2D<float4> exposureTex : register(t13, space4);
Texture2DArray<float4> blueTex : register(t14, space4);
Buffer<float4> tileBuf : register(t15, space4);
Texture2D<float4> surfaceTex : register(t16, space4);
Texture2D<float4> brightTex : register(t17, space4);
Texture2D<float4> denseTex : register(t18, space4);
Texture2D<float4> captureTex : register(t19, space4);

RWTexture3D<float4> sliceOut : register(u0, space4);
RWTexture2D<float4> captureOut : register(u1, space4);
RWTexture2D<float4> lightOut : register(u2, space4);
RWTexture2D<float4> lastOut : register(u3, space4);
RWTexture2D<float4> firstOut : register(u4, space4);
RWTexture2D<float4> motionOut : register(u5, space4);

SamplerState softSamp : register(s0, space0);
SamplerState flatSamp : register(s1, space0);
SamplerState warpSamp : register(s2, space0);
SamplerState borderSamp : register(s3, space0);
SamplerState noiseSamp : register(s4, space0);
SamplerComparisonState shadeSamp : register(s5, space0);

#define FOG(o) (fogCb[(o) >> 4][((o) >> 2) & 3])
#define AIR(o) (airCb[(o) >> 4][((o) >> 2) & 3])
#define GRID(o) (gridCb[(o) >> 4][((o) >> 2) & 3])
#define VIEW(o) (viewCb[(o) >> 4][((o) >> 2) & 3])

uint Nudge(uint i) { return ((ud[2].x >> (i << 1)) & 3) << 2; }

#define FRAME(o) asfloat(frameBuf.Load(Nudge(0) + (o)))
#define SCENE(o) asfloat(sceneBuf.Load(Nudge(1) + (o)))
#define EYE(o) asfloat(eyeBuf.Load3(Nudge(2) + (o)))
#define LAMP(o) (((ud[2].x >> 28) & 12) + (o))
#define SHADE(o) (((ud[2].x >> 26) & 12) + (o))
#define DYE(o) (((ud[2].x >> 24) & 12) + (o))
#define WALL(o) (((ud[2].x >> 22) & 12) + (o))

#define LAST_VIEW 606782
#define FAR 3.40282347e+38
#define BYTE 0.00392156886
#define NEAREST 7.2057594e16

static const uint OFFS[4] = { 0, 2, 1, 3 };
static const uint TENTHS[9] = { 0, 0x3de38e39, 0x3e638e39, 0x3eaaaaab, 0x3ee38e39, 0x3f0e38e4, 0x3f2aaaab, 0x3f471c72, 0x3f638e39 };
static const float3 CORNERS[9] = {
    float3(0, 0, 0), float3(0.5, 0, 0), float3(0, 0.5, 0), float3(0, 0, 0.5), float3(0.5, 0.5, 0),
    float3(0.5, 0, 0.5), float3(0, 0.5, 0.5), float3(0.5, 0.5, 0.5), float3(0, 0, 0)
};

float Half(uint v) { return f16tof32(v & 0xffff); }
float High(uint v) { return f16tof32(v >> 16); }
float Mul(float a, float b) { return mad(a, b, 0.0); }
float3 Mul(float a, float3 b) { return mad(a, b, 0.0); }
float3 Mul(float3 a, float3 b) { return mad(a, b, 0.0); }

float Z(float a, float b)
{
    float p = a * b;
    return select(or(a == 0.0, b == 0.0), 0.0, p);
}

float3 Z(float a, float3 b)
{
    float3 p = a * b;
    return select(or(a == 0.0, b == 0.0), 0.0, p);
}

float3 Z(float3 a, float3 b)
{
    float3 p = a * b;
    return select(or(a == 0.0, b == 0.0), 0.0, p);
}

float Middle(float x, float a, float b) { return min(max(x, min(a, b)), max(a, b)); }
float Max3(float3 v) { return max(max(v.x, v.y), v.z); }

float Dot(float3 a, float3 b) { return mad(a.z, b.z, mad(a.x, b.x, a.y * b.y)); }
float DotX(float3 a, float3 b) { return mad(a.z, b.z, mad(a.y, b.y, a.x * b.x)); }

float3 Side(float3 a, float3 b)
{
    return float3(mad(a.y, b.z, -(a.z * b.y)), mad(a.z, b.x, -(a.x * b.z)), mad(a.x, b.y, -(a.y * b.x)));
}

float Near(float v) { return min(abs(rsqrt(v)), NEAREST); }

float3 Axis(uint a, uint b)
{
    float3 v = float3(Half(a), High(a), Half(b));
    return Near(mad(v.z, v.z, mad(v.x, v.x, mad(v.y, v.y, 0.0)))) * v;
}

struct Reach { float2 a, b; };

static const float2 NONE = float2(FAR, -FAR);

float2 Wider(float2 s, float v) { return float2(min(s.x, v), max(s.y, v)); }

float2 WiderIf(bool on, float2 s, float v) { return select(on, Wider(s, v), s); }

float Off(float along, float part, float3 q, float3 d)
{
    float3 k = float3(mad(along, q.x, -(part * d.x)), mad(along, q.y, -(part * d.y)), mad(along, q.z, -(part * d.z)));
    return mad(k.z, k.z, mad(k.x, k.x, k.y * k.y));
}

Reach ConeReach(uint at, float3 pos, float3 f, float range, uint open, float3 d)
{
    Reach o;
    o.a = NONE;
    o.b = NONE;
    uint2 rim = lampBuf.Load2(LAMP(at + 88));
    float hole = 1.0 / Half(lampBuf.Load(LAMP(at + 68)));
    float slope = High(open) * (1.0 / Half(open));
    float start = min(range, max(High(rim.y), hole * (1.0 / slope)));
    float3 s = f * start;
    float wide = start * slope, long2 = start * start;
    float k = mad(-pos.z, s.z, mad(-pos.x, s.x, -(pos.y * s.y)));
    float along = mad(s.z, d.z, mad(s.x, d.x, s.y * d.y));
    float lean = long2 * (1.0 / mad(wide, wide, long2));
    float side = mad(-pos.z, d.z, mad(-pos.x, d.x, -(pos.y * d.y)));
    float away = DotX(pos, pos);
    float over = 1.0 / (k * k);
    float grow = Z(long2, over);
    float a = mad(lean, grow, -Z(Z(along, over), along));
    float c = mad(Z(grow, away), lean, -1.0);
    float b = mad(Z(grow, side), lean, -Z(Z(k, over), along));
    float root = mad(b, b, -(c * a));
    [branch] if (0.0 < 0.1 + root)
    {
        float3 q = -s - pos;
        float2 cone = NONE;
        float part = mad(q.z, s.z, mad(q.x, s.x, q.y * s.y));
        float rest = wide * along;
        if (Off(along, part, q, d) < rest * rest) cone = Wider(NONE, -part * (1.0 / along));
        root = sqrt(max(0.0, root));
        a = 1.0 / a;
        float t0 = Z(-b - root, a), t1 = Z(root - b, a);
        float h0 = mad(t0, along, k), h1 = mad(t1, along, k);
        cone = WiderIf(and(h0 <= long2, 0.0 <= 0.1 + h0), cone, t0);
        cone = WiderIf(and(h1 <= long2, 0.0 <= 0.1 + h1), cone, t1);
        float2 ball = NONE;
        float left = mad(range, range, mad(side, side, -away));
        if (0.0 < left)
        {
            left = sqrt(left);
            ball = float2(-side - left, left - side);
        }
        float2 cut = NONE, pipe = NONE;
        [branch] if (!(hole >= slope * range))
        {
            float second = max(start, 1.0 / Half(rim.y) + High(rim.y));
            float3 q2 = mad(-second, f, -pos);
            float3 g = f * (second - start);
            float g2 = mad(g.z, g.z, mad(g.x, g.x, g.y * g.y));
            float p1 = mad(q.z, g.z, mad(q.x, g.x, q.y * g.y)), p2 = mad(q2.z, g.z, mad(q2.x, g.x, q2.y * g.y));
            float run = mad(d.z, g.z, mad(d.x, g.x, d.y * g.y));
            rest = wide * run;
            if (Off(run, p1, q, d) < rest * rest) cut = Wider(NONE, -p1 * (1.0 / run));
            rest = hole * run;
            if (Off(run, p2, q2, d) < rest * rest) cut = Wider(cut, -p2 * (1.0 / run));
            float taper = wide - hole;
            float bend = mad(taper, taper, g2);
            float dq = mad(d.z, q.z, mad(d.x, q.x, d.y * q.y)), qq = mad(q.z, q.z, mad(q.x, q.x, q.y * q.y));
            float m2 = mad(g2, g2, -((run * run) * bend));
            float m1 = mad((taper * wide) * g2, run, mad(g2 * g2, dq, -((bend * p1) * run)));
            float m0 = mad(mad(qq, g2, mad(taper + taper, p1, -(g2 * wide)) * wide), g2, -((p1 * p1) * bend));
            float r = mad(m1, m1, -(m0 * m2));
            [branch] if (0.0 < r)
            {
                r = sqrt(r);
                m2 = 1.0 / m2;
                float e0 = Z(-m1 - r, m2), e1 = Z(r - m1, m2);
                h0 = mad(e0, run, p1);
                h1 = mad(e1, run, p1);
                cut = WiderIf(and(0.0 < h0, h0 < g2), cut, e0);
                cut = WiderIf(and(0.0 < h1, h1 < g2), cut, e1);
            }
            g = f * (range - second);
            g2 = mad(g.z, g.z, mad(g.x, g.x, g.y * g.y));
            float gq = mad(g.z, q2.z, mad(g.x, q2.x, g.y * q2.y));
            run = mad(g.z, d.z, mad(g.x, d.x, g.y * d.y));
            dq = mad(q2.z, d.z, mad(q2.x, d.x, q2.y * d.y));
            qq = mad(q2.z, q2.z, mad(q2.x, q2.x, q2.y * q2.y));
            m2 = mad(run, -run, g2);
            m1 = mad(dq, g2, -(gq * run));
            m0 = mad(qq, g2, mad(-gq, gq, -((hole * hole) * g2)));
            r = mad(m1, m1, -(m0 * m2));
            [branch] if (0.0 < r)
            {
                r = sqrt(r);
                float back = 1.0 / m2, turn = 1.0 / run;
                float e0 = Z(-m1 - r, back), e1 = Z(r - m1, back);
                h0 = mad(e0, run, gq);
                h1 = mad(e1, run, gq);
                pipe = WiderIf(and(0.0 < h0, h0 < g2), pipe, e0);
                pipe = WiderIf(and(0.0 < h1, h1 < g2), pipe, e1);
                e0 = Z((0.0 <= h0 ? g2 : 0.0) - gq, turn);
                e1 = Z((0.0 <= h1 ? g2 : 0.0) - gq, turn);
                pipe = WiderIf(abs(mad(e0, m2, m1)) < r, pipe, e0);
                pipe = WiderIf(abs(mad(e1, m2, m1)) < r, pipe, e1);
            }
        }
        float2 rest2 = NONE;
        if (0.001 > abs(max(cone.x, cut.x) - min(cone.y, cut.y))) cone = float2(min(cone.x, cut.x), max(cone.y, cut.y));
        else rest2 = cut;
        if (0.001 > abs(max(cone.x, pipe.x) - min(cone.y, pipe.y))) cone = float2(min(cone.x, pipe.x), max(cone.y, pipe.y));
        else rest2 = float2(min(rest2.x, pipe.x), max(rest2.y, pipe.y));
        o.a = float2(max(cone.x, ball.x), min(cone.y, ball.y));
        o.b = float2(max(rest2.x, ball.x), min(rest2.y, ball.y));
    }
    return o;
}

float2 TubeReach(float3 pos, float3 f, float len, float range, float3 d)
{
    float2 o = NONE;
    float middle = len * 0.5;
    float3 rod = f * len;
    float3 a = mad(f, middle, -pos), b = -pos - f * middle;
    float len2 = len * len, r2 = range * range;
    float run = Dot(rod, d), k = Dot(rod, a);
    float m2 = mad(len, len, -(run * run));
    float m1 = mad(Dot(a, d), len2, -(k * run));
    float m0 = mad(Dot(a, a), len2, mad(-k, k, -(r2 * len2)));
    float r = mad(m1, m1, -(m0 * m2));
    [branch] if (0.0 <= r)
    {
        r = sqrt(r);
        m2 = 1.0 / m2;
        float t0 = Z(-m1 - r, m2), t1 = Z(r - m1, m2);
        float h0 = mad(t0, run, k), h1 = mad(t1, run, k);
        float3 e0 = select(0.0 >= h0, a, b), e1 = select(0.0 >= h1, a, b);
        float s0 = Dot(e0, d), s1 = Dot(e1, d);
        float c0 = mad(s0, s0, -(Dot(e0, e0) - r2)), c1 = mad(s1, s1, -(Dot(e1, e1) - r2));
        if (and(0.0 < h0, h0 < len2)) o = t0.xx;
        if (and(0.0 < h1, h1 < len2)) o = Wider(o, t1);
        if (0.0 < c0) o = Wider(o, -s0 - sqrt(c0));
        if (0.0 < c1) o = Wider(o, sqrt(c1) - s1);
    }
    return o;
}

float2 Within(float2 o, float3 p, float3 n, float3 d)
{
    float den = Dot(d, n), t = Dot(p, n) * (1.0 / den);
    bool ahead = 0.0 <= den, none = den == 0.0;
    return float2(max(o.x, select(none, FAR, select(ahead, t, -10000.0))), min(o.y, select(none, -FAR, select(ahead, 10000.0, t))));
}

float3 Leant(float3 f, float3 across, float3 axis, float angle)
{
    float turns = mad(angle, 0.159154937, -trunc(angle * 0.159154937));
    turns = (turns - round(turns)) * 6.28318548;
    float c = cos(turns);
    return mad(axis, 1.0 - c, mad(sin(turns), across, -(f * c)));
}

float2 PaneReach(uint at, float3 pos, float3 f, uint2 up, float2 size, float range, float3 d)
{
    float2 o = NONE;
    float side = Dot(pos, d);
    float left = mad(range, range, mad(side, side, -Dot(pos, pos)));
    [branch] if (0.0 <= left)
    {
        left = sqrt(left);
        float2 ball = float2(side - left, left + side);
        float h0 = Dot(f, mad(ball.x, d, -pos)), h1 = Dot(f, mad(ball.y, d, -pos));
        [branch] if (or(0.0 < h0, 0.0 < h1))
        {
            uint word = lampBuf.Load(LAMP(at + 68));
            float wide = Half(word), high = High(word);
            float t = Z(Dot(f, pos), 1.0 / Dot(f, d));
            o.x = 0.0 > h0 ? max(ball.x, t) : ball.x;
            o.y = 0.0 > h1 ? min(ball.y, t) : ball.y;
            [branch] if (!and(3.14159274 <= wide, 3.14159274 <= high))
            {
                float3 u = Axis(up.x, up.y);
                float3 w = Side(f, u), v = Side(f, w);
                float3 aw = -Dot(f, w) * w, au = -Dot(f, u) * u;
                o = Within(o, mad(u, size.x, pos), Leant(f, v, aw, wide), d);
                o = Within(o, mad(-u, size.x, pos), Leant(f, v, aw, -wide), d);
                o = Within(o, mad(-w, size.y, pos), Leant(f, w, au, high), d);
                o = Within(o, mad(w, size.y, pos), Leant(f, w, au, -high), d);
            }
        }
    }
    return o;
}

float2 BallReach(float3 pos, float range, float3 d)
{
    float side = Dot(pos, d);
    float left = mad(range, range, mad(side, side, -Dot(pos, pos)));
    float root = sqrt(left);
    return 0.0 > left ? NONE : float2(side - root, root + side);
}

struct Lamp
{
    uint at, kind, number;
    uint4 r1, r2;
    float3 pos, f;
    float4 dye;
    float2 size;
    float range, body, flare, fall, haze;
};

struct Eye
{
    float3 ray, d;
    float2 uv;
    uint2 cell, low;
    float most, jitter, inverse, captured, murk, bright, exposure;
    bool wants, corner;
};

struct Sum
{
    float3 light, held;
    float2 shift;
    float depth, weight;
    float first, last;
};

void Lit(inout float2 sum, float fall, float body, float soft, float d2)
{
    float q = d2 * fall;
    float fade = saturate(mad(-q, q, 1.0));
    sum.x = mad(body, 1.0 / (soft + d2), sum.x);
    sum.y = mad(fade * fade, saturate(10000.0 * d2), sum.y);
}

float Apart(float3 v) { return mad(v.z, v.z, mad(v.x, v.x, v.y * v.y)); }

float Smooth(float v) { return (v * v) * mad(-2.0, v, 3.0); }

float Estimate(Lamp l, float3 d, float open, float near, float far, float deep, float deepSpan, float most, float3 through,
    float thick, float bright, float3 sum)
{
    float span = far - near;
    float power = (l.dye.w * thick) * mad(0.0721, l.dye.z, mad(0.2125, l.dye.x, 0.7154 * l.dye.y));
    power = power * Half((l.r1.x >> 17) & 0x7fe0);
    float steps = max(4.0, min(ceil(100.0 * deepSpan), mad(sqrt(saturate(0.2 * deep)), -20.0, 32.0)));
    float quality = float((lampBuf.Load(LAMP(l.at + 72)) >> 10) & 63);
    float3 enter = near * d;
    float2 lit = 0.0;
    [branch] if (l.kind == 2)
    {
        float middle = l.size.y * 0.5;
        float3 a = mad(middle, -l.f, l.pos), rod = l.f * l.size.y;
        float over = 1.0 / Dot(rod, rod);
        [loop] for (uint i = 0; i < 10; i++)
        {
            float3 p = mad(mad(0.111111112 * span, float(i), near), d, -a);
            float3 c = mad(saturate(Dot(p, rod) * over), rod, a) - l.pos;
            Lit(lit, l.fall, l.body, 0.0, Dot(c, c));
        }
        power = ((0.0100000007 * l.flare) * power) * lit.x * lit.y;
    }
    else if (l.kind == 3)
    {
        float3 way = span * d;
        float t = saturate(Dot(l.pos - enter, way) * (1.0 / Dot(way, way)));
        float3 c = mad(t, way, enter) - l.pos;
        float d2 = Dot(c, c);
        float q = d2 * l.fall;
        float fade = saturate(mad(-q, q, 1.0));
        power = Z(fade * fade, Z(1.0 / d2, power)) * saturate(10000.0 * d2);
    }
    else
    {
        bool cone = l.kind == 1;
        float soft = cone ? l.body : 0.0;
        [loop] for (uint i = 0; i < 10; i++)
        {
            float t = i == 9 ? span + near : mad(asfloat(TENTHS[i]), span, near);
            float3 p = mad(t, d, -l.pos);
            Lit(lit, l.fall, l.body, soft, Dot(p, p));
        }
        power = Z(Z((0.0100000007 * l.flare) * power, lit.x), lit.y);
        [branch] if (cone)
        {
            float3 a = open * d - l.pos, b = far * d - l.pos;
            float la = sqrt(Apart(a)), lb = sqrt(Apart(b));
            float3 middle = mad((far - open) * d, la * (1.0 / (lb + la)), a);
            float c = saturate(Dot(l.f, middle * Near(Apart(middle))));
            c = saturate(mad(Half(l.r1.w), c, High(l.r1.w)));
            float c2 = c * c;
            c = mad(c2 * c2, mad(-2.0, c2, 3.0), mad(c, -c, c)) * c;
            c = c * c;
            power = power * max(0.001, c * c);
        }
    }
    float3 a = l.pos - enter, b = l.pos - far * d;
    float facing = max(abs(Dot(a * Near(Apart(a)), d)), abs(Dot(b * Near(Apart(b)), d)));
    float lost = 1.0 - exp2((-1.44269502 * thick) * max(0.0, most - deep));
    power = (power * l.haze) * (0.0286478847 * (1.0 / exp2(1.5 * log2(mad(facing, -1.60000002, 1.63999999)))));
    power = (lost * power) * (1.0 / max(9.99999997e-07, thick));
    float share = saturate(Max3(power * through) * (1.0 / (Max3(sum) + max(9.99999975e-05, bright))));
    return max(2.0, round(((0.0317460336 * steps) * quality) * sqrt(sqrt(Smooth(share)))));
}

float Bent(float v, float by)
{
    v = saturate(v);
    return saturate(1.0 > v ? v * (1.0 / mad(by, 1.0 - v, v)) : 1.0);
}

struct Volume
{
    float4 centre, look, detail, alongX, alongY, alongZ, taper;
    uint band, dimmer;
    float3 glow, fog;
};

float4 Row(uint o) { return gridCb[min(o >> 4, 4095)]; }

Volume ReadVolume(uint n)
{
    uint row = n * 144 + 32;
    Volume v;
    v.centre = Row(row);
    v.look = Row(row + 16);
    v.detail = Row(row + 32);
    v.band = asuint(Row(row + 48).w);
    v.dimmer = asuint(Row(row + 64).w) & 255;
    v.alongX = Row(row + 80);
    v.alongY = Row(row + 96);
    v.alongZ = Row(row + 112);
    v.taper = Row(row + 128);
    v.glow = volumeBuf.Load(n * 2).xyz;
    v.fog = volumeBuf.Load(n * 2 + 1).xyz;
    return v;
}

struct Murk
{
    float3 air, mist, ext;
    float total, lean, swirl, warm;
    float2 band;
};

float Shaped(float power, float e) { return saturate(exp2(Mul(power, log2(e)))); }

void Thicken(inout Murk m, uint n, float3 p)
{
    Volume v = ReadVolume(n);
    uint kind = asuint(v.look.w);
    float3 d = p - v.centre.xyz;
    float c = v.taper.z != 0.0 ? v.taper.z : 0.0001;
    float az = mad(v.alongZ.z, d.z, mad(v.alongY.z, d.y, v.alongX.z * d.x));
    float ay = mad(v.alongZ.y, d.z, mad(v.alongY.y, d.y, v.alongX.y * d.x));
    float ax = mad(v.alongZ.x, d.z, mad(v.alongY.x, d.y, v.alongX.x * d.x));
    float b = mad(-v.taper.z, ay, mad(v.taper.y, az, 1.0));
    float y = (sqrt(mad(4.0 * ay, c, b * b)) - b) * (1.0 / (c + c));
    float z = Z(az, 1.0 / mad(y, v.taper.z, 1.0));
    float x = Z(ax, 1.0 / mad(v.taper.x, z, mad(y, v.taper.w, 1.0)));
    float3 e = float3(abs(x), abs(y), abs(z));
    if (((kind >> 2) & 1) != 1) e = sqrt(mad(x, x, mad(z, z, y * y)));
    e = saturate(mad(float3(v.alongX.w, v.alongY.w, v.alongZ.w), -e, float3(v.alongX.w, v.alongY.w, v.alongZ.w)));
    uint powers = asuint(v.centre.w);
    float amount = Z(Z(0.00392156886 * Shaped(High(powers), e.x), Shaped(Half(powers), e.y)), Shaped(High(kind), e.z));
    amount = amount * float(v.dimmer);
    if (amount == 0.0) return;
    uint bend = asuint(v.look.y);
    float low = Half(bend), high = High(bend), body = amount;
    [branch] if (!or(10000.0 <= high, low == 0.0))
    {
        uint4 g = asuint(v.detail);
        float3 q = float3(mad(High(g.x), x, Half(g.x)), mad(High(g.w), y, High(g.y)), mad(Half(g.w), z, Half(g.y)));
        float s = saturate(mad(detailTex.SampleLevel(noiseSamp, q, 0.0).x, high, low));
        float inv = 1.0 / s;
        if (isinf(inv)) inv = abs(inv);
        body = saturate(Z(inv, (-1.0 + amount) + s));
    }
    float3 glow = body * v.glow, fog = body * v.fog;
    float top = Max3(glow);
    uint mixA = asuint(v.look.z), mixC = asuint(v.detail.z);
    float hue = 0.0322580636 * float((kind >> 3) & 31), hueMix = 0.0322580636 * float((kind >> 8) & 31);
    float lean = Mul(top, High(mixA)), swirl = Mul(top, Half(mixC));
    float2 band = float2(Mul(top, High(v.band)), Mul(top, Half(v.band)));
    if ((kind & 3) != 0)
    {
        glow = (glow - m.mist) * amount;
        fog = (fog - m.ext) * amount;
        lean = (lean - m.lean) * amount;
        band = (band - m.band) * amount;
        swirl = (swirl - m.swirl) * amount;
        top = (top - m.total) * amount;
        m.air = (1.0 - amount) * m.air;
    }
    m.mist = m.mist + glow;
    m.ext = m.ext + fog;
    m.lean = m.lean + lean;
    m.band = m.band + band;
    m.swirl = m.swirl + swirl;
    m.total = top + m.total;
    m.warm = mad(mad(hueMix, m.warm - hue, hue - m.warm), amount, m.warm);
}

Murk Around(Eye o, float from, float at, float3 p, float3 q)
{
    Murk m;
    float ceiling = FOG(0x918);
    float3 w = float3(q.x - FRAME(0x258), q.y - FRAME(0x25c), ceiling + q.z);
    float r = sqrt(Dot(w, w));
    float f = saturate(AIR(0xe0) * from);
    float bend = AIR(0xb8), g = AIR(0xbc) * (bend - f);
    if (bend > f) f = (bend * f) * (1.0 / (g + f));
    else f = mad((-1.0 + f) * (1.0 - bend), 1.0 / ((1.00000095 - f) - g), 1.0);
    f = saturate(f);
    float high = exp2(0.5 * log2(saturate(0.00025 * (r - ceiling))));
    float3 glow = airTex.SampleLevel(flatSamp, float2(high, 0.375), 0.0).xyz;
    float3 fog = airTex.SampleLevel(flatSamp, float2(high, 0.625), 0.0).xyz;
    float thick = mad(AIR(0xc4) - AIR(0xc0), saturate(mad(r, AIR(0xe4), AIR(0xe8))), AIR(0xc0)) * mad(-1.0 + AIR(0xb4), f, 1.0);
    m.air = glow * thick;
    m.ext = fog * thick;
    m.mist = 0.0;
    m.band = 0.0;
    float top = Max3(m.air), mist = 0.0;
    m.lean = FOG(0x480) * top;
    [branch] if (SCENE(0x6dc) > q.z)
    {
        float2 bent = 0.0;
        float sway = FOG(0x7bc) * saturate(mad(at, FOG(0xa40), FOG(0xa44)));
        [branch] if (0.0 < sway)
        {
            float k = FOG(0xa58);
            bent = warpTex.SampleLevel(warpSamp, float3(mad(k, q.x, FOG(0x7f0)), mad(k, q.y, FOG(0x7f4)), mad(k, q.z, FOG(0x7f8))), 0.0).xy;
            bent = (-0.5 + bent) * sway;
        }
        float2 uv = float2(mad(FOG(0x210), bent.x + q.x, FOG(0x220)), mad(-FOG(0x214), bent.y + q.y, 1.0 - FOG(0x224)));
        float2 bank = mistTex.SampleLevel(borderSamp, uv, 0.0).xz;
        float amount = saturate(((-q.z - bent.x) + bank.x) * (1.0 / (1.0e-7 + FOG(0xa7c)))) * bank.y;
        if (0.0 < amount)
        {
            m.mist = amount * fogCb[0x33].xyz;
            m.ext = mad(fogCb[0x39].xyz, amount, m.ext);
            mist = Max3(m.mist);
            m.band = float2(FOG(0x2d0), FOG(0x2d4)) * mist;
        }
    }
    m.total = mist + top;
    m.lean = mad(FOG(0x484), mist, m.lean);
    m.swirl = FOG(0x20c) * mist;
    m.warm = 0.0;
    float layer = saturate((at - GRID(0x10)) * o.inverse);
    [branch] if (1.00000012 > layer)
    {
        uint base = uint(32.0 * layer) * 6;
        uint words = WaveActiveBitOr(cellTex.Load(int4(o.cell, base + 5, 0)).x);
        [branch] if (words != 0)
        {
            uint last = firstbithigh(words);
            [loop] for (uint word = firstbitlow(words); word <= last; word++)
            {
                uint bits = WaveActiveBitOr(cellTex.Load(int4(o.cell, base + word, 0)).x);
                [loop] while (bits != 0)
                {
                    uint bit = firstbitlow(bits);
                    bits ^= 1u << bit;
                    Thicken(m, word * 32 + bit, p);
                }
            }
        }
    }
    if (0.0 < m.total)
    {
        float inv = 1.0 / m.total;
        m.lean = inv * m.lean;
        m.swirl = inv * m.swirl;
        m.band = inv * m.band;
    }
    float near = saturate(mad(from, FOG(0x1f0), FOG(0x1f4)));
    [branch] if (and(1.0 > near, and(m.band.x != 0.0, m.band.y != 0.0)))
    {
        float mixK = FOG(0x1fc);
        float3 s = float3(FOG(0x1e8), FOG(0x1e8), FOG(0x1ec)) * q, wind = fogCb[0x20].xyz * m.swirl;
        uint k = min(asuint(FOG(0x1f8)), 7);
        float3 a = mad(CORNERS[k], m.swirl, mad(s, 4.0, -(mixK * wind)));
        float3 b = mad(CORNERS[k + 1], m.swirl, mad(s, 4.0, -((mixK + -1.0) * wind)));
        float da = detailTex.SampleLevel(noiseSamp, a, 0.0).x, db = detailTex.SampleLevel(noiseSamp, b, 0.0).x;
        float x = saturate(mad(mixK, db - da, da - m.band.x) * (1.0 / m.band.y));
        float x2 = x * x, c = mad(-2.0, x, 3.0);
        c = mad(mad(-x2, c, 1.0), near, x2 * c);
        m.mist = c * m.mist;
        m.ext = c * m.ext;
    }
    return m;
}

struct Glow
{
    float3 colour;
    float power, cosine, fold;
};

float Shade(uint slot, float3 p, float weight)
{
    uint at = slot * 136;
    uint2 head = shadeBuf.Load2(SHADE(at));
    float4 r0 = asfloat(shadeBuf.Load4(SHADE(at + 16)));
    float4 r1 = asfloat(shadeBuf.Load4(SHADE(at + 32)));
    float4 r2 = asfloat(shadeBuf.Load4(SHADE(at + 48)));
    float3 far = asfloat(shadeBuf.Load3(SHADE(at + 92)));
    float3 q = float3(FRAME(0xdc), FRAME(0xe0), FRAME(0xe4)) + (r2.yzw + p);
    float3 v;
    v.x = mad(r0.z, q.z, mad(r0.x, q.x, r0.y * q.y));
    v.y = mad(r1.y, q.z, mad(r0.w, q.x, r1.x * q.y));
    v.z = mad(r2.x, q.z, mad(r1.z, q.x, r1.w * q.y));
    uint map = min(head.y & 0x7ffffff, LAST_VIEW);
    float lit;
    [branch] if ((head.x & 3) == 3)
    {
        float k = 1.0 / v.z;
        Texture2D<float4> tex = ResourceDescriptorHeap[map];
        lit = tex.SampleCmpLevelZero(shadeSamp, float2(mad(v.x * k, -0.5, 0.5), mad(v.y * k, 0.5, 0.5)), mad(far.x, sqrt(Dot(q, q)), -far.z));
    }
    else
    {
        float n = mad(v.z, v.z, mad(v.y, v.y, v.x * v.x));
        float3 w = -v * Near(n);
        float3 a = abs(w);
        bool z = and(a.z >= a.x, a.z >= a.y);
        bool y = and(!z, a.y >= a.x);
        float m = select(z, w.z, select(y, w.y, w.x));
        float s = select(z, select(w.z < 0.0, -w.x, w.x), select(y, w.x, select(w.x < 0.0, w.z, -w.z)));
        float t = select(y, select(w.y < 0.0, -w.z, w.z), -w.y);
        uint face = select(z, 4u, select(y, 2u, 0u)) + select(m < 0.0, 1u, 0u);
        float k = 1.0 / abs(m * 2.0);
        Texture2DArray<float4> tex = ResourceDescriptorHeap[map];
        float depth = mad(far.x, sqrt(n), -far.z);
        float3 at = float3(mad(k, s, 0.5), mad(k, t, 0.5), float(face >> ((head.x >> 6) & 1)));
        lit = tex.SampleCmpLevelZero(shadeSamp, at, depth);
    }
    return mad(BYTE * (-1.0 + lit), weight, 1.0);
}

float3 CubeWay(float3 v)
{
    float3 a = abs(v);
    bool z = and(a.z >= a.x, a.z >= a.y);
    bool y = and(!z, a.y >= a.x);
    float k = 1.0 / abs(select(z, v.z, select(y, v.y, v.x)) * 2.0);
    float3 w = mad((v * k) + 1.5, 2.0, -3.0);
    float3 side = select(v < 0.0, -1.0, 1.0);
    return select(bool3(!or(z, y), y, z), side, w);
}

float3 Way(float3 v) { return Near(Dot(v, v)) * v; }

float3 Edge(float3 a, float3 b)
{
    float3 k = float3(mad(a.z, b.y, -(a.y * b.z)), mad(a.x, b.z, -(a.z * b.x)), mad(a.y, b.x, -(a.x * b.y)));
    return Near(Dot(k, k)) * k;
}

float Turn(float3 a, float3 b)
{
    float x = Dot(a, b), m = abs(x);
    float k = mad(mad(mad(mad(mad(-0.00436013239, m, 0.0194674674), m, -0.0451302677), m, 0.087973088), m, -0.214532927), m, 1.57079637);
    float r = sqrt(1.0 - m);
    return x < 0.0 ? k * r : mad(-k, r, 3.14159274);
}

float Cone(float v)
{
    float v2 = v * v;
    return mad(v2 * v2, mad(-v, v, mad(-v, v, 3.0)), mad(v, -v, v));
}

float3 Shone(uint map, float3 u, float3 r, float3 f, float3 a, float3 b, float2 scale, uint2 lens, float jitter)
{
    float ua = Dot(u, a), ra = Dot(r, a), fa = Dot(f, a);
    float du = ua - Dot(u, b), dr = Dot(r, b) - ra, df = Dot(f, b) - fa;
    Texture2D<float4> tex = ResourceDescriptorHeap[map];
    float3 sum = 0.0;
    [unroll] for (uint i = 0; i < 4; i++)
    {
        float k = 0.25 * (i == 0 ? jitter : float(i) + jitter);
        float3 w = float3(mad(k, dr, ra), mad(k, du, -ua), mad(k, df, fa));
        w = Near(mad(w.z, w.z, mad(w.x, w.x, w.y * w.y))) * w;
        float inv = 1.0 / Mul(w.z, High(lens.y));
        float2 uv = float2(Mul(w.x, Half(lens.y)) * inv, Mul(w.y, Half(lens.y)) * inv);
        float3 c = tex.SampleLevel(borderSamp, mad(scale, uv, 0.5), 0.0).xyz;
        sum = i == 0 ? c : c + sum;
    }
    return 0.25 * sum;
}

Glow Shine(Lamp l, Eye o, float3 p, float3 a, float3 b, float warm)
{
    Glow g;
    g.colour = 0.0;
    g.power = 0.0;
    g.cosine = 0.0;
    g.fold = 0.0;
    float3 u = Axis(l.r2.x, l.r2.y);
    float3 r = Side(l.f, u);
    float3 to = l.pos - p;
    float d2 = Dot(to, to);
    float3 way = Near(d2) * to;
    if ((l.r1.z & 1u << 17) != 0) return g;
    float gate = (l.r1.z & 1u << 20) != 0 ? warm : 1.0;
    if ((l.r1.z & 1u << 21) != 0) gate = gate * (1.0 - warm);
    [branch] if ((l.r1.z & 1u << 24) != 0)
    {
        uint count = lampBuf.Load(LAMP(l.at + 60)) >> 24;
        float cut = 1.0;
        [loop] for (uint i = 0; i < count; i++)
        {
            float4 plane = asfloat(lampBuf.Load4(LAMP(l.at + 160 + 32 * i)));
            float s = saturate(mad(-to.z, plane.z, mad(-to.x, plane.x, -to.y * plane.y)) + plane.w);
            cut = (s * s) * cut;
        }
        gate = ((l.r1.z & 1u << 27) != 0 ? 1.0 - cut : cut) * gate;
    }
    gate = Mul(Half((l.r1.x >> 17) & 0x7fe0), gate);
    if (gate == 0.0) return g;
    uint slot = (l.r1.x >> 9) & 511;
    uint2 r6 = lampBuf.Load2(LAMP(l.at + 96));
    float weight = float(r6.x >> 24), lit = 1.0;
    [branch] if (slot != 511) lit = Shade(slot, p, weight);
    gate = mad(BYTE * (-1.0 + lit), weight, 1.0) * gate;
    if (gate == 0.0) return g;

    uint4 r3 = lampBuf.Load4(LAMP(l.at + 48)), r4 = lampBuf.Load4(LAMP(l.at + 64));
    uint4 r5 = lampBuf.Load4(LAMP(l.at + 80)), r7 = lampBuf.Load4(LAMP(l.at + 112));
    uint first = r3.x & 0xffffff, second = r4.w & 0xffffff;
    float bulk = l.body, along = Dot(to, l.f), slope = Half(r3.w), base = asfloat(r3.z), power = asfloat(r5.z);
    float2 uv = 0.0, uv2 = 0.0;
    float3 cube = 0.0, paint = 1.0, stain = 1.0;
    float lod = float((l.r1.x >> 18) & 15), range = d2;
    [branch] if (l.kind == 1)
    {
        float hub = float(r4.x >> 24);
        float wall = asfloat(wallBuf.Load(WALL(l.number << 3)));
        float3 off = mad(l.f, along, -to);
        float side = sqrt(Dot(off, off));
        float open = saturate(Mul(max(0.0, mad(-along, 1.0, -High(r5.w))), Half(r5.w)));
        float wide = saturate(mad(Mul(open * open, mad(Half(r4.y), 1.0, -High(r4.y))), mad(open, -2.0, 3.0), High(r4.y)) * side);
        float q = Mul(High(r7.w), d2);
        q = saturate(mad(-q, q, 1.0));
        float c = saturate(mad(saturate(mad(-l.f.z, way.z, mad(l.f.x, -way.x, -(l.f.y * way.y)))), Half(l.r1.w), High(l.r1.w)));
        float3 e = mad(BYTE * hub, l.f, to);
        float e2 = Dot(e, e);
        float slide = mad(-BYTE, hub, -along);
        float x = (power * gate) * (wall >= -along ? 1.0 : 0.0);
        x = (((q * q) * x) * saturate(mad(d2, slope, base)) * c) * Cone(c);
        x = x * mad(-(wide * wide), mad(wide, -2.0, 3.0), 1.0);
        g.power = x * (bulk * (1.0 / (e2 + bulk)));
        way = Near(e2) * e;
        [branch] if (first != 0)
        {
            float2 half2 = float2(Mul(Half(r7.x), 0.5), Mul(High(r7.x), 0.5));
            paint = Shone(min(first, LAST_VIEW), u, r, l.f, l.pos - a, l.pos - b, half2, l.r2.yz, o.jitter);
        }
        if (second != 0)
        {
            float k = 1.0 / (1.0 + slide);
            float2 s = float2(mad(-e.z, r.z, mad(-e.x, r.x, -(e.y * r.y))), mad(-e.z, u.z, mad(-e.x, u.x, -(u.y * e.y))));
            uv2 = float2(mad(Mul(s.x, Half(r7.y)), k, Half(r7.z)), mad(-Mul(s.y, High(r7.y)), k, High(r7.z)));
            lod = lod * saturate(Mul(Half(r5.x), slide));
        }
    }
    else if (l.kind == 3)
    {
        [branch] if (along < 0.0)
        {
            float2 size = l.size;
            float s = mad(-to.z, u.z, mad(-to.x, u.x, -(u.y * to.y))), t = mad(-to.z, r.z, mad(-to.x, r.x, -(to.y * r.y)));
            float3 side = mad(r, size.y, 0.0);
            float3 m = mad(u, size.x, -side);
            float3 c1 = Way(mad(-r, size.y, mad(size.x, -u, to))), c2 = Way(mad(r, size.y, mad(u, size.x, to)));
            float3 c3 = Way(m + to), c4 = Way(to - m);
            float3 k1 = Edge(c3, c1), k2 = Edge(c2, c3), k3 = Edge(c4, c2), k4 = Edge(c1, c4);
            float solid = max(0.0, (((-6.28318548 + Turn(k1, k2)) + Turn(k2, k3)) + Turn(k3, k4)) + Turn(k4, k1));
            bool su = 0.0 <= s, sr = 0.0 <= t;
            float across = Dot(Way(mad(-(su ? size.x : -size.x), u, mad(-t, r, -to))), u);
            float down = Dot(Way(mad(-(sr ? size.y : -size.y), r, mad(-s, u, -to))), r);
            across = saturate(mad(su ? -across : across, Half(l.r1.w), High(l.r1.w)));
            down = saturate(mad(sr ? -down : down, Half(l.r2.z), High(l.r2.z)));
            float q = Mul(High(r7.w), d2);
            float f = (saturate(mad(-q, q, 1.0)) * across) * down;
            float x = ((power * gate) * saturate(mad(d2, slope, base))) * mad(-2.0, across, 3.0);
            g.power = ((x * mad(down, -2.0, 3.0)) * (f * f)) * solid;
            float k = 1.0 / (1.0 - along);
            uv = float2(mad(Mul(Mul(t, High(r5.x)), Half(r7.x)), k * 0.5, 0.5), mad(-Mul(Mul(s, Half(r5.x)), High(r7.x)), k * 0.5, 0.5));
            uv2 = float2(mad(Mul(t, Half(r7.y)), k, Half(r7.z)), mad(-Mul(s, High(r7.y)), k, High(r7.z)));
            lod = lod * saturate((-0.5 * along) * mad(High(r5.x), 1.0, Half(r5.x)));
        }
    }
    else
    {
        float q = Mul(High(r7.w), d2);
        float3 e = way;
        [branch] if (l.kind == 2)
        {
            float3 rod = mad(l.size.y, l.f, 0.0);
            float3 from = mad(l.f, -(0.5 * l.size.y), l.pos);
            float t = saturate(Dot(p - from, rod) * (1.0 / Dot(rod, rod)));
            float3 c = mad(t, rod, from);
            e = c - p;
            range = Dot(e, e);
            way = Near(range) * e;
            q = Mul(High(r7.w), range);
            float fade = saturate(mad(-q, q, 1.0));
            g.power = (((fade * fade) * (power * gate)) * saturate(mad(slope, range, base))) * (bulk * (1.0 / range));
            e = mad(l.pos - c, BYTE * float(r3.x >> 24), e);
        }
        else
        {
            float fade = saturate(mad(-q, q, 1.0));
            g.power = (((fade * fade) * (power * (gate * bulk))) * saturate(mad(range, slope, base))) * (1.0 / range);
        }
        cube = float3(Dot(r, e), -Dot(u, e), Dot(l.f, e));
        lod = 40.0 * l.size.x;
    }
    bool flat = (l.kind & 1) != 0;
    [branch] if ((first | second) != 0)
    {
        if (!flat) cube = CubeWay(cube);
        [branch] if (and(first != 0, l.kind != 1))
        {
            uint map = min(first, LAST_VIEW);
            [branch] if (flat)
            {
                Texture2D<float4> tex = ResourceDescriptorHeap[map];
                paint = tex.SampleLevel(flatSamp, uv, 0.0).xyz;
            }
            else
            {
                TextureCube<float4> tex = ResourceDescriptorHeap[map];
                paint = tex.SampleLevel(flatSamp, cube, 0.0).xyz;
            }
        }
        [branch] if (second != 0)
        {
            uint map = min(second, LAST_VIEW);
            [branch] if (flat)
            {
                Texture2D<float4> tex = ResourceDescriptorHeap[map];
                stain = tex.SampleLevel(softSamp, uv2, lod).xyz;
            }
            else
            {
                TextureCube<float4> tex = ResourceDescriptorHeap[map];
                stain = tex.SampleLevel(noiseSamp, cube, lod).xyz;
            }
            stain = mad(BYTE * float((r5.y >> 9) & 255), -1.0 + stain, 1.0);
        }
    }
    float3 dye = l.dye.xyz * l.dye.w;
    if (first != 0)
    {
        uint key = r4.x & 0xffffff;
        if (key != 0) paint = saturate(mad(BYTE, float3(key & 255, (key >> 8) & 255, key >> 16), 1.0 - paint.y)) * paint.x;
        paint = mad(saturate(mad(Half(r3.y), range, asfloat(r6.y))), 1.0 - paint, paint);
        dye = paint * dye;
    }
    g.colour = second != 0 ? dye * stain : dye;
    g.fold = 0.00787401572 * float(r3.y >> 25);
    g.cosine = Dot(o.d, way);
    return g;
}

void March(Lamp l, Eye o, float2 reach, inout Sum sum)
{
    float near = max(0.0, reach.x), far = reach.y;
    if (!(far > near)) return;
    float slope = mad(-VIEW(0xa8), o.d.z, mad(-VIEW(0xa0), o.d.x, -(VIEW(0xa4) * o.d.y)));
    float deep = slope * near, span = slope * (far - near), most = min(slope * far, o.most);
    float level = FRAME(0x250) * log2(mad(saturate(deep * (1.0 / FRAME(0x240))), FRAME(0x254), 1.0));
    float3 through = throughTex.SampleLevel(softSamp, float3(o.uv, level), 0.0).xyz;
    uint asked = asuint(FOG(0x938)) & 255;
    float steps;
    [branch] if (asked != 0) steps = float(asked);
    else steps = Estimate(l, o.d, reach.x, near, far, deep, span, most, through, o.murk, o.bright, sum.light);
    float bias = 0.0;
    if (l.kind == 1)
    {
        float3 a = reach.x * o.d - l.pos, b = far * o.d - l.pos;
        float la = sqrt(Apart(a)), k = 1.0 / (sqrt(Apart(b)) + la);
        bias = mad(saturate(mad(la, k, la * k)), -0.800000012, 0.800000012);
    }
    if (!and(0.0 < steps, deep < most)) return;
    float root = sqrt(abs(bias)), by = 1.0 - root;
    if (0.0 < bias) by = 1.0 / by;
    float inv = 1.0 / steps, start = deep;
    float4 row0 = asfloat(lampBuf.Load4(LAMP(l.at + 400))), row1 = asfloat(lampBuf.Load4(LAMP(l.at + 416)));
    float4 row2 = asfloat(lampBuf.Load4(LAMP(l.at + 432)));
    float3 lit = 0.0, middle = 0.0, before = 0.0;
    float weight = 0.0, count = 0.0;
    bool caught = false;
    [loop] for (int i = 0;; )
    {
        float step = min((Bent((1.0 + float(i)) * inv, by) - Bent(float(i) * inv, by)) * span, most - start);
        float at = mad(step, o.jitter, start), end = step + start;
        float3 p = at * o.ray, a = start * o.ray, b = end * o.ray;
        float3 q = mad(at, o.ray, float3(-VIEW(0xc0), -VIEW(0xc4), -VIEW(0xc8)));
        Murk m = Around(o, start, at, p, q);
        Glow g = Shine(l, o, p, a, b, m.warm);
        float3 light = 0.0;
        [branch] if (0.0 < g.power)
        {
            float lean = mad(-g.fold, m.lean, m.lean);
            float bow = mad(-2.0 * g.cosine, lean, mad(lean, lean, 1.0));
            float phase = 0.0795774683 * (mad(-lean, lean, 1.0) * (1.0 / exp2(1.5 * log2(bow))));
            light = (g.colour * g.power) * phase;
        }
        float3 back = 1.0 / max(9.99999997e-07, m.ext);
        light = light * (m.air + m.mist);
        if (and(start < o.captured, o.captured < end))
        {
            float3 part = 1.0 - exp2((-1.44269502 * (o.captured - start)) * m.ext);
            sum.held = mad((part * light) * back, through, lit + sum.held);
            caught = true;
        }
        float3 kept = exp2((-1.44269502 * step) * m.ext);
        light = ((1.0 - kept) * light) * back;
        float3 seen = light * through;
        lit = mad(light, through, lit);
        through = kept * through;
        float most3 = Max3(light);
        middle = mad(most3, p, middle);
        weight = most3 + weight;
        count = 1.0 + count;
        before.x = mad(row0.w + mad(row2.x, p.z, mad(row1.x, p.y, row0.x * p.x)), most3, before.x);
        before.y = mad(row1.w + mad(row2.y, p.z, mad(row1.y, p.y, row0.y * p.x)), most3, before.y);
        before.z = mad(row2.w + mad(row2.z, p.z, mad(row1.z, p.y, row0.z * p.x)), most3, before.z);
        [branch] if (o.corner)
        {
            float3 shown = seen * o.exposure;
            if (any(0.0001 < shown))
            {
                int slice = int((68.0 * FRAME(0x250)) * log2(mad(saturate(start * (1.0 / FRAME(0x240))), FRAME(0x254), 1.0)));
                float4 old = sliceOut[int3(o.low, slice)];
                sum.last = asfloat(max(asuint(sum.last), asuint(slice)));
                sum.first = asfloat(min(asuint(sum.first), asuint(slice)));
                sliceOut[int3(o.low, slice)] = float4(old.xyz + seen, old.w);
            }
        }
        i++;
        if (or(end >= most, float(i) >= steps)) break;
        start = end;
    }
    [branch] if (and(0.0 < count, 0.0 < weight))
    {
        float over = 1.0 / weight;
        before = before * over;
        middle = middle * over;
        float depth = mad(-VIEW(0xa8), middle.z, mad(-VIEW(0xa0), middle.x, -(VIEW(0xa4) * middle.y)));
        float w = 1.0 / (VIEW(0x1dc) + mad(VIEW(0x1cc), before.z, mad(VIEW(0x1bc), before.y, VIEW(0x1ac) * before.x)));
        float x = (VIEW(0x1d0) + mad(VIEW(0x1c0), before.z, mad(VIEW(0x1b0), before.y, VIEW(0x1a0) * before.x))) * w;
        float y = (VIEW(0x1d4) + mad(VIEW(0x1c4), before.z, mad(VIEW(0x1b4), before.y, VIEW(0x1a4) * before.x))) * w;
        float each = 1.0 / count, share = weight * each;
        sum.weight = mad(weight, each, sum.weight);
        sum.depth = mad(depth, share, sum.depth);
        sum.shift = mad(float2(mad(0.5, x, 0.5 - o.uv.x), mad(-0.5, y, 0.5 - o.uv.y)), share, sum.shift);
    }
    if (and(o.wants, and(!caught, most <= o.captured))) sum.held = lit + sum.held;
    sum.light = lit + sum.light;
}

[numthreads(8, 4, 1)]
[WaveSize(32)]
void main(uint3 group : SV_GroupID, uint3 tid : SV_GroupThreadID)
{
    uint tile = asuint(tileBuf.Load(asuint(FOG(0x970)) * asuint(FOG(0x974)) * 16 + ud[1].w + group.x).x);
    uint2 pixel = uint2(((tile << 3) & 0x7f8) + tid.x, (((tile >> 8) & 255) << 2) + tid.y);
    float2 surface = surfaceTex.Load(int3(pixel, 0)).xy;
    uint corner = uint(surface.x);
    uint2 full = pixel << 1;
    if (or(corner == 1, corner == 2)) full.x |= 1;
    if (or(corner == 2, corner == 3)) full.y |= 1;
    Eye o;
    o.uv = float2(FOG(0x1b0), FOG(0x1b4)) * (0.5 + float2(full));
    float2 clip = mad(o.uv, float2(2.0, -2.0), float2(-1.0, 1.0));
    float3 e0 = EYE(0x10), e1 = EYE(0x1c), e2 = EYE(0x28);
    o.ray.x = mad(e0.x, clip.x, mad(clip.y, e0.y, e0.z));
    o.ray.y = mad(e1.x, clip.x, mad(clip.y, e1.y, e1.z));
    o.ray.z = mad(e2.x, clip.x, mad(e2.y, clip.y, e2.z));
    o.d = Near(Dot(o.ray, o.ray)) * o.ray;
    o.cell = uint2(float2(GRID(0x8), GRID(0xc)) * o.uv);
    o.low = uint2(float2(FOG(0x1d0), FOG(0x1d4)) * o.uv);
    o.most = surface.y;
    float far = farTex.Load(int3(o.cell, 0)).y, edge = asfloat(eyeBuf.Load(Nudge(2) + 0x34));
    o.inverse = 1.0 / (Middle(far, edge, GRID(0x14)) - GRID(0x10));
    o.jitter = frac(mad(0.25, float(OFFS[uint(int(FOG(0x4b0))) & 3]), blueTex.Load(int4(full & 63, 0, 0)).x));
    o.captured = captureTex.Load(int3(pixel, 0)).x;
    o.wants = asuint(o.captured) != 0xffffffff;
    o.bright = asfloat(lightBuf.Load(Nudge(3))) * brightTex.Load(int3(pixel, 0)).x;
    float scale = asfloat(lightBuf.Load(Nudge(3) + 4));
    o.exposure = exposureTex.Load(int3(0, 0, 0)).x;
    o.murk = denseTex.Load(int3(pixel, 0)).x;
    o.corner = all(pixel % 3 == 0);
    uint2 grid = uint2(asuint(SCENE(0x50c)), asuint(SCENE(0x510)));
    uint2 place = uint2(float2(grid) * o.uv);
    uint cell = (place.x * grid.y + place.y) * 13;

    Sum sum;
    sum.light = 0.0;
    sum.held = 0.0;
    sum.shift = 0.0;
    sum.depth = 0.0;
    sum.weight = 9.99999994e-09;
    sum.first = asfloat(68);
    sum.last = asfloat(0);
    [loop] for (uint word = 0; word < 12; word++)
    {
        uint bits = WaveActiveBitOr(asuint(maskBuf.Load(cell + word + 1).x));
        [loop] while (bits != 0)
        {
            uint bit = firstbitlow(bits);
            bits ^= 1u << bit;
            Lamp l;
            l.number = word * 32 + bit;
            l.at = l.number << 9;
            uint4 r0 = lampBuf.Load4(LAMP(l.at));
            l.r1 = lampBuf.Load4(LAMP(l.at + 16));
            l.r2 = lampBuf.Load4(LAMP(l.at + 32));
            uint reach = lampBuf.Load(LAMP(l.at + 124));
            l.pos = asfloat(r0.xyz);
            l.kind = l.r1.z >> 30;
            l.f = Axis(l.r1.y, l.r1.z);
            l.dye = asfloat(dyeBuf.Load4(DYE((l.r1.x & 511) << 4)));
            l.size = float2(Half(l.r2.w), High(l.r2.w));
            l.body = Mul(l.size.x, l.size.x);
            l.range = Half(reach);
            l.fall = High(reach);
            l.flare = asfloat(lampBuf.Load(LAMP(l.at + 88)));
            l.haze = High(lampBuf.Load(LAMP(l.at + 132)));
            Reach s;
            s.a = NONE;
            s.b = NONE;
            [branch] if (l.kind == 1) s = ConeReach(l.at, l.pos, l.f, l.range, l.r2.z, o.d);
            else if (l.kind == 2) s.a = TubeReach(l.pos, l.f, l.size.y, l.range, o.d);
            else if (l.kind == 3) s.a = PaneReach(l.at, l.pos, l.f, l.r2.xy, l.size, l.range, o.d);
            else s.a = BallReach(l.pos, l.range, o.d);
            [branch] if ((l.r1.z & 0x9000000) == 0x1000000)
            {
                uint count = lampBuf.Load(LAMP(l.at + 60)) >> 24;
                [loop] for (uint i = 0; i < count; i++)
                {
                    float4 plane = asfloat(lampBuf.Load4(LAMP(l.at + 144 + 32 * i)));
                    float3 w = mad(plane.w, -plane.xyz, l.pos);
                    s.a = Within(s.a, w, plane.xyz, o.d);
                    s.b = Within(s.b, w, plane.xyz, o.d);
                }
            }
            uint parts = l.kind == 1 ? 2 : 1;
            [loop] for (uint part = 0; part < parts; part++) March(l, o, part == 0 ? s.a : s.b, sum);
        }
    }
    [branch] if (o.corner)
    {
        firstOut[o.low] = sum.first.xxxx;
        lastOut[o.low] = sum.last.xxxx;
    }
    lightOut[pixel] = float4(mad(scale, sum.light, lightOut[pixel].xyz), lightOut[pixel].w);
    captureOut[pixel] = float4(mad(scale, sum.held, captureOut[pixel].xyz), captureOut[pixel].w);
    motionOut[pixel] = float4(sum.shift, sum.depth, sum.weight);
}
