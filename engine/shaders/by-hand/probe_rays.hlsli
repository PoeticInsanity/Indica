// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer AirCb : register(b128, space1) { float4 airCb[4096]; };
cbuffer SunCb : register(b129, space1) { float4 sunCb[4096]; };
cbuffer HazeCb : register(b130, space1) { float4 hazeCb[4096]; };
cbuffer PassCb : register(b131, space1) { float4 passCb[4096]; };
cbuffer PondCb : register(b132, space1) { float4 pondCb[4096]; };
cbuffer ViewCb : register(b133, space1) { float4 viewCb[4096]; };

ByteAddressBuffer sceneBuf : register(t128, space1);
ByteAddressBuffer frameBuf : register(t129, space1);
ByteAddressBuffer glowBuf : register(t130, space1);
ByteAddressBuffer sunBuf : register(t131, space1);
ByteAddressBuffer moonBuf : register(t132, space1);
ByteAddressBuffer worldBuf : register(t133, space1);

ByteAddressBuffer lampBuf : register(t0, space4);
ByteAddressBuffer shadeBuf : register(t1, space4);
ByteAddressBuffer gridBuf : register(t2, space4);
ByteAddressBuffer dyeBuf : register(t3, space4);
ByteAddressBuffer lobeBuf : register(t4, space4);
ByteAddressBuffer paneBuf : register(t5, space4);
ByteAddressBuffer paneCellBuf : register(t6, space4);
ByteAddressBuffer thingBuf : register(t7, space4);
ByteAddressBuffer puffBuf : register(t8, space4);
Buffer<uint4> probeBuf : register(t9, space4);
Buffer<float4> openBuf : register(t11, space4);
Texture2D<float4> glowTex : register(t12, space4);
Buffer<uint4> cellBuf : register(t13, space4);
Texture2D<float4> reachTex : register(t14, space4);
Texture2DArray<float4> skyLowTex : register(t15, space4);
Texture2D<float4> landTex : register(t16, space4);
Texture2D<float4> airTex : register(t17, space4);
Texture2D<float4> veilTex : register(t18, space4);
Texture1D<float4> sunTex : register(t19, space4);
TextureCube<float4> skyCube : register(t20, space4);
TextureCube<float4> hazeCube : register(t21, space4);
Texture2D<float4> hillTex : register(t22, space4);
Texture2DArray<float4> skyHighTex : register(t23, space4);
Texture2D<float4> smogTex : register(t24, space4);
Buffer<uint4> rayBuf : register(t25, space4);
Texture2D<float4> tex26 : register(t26, space4);
TextureCube<float4> cube27 : register(t27, space4);
Texture2D<float4> seaMurkTex : register(t28, space4);
Texture2D<float4> seaGlowTex : register(t29, space4);
Texture2D<float4> pondGlowTex : register(t30, space4);
Texture2D<float4> pondMurkTex : register(t31, space4);
Texture2D<float4> roofTex : register(t33, space4);
Texture2D<float4> castTex : register(t34, space4);
Texture2D<float4> stainTex : register(t35, space4);
Texture2D<float4> dimTex : register(t36, space4);
Texture2D<float4> nearTex : register(t37, space4);
Texture2D<float4> dimmerTex : register(t38, space4);
Texture2D<float4> groundTex : register(t39, space4);
Texture2D<float4> sheenTex : register(t40, space4);
Texture2D<float4> paneTex : register(t41, space4);
Texture2D<float4> roofKindTex : register(t42, space4);
Buffer<uint4> listBuf : register(t43, space4);
Texture2D<float4> farTex : register(t44, space4);
Texture2DArray<float4> maskTex : register(t45, space4);
Buffer<float4> puffCellBuf : register(t46, space4);
Texture2D<float4> curveTex : register(t47, space4);
Texture3D<uint4> puffGridTex : register(t48, space4);
Buffer<uint4> levelBuf : register(t49, space4);
#ifdef CACHE
Buffer<uint4> keptBuf : register(t32, space4);
Texture2D<float4> keptReachTex : register(t52, space4);
#define LIT keptBuf, keptReachTex
static const bool KEPT = true;
#else
Buffer<uint4> tileBuf : register(t32, space4);
#define LIT probeBuf, reachTex
static const bool KEPT = false;
#endif
#ifdef VERIFY
static const bool AGAIN = true;
#else
static const bool AGAIN = false;
#endif
#ifdef WHOLE
static const bool STEPS = false;
#else
static const bool STEPS = true;
#endif

SamplerState borderSamp : register(s0, space0);
SamplerState softSamp : register(s1, space0);
SamplerState flatSamp : register(s2, space0);
SamplerState nearSamp : register(s3, space0);
SamplerComparisonState lessSamp : register(s4, space0);
SamplerState wrapSamp : register(s5, space0);
SamplerState tileSamp : register(s6, space0);

#define LAST_VIEW 606782

#ifndef SHIFTS
#define SHIFTS ud[2].x
#endif

uint Nudge(uint i) { return ((SHIFTS >> (i << 1)) & 3) << 2; }
uint Slip(uint i) { return ((SHIFTS >> (30 - (i << 1))) & 3) << 2; }

#define SCENE(o) (Nudge(0) + (o))
#define FRAME(o) (Nudge(1) + (o))
#define GLOW(o) (Nudge(2) + (o))
#define SUN(o) (Nudge(3) + (o))
#define MOON(o) (Nudge(4) + (o))
#define WORLD(o) (Nudge(5) + (o))
#define LAMP(o) (Slip(0) + (o))
#define SHADE(o) (Slip(1) + (o))
#define GRID(o) (Slip(2) + (o))
#define DYE(o) (Slip(3) + (o))
#define LOBE(o) (Slip(4) + (o))
#define PANE(o) (Slip(5) + (o))
#define PANECELL(o) (Slip(6) + (o))
#define THING(o) (Slip(7) + (o))
#define PUFF(o) (Slip(8) + (o))

float Z(float a, float b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }
float3 Z(float a, float3 b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }
float3 Z(float3 a, float3 b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }
float K(float a, float b) { return select(a == 0.0, 0.0, a * b); }
float3 K(float a, float3 b) { return select(a == 0.0, 0.0, a * b); }
float3 K(float3 a, float3 b) { return select(a == 0.0, 0.0, a * b); }
float Near(float x) { return min(rsqrt(x), 3.40282347e+38); }

float Frac(float x) { return min(frac(x), 0.99999994); }
float3 Frac(float3 x) { return min(frac(x), 0.99999994); }
float Closed(float x) { return isinf(x) ? abs(x) : x; }
float Dot(float3 a, float3 b) { return mad(a.z, b.z, mad(a.x, b.x, a.y * b.y)); }
float Most(float3 v) { return max(max(v.x, v.y), v.z); }
float3 Lo3(uint a, uint b) { return float3(f16tof32(a), f16tof32(a >> 16), f16tof32(b)); }

float3 Dice(float3 seed)
{
    uint3 s = (asuint(seed) & 0xffffff) * 12616645u + 1013904223u;
    uint3 r;
    r.x = (s.y & 0xffffff) * (s.z & 0xffffff) + s.x;
    r.y = (r.x & 0xffffff) * (s.z & 0xffffff) + s.y;
    r.z = (r.x & 0xffffff) * (r.y & 0xffffff) + s.z;
    r ^= r >> 12;
    r.x = r.y * r.z + r.x;
    r.y = r.x * r.z + r.y;
    r.z = r.x * r.y + r.z;
    return 5.96046448e-08 * float3(r & 0xffffff);
}

float2 Fold(float3 v, uint2 sign)
{
    float2 a = abs(v.xy);
    float k = min(a.x, a.y) * (1.0 / (5.42101086e-20 + max(a.x, a.y)));
    float p = mad(mad(mad(mad(mad(k, -0.0251390971, 0.0419038832), k, 0.08817707), k, -0.247333735), k, 0.00615720171), k, 0.636226535);
    float t = a.x < a.y ? mad(-p, k, 0.999995947) : mad(p, k, 4.06758545e-06);
    float r = sqrt(1.0 - abs(v.z));
    float s = mad(r, -t, r);
    float2 w = v.z < 0.0 ? float2(mad(-t, r, 1.0), 1.0 - s) : float2(s, t * r);
    return asfloat(asuint(w) ^ sign);
}

float2 Bowl(float3 v) { return Fold(v, asuint(v.xy) & 0x80000000u); }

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

uint LampCell(float3 p)
{
    float3 c = p - asfloat(gridBuf.Load3(GRID(1756)));
    uint n = gridBuf.Load(GRID(1772));
    float3 size = asfloat(gridBuf.Load3(GRID(1784)));
    uint level = uint(log2(size.z * Most(abs(c))));
    if (level > 5) return 0xffffffff;
    float k = 1.0 / ((0.03125 * size.x) * float(1u << level));
    uint3 q = uint3(float(int(n)) * mad(c * k, 0.5, 0.5));
    return ((n * level + q.x) * n + q.y) * n + q.z;
}

void Pigment(float2 p, out float3 bright, out float3 murk)
{
    float4 a = airCb[115], b = airCb[116];
    uint kind = asuint(a.w);
    bright = a.xyz;
    murk = b.xyz;
    [branch] if ((kind & 8) != 0)
    {
        float4 far = pondCb[0], near = pondCb[1];
        float2 u = float2((p.x - near.x) * (1.0 / near.z), mad(-(p.y - near.y), 1.0 / near.w, 1.0));
        float2 v = float2((p.x - far.x) * (1.0 / far.z), mad(-(p.y - far.y), 1.0 / far.w, 1.0));
        float2 e = saturate(abs(mad(-0.5, near.zw, p) - near.xy) * (1.0 / (near.zw * 0.5)));
        float t = saturate(5.00000048 * (-0.800000012 + max(e.x, e.y)));
        t = (t * t) * (-2.0 * t + 3.0);
        float4 s0 = pondGlowTex.SampleLevel(flatSamp, u, 0.0), s1 = seaGlowTex.SampleLevel(flatSamp, v, 0.0);
        float4 m0 = pondMurkTex.SampleLevel(flatSamp, u, 0.0), m1 = seaMurkTex.SampleLevel(flatSamp, v, 0.0);
        bright = mad(t, s1.w - s0.w, s0.w) * mad(t, s1.xyz - s0.xyz, s0.xyz);
        murk = mad(t, m1.w - m0.w, m0.w) * mad(t, m1.xyz - m0.xyz, m0.xyz);
        if ((kind & 32) != 0)
        {
            bright = a.xyz * bright;
            murk = b.xyz * murk;
        }
    }
    if ((kind & 16) != 0)
    {
        float4 c = airCb[112];
        bright = mad(c.w, c.xyz - bright, bright);
        murk = mad(c.w, airCb[113].xyz - murk, murk);
    }
}

float3 Dark(float2 p)
{
    float3 bright, murk;
    Pigment(p, bright, murk);
    return max(murk, bright);
}

struct Hit
{
    float3 p;
    float3 way;
    float3 n;
    float far;
    float water;
    float indoor;
    float gloss;
    float soft;
    float2 lobe;
    uint room;
    bool glossy;
};
