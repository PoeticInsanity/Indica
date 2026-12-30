// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer ListCb : register(b128, space1) { uint4 listCb[4096]; };
cbuffer SceneCb : register(b129, space1) { uint4 sceneCb[4096]; };
cbuffer SlackCb : register(b130, space1) { uint4 slackCb[4096]; };
cbuffer SkinCb : register(b131, space1) { uint4 skinCb[4096]; };

ByteAddressBuffer viewBuf : register(t128, space1);
ByteAddressBuffer frameBuf : register(t129, space1);
ByteAddressBuffer eyeBuf : register(t130, space1);

ByteAddressBuffer mapBuf : register(t0, space4);
ByteAddressBuffer lampBuf : register(t1, space4);
ByteAddressBuffer boxBuf : register(t2, space4);
ByteAddressBuffer lookBuf : register(t3, space4);
ByteAddressBuffer pieceBuf : register(t4, space4);
ByteAddressBuffer placeBuf : register(t5, space4);
ByteAddressBuffer axisBuf : register(t6, space4);
Texture2DArray<float4> noiseTex : register(t7, space4);
Texture2D<uint4> tileTex : register(t8, space4);
Texture2D<float4> depthTex : register(t9, space4);
Buffer<uint> wetBuf : register(t10, space4);
Texture2D<float4> grainTex : register(t11, space4);
Texture3D<uint4> listTex : register(t12, space4);
Texture2D<float4> kindTex : register(t13, space4);
Texture2D<float4> thinTex : register(t14, space4);
Texture2D<float4> coatTex : register(t15, space4);
Texture2D<float4> otherTex : register(t16, space4);
Texture2D<float4> pieceTex : register(t17, space4);
Texture2D<float4> normalTex : register(t18, space4);
Texture2D<float4> strandTex : register(t19, space4);
Texture2D<uint4> markTex : register(t20, space4);

RWTexture2D<float4> codeOut : register(u4, space4);
RWTexture2D<float4> copyOut : register(u5, space4);
RWTexture2D<float4> tileOut : register(u6, space4);
RWByteAddressBuffer spreadBuf : register(u7, space4);
RWByteAddressBuffer litBuf : register(u8, space4);
RWByteAddressBuffer countBuf : register(u9, space4);

SamplerState wrapSamp : register(s0, space0);
SamplerComparisonState mapSamp : register(s1, space0);
SamplerState nearSamp : register(s2, space0);
SamplerState edgeSamp : register(s3, space0);

#define VIEW(o) (((ud[1].w << 2) & 12) + (o))
#define FRAME(o) ((ud[1].w & 12) + (o))
#define EYE(o) (((ud[1].w >> 2) & 12) + (o))
#define MAP(o) (((ud[1].w >> 28) & 12) + (o))
#define LAMP(o) (((ud[1].w >> 26) & 12) + (o))
#define BOX(o) (((ud[1].w >> 24) & 12) + (o))
#define LOOK(o) (((ud[1].w >> 22) & 12) + (o))
#define PIECE(o) (((ud[1].w >> 20) & 12) + (o))
#define PLACE(o) (((ud[1].w >> 18) & 12) + (o))
#define AXIS(o) (((ud[1].w >> 16) & 12) + (o))
#define SPREAD(o) (((ud[1].w >> 14) & 12) + (o))
#define LIT(o) (((ud[1].w >> 12) & 12) + (o))
#define COUNT(o) (((ud[1].w >> 10) & 12) + (o))

#define LAST_TEXEL 134217727
#define LAST_VIEW 606782
#define GOLDEN 0.618034005
#define THIRD 0.333333343
#define TURN 6.28318548

static const uint THIN = 0x101C189C;
static const uint LEAF = 0x28000020;
static const uint COATED = 0x20600000;
static const uint FLAT = 0x20680000;
static const uint SOFT = 0x28600260;

static const float REACH[8] = { 0.03515625, 0.09765625, 0.19140625, 0.31640625, 0.47265625, 0.66015625, 0.87890625, 1.12890625 };
static const float EDGE[9] = { 0.0009765625, 0.00123596191, 0.00953674316, 0.0366363525, 0.100112915, 0.223403931, 0.435806274, 0.772476196, 1.27442932 };
static const float STRIDE[6] = { 0.03125, 0.0406249985, 0.0528124943, 0.0686562434, 0.0892531127, 0.116029039 };
static const int2 AROUND[8] = { int2(-1, -1), int2(-1, 0), int2(-1, 1), int2(0, -1), int2(0, 1), int2(1, -1), int2(1, 0), int2(1, 1) };

bool Among(uint kinds, uint kind) { return ((kinds >> kind) & 1) != 0; }
float Dot(float3 a, float3 b) { return mad(a.z, b.z, mad(a.x, b.x, a.y * b.y)); }
float Long(float3 v) { return sqrt(Dot(v, v)); }
float Bound(float v, float low, float high) { return max(min(v, low), min(max(v, low), high)); }

float3 Unit(float3 v)
{
    float k = rsqrt(Dot(v, v));
    return select(or(v == 0.0, k == 0.0), 0.0, v * k);
}

float3 Cross(float3 a, float3 b)
{
    return float3(mad(a.z, b.y, -(a.y * b.z)), mad(a.x, b.z, -(a.z * b.x)), mad(a.y, b.x, -(a.x * b.y)));
}

float3 Fold(float2 p)
{
    float3 n = float3(p, (1.0 - abs(p.x)) - abs(p.y));
    float fold = saturate(-n.z);
    n.x = select(0.0 <= p.x, -fold, fold) + p.x;
    n.y = select(0.0 <= p.y, -fold, fold) + p.y;
    return n * rsqrt(Dot(n, n));
}

float3 Normal(float3 p)
{
    uint low = uint(255.0 * p.y) << 8 | uint(255.0 * p.x);
    return Fold(mad(0.000488400517, float2(float(4095 & low), float((((uint(255.0 * p.z) << 16) | low) >> 12) & 4095)), -1.0));
}

float3 Coat(float3 n, int3 at, uint cell, bool fur, float2 lie, bool mixed)
{
    float4 strand = strandTex.Load(at);
    float4 coat = coatTex.Load(at);
    float3 top = n;
    [branch]
    if (fur) {
        uint high = uint(255.0 * strand.y);
        uint entry = ((high << 8) & 1792) | uint(255.0 * strand.x);
        [branch]
        if (entry != 2047) {
            float3 a = asfloat(axisBuf.Load3(AXIS(entry * 32)));
            float3 b = asfloat(axisBuf.Load3(AXIS(entry * 32 + 12)));
            float3 along = Unit(mad(b, -Dot(a, b), a));
            float3 beside = Unit(float3(mad(b.z, a.y, -(b.y * a.z)), mad(b.x, a.z, -(b.z * a.x)), mad(b.y, a.x, -(b.x * a.y))));
            float4 grain = asfloat(skinCb[3]);
            float strength = (high & 8) == 0 ? strand.z : 0.0;
            [branch]
            if (0.0196078438 < strength) {
                float2 lean = mad(lie, 2.0, -1.0);
                float3 curl = asfloat(skinCb[5].xyz);
                float3 h = mad(beside, lean.y, along * lean.x);
                float3 to = mad(-h, rsqrt(Dot(h, h)), -b);
                float power = log2(saturate(curl.x * sqrt(mad(lean.x, lean.x, lean.y * lean.y))));
                float share = exp2(or(curl.z == 0.0, power == 0.0) ? 0.0 : curl.z * power);
                float3 m = mad(-share, curl.y * to, mad(curl.y, to, b));
                top = Unit(mad(mad(m, rsqrt(Dot(m, m)), -n), strength, n));
            }
            [branch]
            if (1.0 > strand.z) {
                float2 d = grain.z * mad(grainTex.SampleLevel(wrapSamp, grain.w * lie, 0.0).xy, 2.0, -1.0);
                n = Unit(mad(mad(d.x, along, d.y * beside), 1.0 - strand.z, n));
            }
        }
    } else {
        mixed = mixed && ((wetBuf[min(cell >> 5, LAST_TEXEL)] >> (cell & 31)) & 1) != 0;
    }
    float share = 1.0 - coat.w;
    return mixed ? Unit(mad(share, Unit(mad(Normal(coat.xyz) - n, share, n)) - top, top)) : top;
}

struct Eye
{
    float4 size;
    float4 lens;
    float4 l1;
    float3 l2;
};

float3 Ray(Eye e, float2 at)
{
    return float3(mad(e.lens.z, at.x, mad(e.lens.w, at.y, e.l1.x)), mad(e.l1.y, at.x, mad(e.l1.z, at.y, e.l1.w)), mad(e.l2.x, at.x, mad(e.l2.y, at.y, e.l2.z)));
}

float Away(Eye e, float depth) { return e.lens.x * (1.0 / ((e.lens.y + 1.0) - depth)); }

float Crease(Eye e, int2 pixel, float2 at, float3 pos, float3 n)
{
    float2 last = e.size.xy + -1.0;
    int2 most = int2(last);
    int2 step = int2(float(pixel.x) == last.x ? -1 : 1, float(pixel.y) == last.y ? -1 : 1);
    float zx = Away(e, abs(depthTex.Load(int3(clamp(pixel.x + step.x, 0, most.x), clamp(pixel.y, 0, most.y), 0)).x));
    float zy = Away(e, abs(depthTex.Load(int3(clamp(pixel.x, 0, most.x), clamp(pixel.y + step.y, 0, most.y), 0)).x));
    float3 u = mad(Ray(e, float2(mad(float(step.x) * 2.0, e.size.z, at.x), at.y)), zx, -pos);
    float3 v = mad(Ray(e, float2(at.x, mad(-(float(step.y) * 2.0), e.size.w, at.y))), zy, -pos);
    float3 g = float3(mad(v.y, u.z, -(v.z * u.y)), mad(v.z, u.x, -(v.x * u.z)), mad(v.x, u.y, -(v.y * u.x)));
    g = (rsqrt(Dot(g, g)) * select(step.x != step.y, -1.0, 1.0)) * g;
    g = g * rsqrt(Dot(g, g));
    float bend = Dot(g, n);
    bend = bend * bend;
    return saturate(mad(-bend, bend, 1.0));
}

struct Ask
{
    float3 from;
    float3 axis;
    uint type;
    float size;
    float back;
    float sine;
    float cosine;
    float later;
    bool away;
};

float3 Side(float3 w)
{
    float3 a = abs(w);
    bool deep = and(a.z >= a.x, a.z >= a.y);
    bool tall = or(deep, a.y >= a.x);
    float s = 0.0 - float(sign(select(deep, w.z, select(tall, w.y, w.x))));
    return float3(select(tall, s, 0.0), 0.0, select(tall, 0.0, s));
}

float3 Face(float3 d, uint fold)
{
    float3 a = abs(d);
    bool deep = and(a.z >= a.x, a.z >= a.y);
    bool tall = a.y >= a.x;
    float main = select(deep, d.z, select(tall, d.y, d.x));
    bool behind = main < 0.0;
    float k = 1.0 / abs(main * 2.0);
    float u = select(deep, select(behind, -d.x, d.x), select(tall, d.x, select(behind, d.z, -d.z)));
    float v = select(deep, -d.y, select(tall, select(behind, -d.z, d.z), -d.y));
    uint face = select(deep, 4u, select(tall, 2u, 0u)) + select(behind, 1u, 0u);
    return float3(mad(k, u, 0.5), mad(k, v, 0.5), float(face >> fold));
}

float Edge(uint map, float3 pos, float z)
{
    uint at = map * 136;
    float4 r0 = asfloat(mapBuf.Load4(MAP(at + 16)));
    float4 r1 = asfloat(mapBuf.Load4(MAP(at + 32)));
    float4 r2 = asfloat(mapBuf.Load4(MAP(at + 48)));
    float3 slope = asfloat(mapBuf.Load3(MAP(at + 116)));
    float3 p = (r2.yzw + pos) + asfloat(eyeBuf.Load3(EYE(220)));
    float deep = mad(p.z, r2.x, mad(p.x, r1.z, p.y * r1.w));
    float k = abs(1.0 / -deep);
    float x = abs(mad(r0.z, p.z, mad(r0.x, p.x, r0.y * p.y))) * k;
    float y = abs(mad(r1.y, p.z, mad(r0.w, p.x, r1.x * p.y))) * k;
    float g = -saturate(mad(slope.y, z, slope.z));
    float h = -0.925000012 + slope.x;
    return select(-0.0 <= deep, 0.0, -1.0 + saturate((mad(g, h, -0.925000012) + max(x, y)) * (1.0 / mad(g, h, 0.0749999881))));
}

float2 Shade(Ask q, uint map, out bool spread)
{
    uint at = map * 136;
    uint2 head = mapBuf.Load2(MAP(at));
    float4 r0 = asfloat(mapBuf.Load4(MAP(at + 16)));
    float4 r1 = asfloat(mapBuf.Load4(MAP(at + 32)));
    float4 r2 = asfloat(mapBuf.Load4(MAP(at + 48)));
    float2 most = asfloat(mapBuf.Load2(MAP(at + 76)));
    float3 fit = asfloat(mapBuf.Load3(MAP(at + 92)));
    float radius = asfloat(mapBuf.Load(MAP(at + 112)) & 0x7fffffff);
    uint view = min((head.y << 5) >> 5, LAST_VIEW);
    bool plate = and(int(map) >= 0, (head.x & 3) == 3);
    bool pair = (head.x & 32) != 0;

    float3 p = asfloat(eyeBuf.Load3(EYE(220))) + (r2.yzw + q.from);
    float3 v = float3(mad(r0.z, p.z, mad(r0.x, p.x, r0.y * p.y)), mad(r1.y, p.z, mad(r0.w, p.x, r1.x * p.y)), mad(r2.x, p.z, mad(r1.z, p.x, r1.w * p.y)));
    float gain = -1.0 + saturate(q.size);
    float slack = min(0.0199999996, mad(abs(asfloat(slackCb[26].y)), q.size, fit.z)) * q.later;
    float res = float(((head.x >> 8) & 255) << 7);
    float texel = 1.0 / res;

    float2 kept = 1.0;
    float found[8] = { 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0 };
    float ref = 0.0;
    float sum = 0.0;
    float wide = 0.0;
    float reach = 0.0;
    bool search = false;
    spread = false;

    [branch]
    if (plate) {
        Texture2D<float4> t = ResourceDescriptorHeap[view];
        float inv = 1.0 / v.z;
        float2 uv = mad(select(v.xy == 0.0, 0.0, v.xy * inv), float2(-0.5, 0.5), 0.5);
        float low = 1.0 / float(((head.x >> 16) & 255) << 7);
        float ratio = res * low;
        ref = mad(fit.x, sqrt(Dot(p, p)) - q.back, -fit.z);
        [branch]
        if (pair) {
            kept.x = t.SampleCmpLevelZero(mapSamp, float2(mad(fit.y, q.sine, uv.x), mad(ratio, fit.y * q.cosine, uv.y)), ref);
            kept.y = t.SampleCmpLevelZero(mapSamp, float2(mad(-fit.y, q.cosine, uv.x), mad(-ratio, fit.y * q.sine, uv.y)), ref);
        } else {
            float2 span = float2(radius, radius * ratio);
            float2 a = float2(q.sine, q.cosine);
            float2 b = float2(-(0.5 * q.cosine), 0.5 * q.sine);
            float2 c = float2(0.25 * q.cosine, -(0.25 * q.sine));
            float2 la = span * a;
            float2 lb = span * b;
            float refA = mad(sqrt(mad(la.y, la.y, la.x * la.x)), gain, ref);
            float lengthB = sqrt(mad(lb.y, lb.y, lb.x * lb.x));
            float refB = mad(lengthB, gain, ref);
            float refC = mad(0.5 * lengthB, gain, ref);
            sum = (t.SampleCmpLevelZero(mapSamp, mad(span, b, uv), refB) + t.SampleCmpLevelZero(mapSamp, mad(span, a, uv), refA)) + t.SampleCmpLevelZero(mapSamp, mad(span, c, uv), refC);
            search = !or(or(most.x <= 0.0, most.x < radius), q.away);
            [branch]
            if (search) {
                wide = most.x;
                reach = most.x;
                float2 nudge;
                {
                    uint w, h;
                    t.GetDimensions(w, h);
                    nudge = float2(0.001953125 / float(max(w, 1)), 0.001953125 / float(max(h, 1)));
                }
                float2 turn = float2(res * q.sine, res * q.cosine);
                float2 m = float2(reach * (texel * turn.y), (reach * turn.x) * low);
                float2 n = float2(reach * (texel * turn.x), (reach * turn.y) * low);
                float both = q.cosine + q.sine;
                float less = res * (q.cosine - q.sine);
                float2 spots[8] = {
                    mad(0.03515625, m, uv),
                    mad(-0.09765625, m, uv),
                    mad(float2(-0.19140625, 0.19140625), n, uv),
                    mad(float2(0.31640625, -0.31640625), n, uv),
                    float2(mad(0.334167987, reach * (texel * less), uv.x), mad(reach * ((0.334167987 * both) * res), low, uv.y)),
                    float2(mad(0.466730475, reach * (texel * -less), uv.x), mad(low, -(reach * ((0.466730475 * both) * res)), uv.y)),
                    float2(mad(reach, -(((0.621386707 * both) * res) * texel), uv.x), mad(0.621386707, low * (reach * less), uv.y)),
                    float2(mad(reach, ((0.798136711 * both) * res) * texel, uv.x), mad(0.798136711, low * (reach * -less), uv.y))
                };
                [unroll]
                for (uint i = 0; i < 8; i++)
                    found[i] = t.SampleLevel(nearSamp, spots[i] + nudge, 0.0).x;
            } else {
                kept.y = (t.SampleCmpLevelZero(mapSamp, mad(span, -b, uv), refB) + t.SampleCmpLevelZero(mapSamp, mad(span, -a, uv), refA)) + t.SampleCmpLevelZero(mapSamp, mad(span, -c, uv), refC);
                kept = THIRD * float2(sum, kept.y);
            }
        }
    } else {
        Texture2DArray<float4> t = ResourceDescriptorHeap[view];
        uint fold = (head.x >> 6) & 1;
        float square = mad(v.z, v.z, mad(v.y, v.y, v.x * v.x));
        float3 w = -v * select(square == 0.0, 0.0, rsqrt(square));
        ref = mad(fit.x, sqrt(square) - q.back, -fit.z);
        [branch]
        if (pair) {
            float3 b = Cross(Side(w), w);
            b = b * rsqrt(Dot(b, b));
            float3 c = float3(mad(b.y, w.z, -(b.z * w.y)), mad(b.z, w.x, -(b.x * w.z)), mad(b.x, w.y, -(b.y * w.x)));
            float r = 1.60000002 * abs(fit.y);
            float rc = r * q.cosine;
            float rs = r * q.sine;
            float near = mad(0.5, sqrt(mad(rs, rs, rc * rc)) * gain, ref);
            kept.x = t.SampleCmpLevelZero(mapSamp, Face(mad(rc, b, mad(rs, c, w)), fold), near);
            kept.y = t.SampleCmpLevelZero(mapSamp, Face(mad(-rc, b, mad(-rs, c, w)), fold), near);
        } else {
            float3 along = Side(w);
            [branch]
            if (q.type != 0) {
                float3 a = asfloat(mapBuf.Load3(MAP(at + 64)));
                along = Unit(mad(-Dot(a, w), w, a));
            }
            float3 b = Cross(along, w);
            float k = rsqrt(Dot(b, b));
            float held = select(isinf(k), 0.0, k);
            float twice = radius + radius;
            float rs = q.sine * twice;
            float rc = q.cosine * twice;
            float3 st = rs * along;
            float3 cb = rc * b;
            float3 e1 = mad(cb, k, st);
            float3 e2 = mad(rs, along, -(cb * held));
            float3 e3 = mad(cb, k, -st);
            float l1 = Long(e1);
            float l2 = Long(e2);
            float l3 = Long(e3);
            sum = (t.SampleCmpLevelZero(mapSamp, Face(mad(0.5, e2, w), fold), mad(0.5 * l2, gain, ref)) + t.SampleCmpLevelZero(mapSamp, Face(e1 + w, fold), mad(l1, gain, ref))) + t.SampleCmpLevelZero(mapSamp, Face(mad(0.25, e3, w), fold), mad(0.25 * l3, gain, ref));
            wide = max(most.x, most.y);
            search = !or(or(0.0 >= wide, radius > wide), q.away);
            [branch]
            if (search) {
                float second = (q.type & 2) == 0 ? most.x : most.y;
                reach = max(second, most.x);
                bool go = true;
                [branch]
                if ((head.x & 16) != 0) {
                    float3 to = mad(b * q.cosine, k, along * q.sine);
                    float probe = t.SampleCmpLevelZero(mapSamp, Face(mad(to, reach, w), fold), mad(Long(to * reach), gain, mad(slack, -sqrt(mad(q.cosine, q.cosine, q.sine * q.sine)), ref)));
                    go = WaveActiveAnyTrue(!(WaveReadLaneFirst(probe) == probe));
                }
                [branch]
                if (go) {
                    float2 nudge;
                    {
                        uint w, h, n;
                        t.GetDimensions(w, h, n);
                        nudge = float2(0.001953125 / float(max(w, 1)), 0.001953125 / float(max(h, 1)));
                    }
                    float3 across = b * held;
                    [branch]
                    if (q.type == 2) {
                        float3 a = float3(mad(r0.z, q.axis.z, mad(r0.x, q.axis.x, r0.y * q.axis.y)), mad(r1.y, q.axis.z, mad(r0.w, q.axis.x, r1.x * q.axis.y)), mad(r2.x, q.axis.z, mad(r1.z, q.axis.x, r1.w * q.axis.y)));
                        across = Unit(mad(-Dot(a, along), along, a));
                    }
                    float one = q.type == 3 ? asfloat(0x3f7759df) : 1.0;
                    float part = q.type == 3 ? asfloat(0x3f55ff2b) : asfloat(0x3f34fdf4);
                    float2 turn = float2(res * q.sine, res * q.cosine);
                    float2 size = float2(most.x, second);
                    float2 m = (size * turn.yx) * texel;
                    float2 n = float2(-((size.x * turn.x) * texel), (size.y * turn.y) * texel);
                    float2 lean = float2(q.cosine - q.sine, q.cosine + q.sine);
                    float2 spots[8] = {
                        (0.03515625 * one) * m,
                        (0.09765625 * -one) * m,
                        (0.19140625 * one) * n,
                        (0.31640625 * -one) * n,
                        ((size * ((0.47265625 * lean) * part)) * res) * texel,
                        ((size * ((0.66015625 * lean) * -part)) * res) * texel,
                        0.87890625 * mad(m, -part, part * n),
                        1.12890625 * mad(m, part, -part * n)
                    };
                    [unroll]
                    for (uint i = 0; i < 8; i++) {
                        float3 spot = Face(mad(across, spots[i].y, mad(spots[i].x, along, w)), fold);
                        found[i] = t.SampleLevel(nearSamp, float3(spot.xy + nudge, spot.z), 0.0).x;
                    }
                } else {
                    search = false;
                    kept = THIRD * sum;
                }
            } else {
                kept.y = (t.SampleCmpLevelZero(mapSamp, Face(mad(0.5, e3, w), fold), mad(0.5 * l3, gain, ref)) + t.SampleCmpLevelZero(mapSamp, Face(w - e1, fold), mad(l1, gain, ref))) + t.SampleCmpLevelZero(mapSamp, Face(mad(0.25, e2, w), fold), mad(0.25 * l2, gain, ref));
                kept = THIRD * float2(sum, kept.y);
            }
        }
    }

    [branch]
    if (search) {
        float drop = mad(fit.z, reach, slack);
        bool shut[8];
        bool every = true;
        float total = 0.0;
        float depths = 0.0;
        [unroll]
        for (uint i = 0; i < 8; i++) {
            shut[i] = mad(-REACH[i], drop, ref) > found[i];
            every = and(every, shut[i]);
            float share = select(shut[i], 1.0 - REACH[i], 0.0);
            total = share + total;
            depths = mad(share, found[i], depths);
        }
        float inv = 1.0 / max(9.99999975e-06, total);
        float gap = select(or(0.0 < total, 0.0 > total), mad(-depths, inv, ref) * wide, 0.0) * (1.0 / max(9.99999975e-05, depths * inv));
        kept = THIRD * sum;
        spread = and(WaveActiveAnyTrue(!every), !(gap <= texel * 2.0));
        [branch]
        if (spread) {
            gap = max(0.03125, saturate(gap * (1.0 / reach)));
            float area = gap * gap;
            float open = mad(0.000325520843, sum, select(shut[0], 0.0, saturate(-EDGE[0] + min(EDGE[1], area))));
            [unroll]
            for (uint j = 1; j < 8; j++)
                open = open + select(shut[j], 0.0, saturate(-EDGE[j] + min(EDGE[j + 1], area)));
            kept = open * (1.0 / area);
        }
    }
    return kept;
}

bool Boxed(float3 low, float3 high, float3 lamp, uint own, uint count, uint lane)
{
    float3 arm = (high - low) * 0.5;
    float3 inv = 1.0 / mad(high + low, 0.5, -lamp);
    uint end = (count + 31) & ~31;
    [loop]
    for (uint i = lane; i < end; i += 32) {
        bool hit = false;
        [branch]
        if (and(own - 2 != i, count > i)) {
            float3 a = asfloat(boxBuf.Load3(BOX(i * 24))) - arm;
            float3 b = asfloat(boxBuf.Load3(BOX(i * 24 + 12))) + arm;
            float3 p = a - lamp;
            float3 q = b - lamp;
            p = select(or(p == 0.0, inv == 0.0), 0.0, p * inv);
            q = select(or(q == 0.0, inv == 0.0), 0.0, q * inv);
            float3 from = min(p, q);
            float3 to = max(p, q);
            float enter = max(max(from.x, from.y), from.z);
            float leave = min(min(to.x, to.y), to.z);
            bool within = and(all(lamp > a), all(lamp < b));
            hit = or(within, and(0.0 < leave, and(enter < leave, 1.0 > enter)));
        }
        if (WaveActiveAnyTrue(hit))
            return true;
    }
    return false;
}

[WaveSize(32)]
[numthreads(32, 1, 1)]
void main(uint3 group : SV_GroupID)
{
    uint lane = WaveGetLaneIndex();
    uint tick = frameBuf.Load(FRAME(1520));
    uint2 pixel = uint2((group.x << 2) + (lane & 3), (group.y << 3) + (lane >> 2));
    uint odd = (tick + pixel.y) & 1;
    pixel.x = (pixel.x << 1) | odd;
    int3 at = int3(pixel, 0);

    [branch]
    if ((tileTex.Load(int3(group.xy >> 1, 0)).x & 64) != 0)
        return;
    uint head = listTex.Load(int4(group.xy, 0, 0)).x;
    [branch]
    if (head == 0xffffffff)
        return;
    Eye eye;
    eye.size = asfloat(viewBuf.Load4(VIEW(68)));
    float2 spot = float2(pixel);
    [branch]
    if (or(eye.size.y <= spot.y, eye.size.x <= spot.x))
        return;

    eye.lens = asfloat(viewBuf.Load4(VIEW(8)));
    eye.l1 = asfloat(viewBuf.Load4(VIEW(24)));
    eye.l2 = asfloat(viewBuf.Load3(VIEW(40)));
    float2 centre = 0.5 + spot;
    float2 screen = float2(mad(centre.x + centre.x, eye.size.z, -1.0), mad(-(centre.y + centre.y), eye.size.w, 1.0));
    float z = Away(eye, abs(depthTex.Load(at).x));
    float3 pos = z * Ray(eye, screen);

    uint mark = markTex.Load(at).y;
    uint near = mark & 7;
    uint raw = uint(255.0 * kindTex.Load(at).w);
    uint kind = raw & 31;
    float4 piece = pieceTex.Load(at);
    float4 thin = thinTex.Load(at);
    float4 packed = normalTex.Load(at);
    bool coated = Among(COATED, kind);
    float3 n;
    [branch]
    if (and(kind == 6, near != 5)) {
        n = Fold(mad(strandTex.Load(at).zw, 2.0, -1.0));
    } else {
        n = Normal(packed.yzw);
        [branch]
        if (coated)
            n = Coat(n, at, uint(mad(eye.size.x, spot.y, spot.x)), kind != 29, thin.yz, (uint(255.0 * piece.x) & 64) != 0);
    }

    bool leafy = or(Among(LEAF, kind), and(Among(THIN, kind), 0.0 < thin.w));
    bool soft = or(leafy, Among(SOFT, kind));
    bool held = (mark & 3) == 1;
    bool turned = and(leafy, !or(held, (mark & 6) == 2));
    bool glassy = kind == 6;
    float through = select(kind == 27, 0.0666666701 * float((uint(255.0 * thin.w) >> 4) & 15), thin.w);
    bool bumpy = or(held, and(0.0 < select(glassy, thin.w, select(leafy, (1.0 - piece.y) * through, 0.0)), and(!Among(FLAT, kind), near != 5)));
    bool faded = and(near == 4, or(75.0 < z, (raw & 128) != 0));

    float unit = asfloat(frameBuf.Load(FRAME(308)));
    float lean = select(coated, 0.0, unit * (mad(piece.x, 5.75904179, -2.87952089) * abs(mad(piece.x, 2.0, -1.0))));
    uint id = uint(255.0 * piece.w) << 8 | uint(255.0 * piece.z);
    float lift = 0.0;
    [branch]
    if (id != 65535)
        lift = 0.00392156886 * float(lookBuf.Load(LOOK((pieceBuf.Load(PIECE(id * 48 + 12)) >> 16) * 32 + 24)) >> 24);

    Ask ask;
    ask.from = mad(lift + select(faded, 0.155, 0.0), n, pos);
    float dent = 0.0;
    [branch]
    if (-0.00100000005 > lean)
        dent = abs(Bound(-Dot(n, ask.from * rsqrt(Dot(ask.from, ask.from))) * lean, unit * -0.5, unit * 0.5));

    float beat = float(tick & 63);
    int2 cell = int2(uint(0.5 * centre.x) & 63, pixel.y & 63);
    float grain = frac(mad(GOLDEN, beat, noiseTex.Load(int4(cell, 0, 0)).x));
    ask.later = frac(mad(GOLDEN, beat, noiseTex.Load(int4(cell, 1, 0)).x));
    float angle = (grain - round(grain)) * TURN;
    ask.sine = sin(angle);
    ask.cosine = cos(angle);

    float shift = frac(mad(GOLDEN, beat, noiseTex.Load(int4(pixel & 63, 0, 0)).x));
    float crease = 0.0;
    [branch]
    if (bumpy)
        crease = Crease(eye, int2(pixel), screen, pos, n) * mad(0.00499999989, shift, 0.00499999989);
    float3 start = mad((z * select(or(near == 2, (mark & 3) == 0), 1.0, 0.25)) * n, asfloat(viewBuf.Load(VIEW(260))) * mad(shift, 0.5, 0.5), pos);
    start = select(bumpy, mad(crease, n, start), start);
    start = mad(lift, n, start);

    uint4 modes = listCb[8];
    bool coarse = (modes.z & 1) != 0;
    float scale = coarse ? 15.0 : 255.0;
    float other = eye.lens.x * (1.0 / ((eye.lens.y + 1.0) - otherTex.Load(int3(1 + pixel.x - (odd << 1), pixel.y, 0)).x));
    uint twin = 32;
    [branch]
    if (coarse) {
        uint live = WaveActiveBallot(true).x;
        float best = abs(mad(-abs(other), 1.0 / abs(z), 1.0));
        [unroll]
        for (uint i = 0; i < 8; i++) {
            uint beside = ((uint(clamp(int(lane >> 2) + AROUND[i].y, 0, 8)) << 2) + uint(clamp(int(lane & 3) + AROUND[i].x, 0, 4))) & 31;
            float miss = abs(mad(-abs(other), 1.0 / abs(WaveReadLaneAt(z, beside)), 1.0));
            bool nearer = and(((live >> beside) & 1) != 0, miss < best);
            twin = select(nearer, beside, twin);
            best = select(nearer, miss, best);
        }
    } else {
        float own = abs(mad(-other, 1.0 / z, 1.0));
        float3 miss = float3(WaveReadLaneAt(z, lane ^ 1), WaveReadLaneAt(z, lane ^ 2), WaveReadLaneAt(z, lane ^ 3));
        miss = abs(mad(-other, 1.0 / miss, 1.0));
        float best = min(min(miss.x, miss.y), miss.z);
        twin = and(own > best, 0.0250000004 < own) ? lane ^ (best == miss.z ? 3 : best == miss.y ? 2 : 1) : 32;
    }

    float4 fadeCb = asfloat(listCb[7]);
    float3 origin = asfloat(sceneCb[12].xyz);
    uint last = head >> 16;
    uint turns = 0;
    [loop]
    for (uint s = head & 65535; s <= last && turns < 4096; s++, turns++) {
        uint bits = listTex.Load(int4(group.xy, s + 1, 0)).x;
        [loop]
        while (bits != 0) {
            uint lamp = firstbitlow(bits) + (s << 5);
            bits = bits & (bits - 1);
            uint base = lamp << 9;
            uint place = lampBuf.Load(LAMP(base + 84));
            [branch]
            if ((place & 511) == 511)
                continue;

            uint4 w0 = lampBuf.Load4(LAMP(base));
            uint4 w1 = lampBuf.Load4(LAMP(base + 16));
            uint girth = lampBuf.Load(LAMP(base + 44));
            uint2 w2 = lampBuf.Load2(LAMP(base + 56));
            uint2 w3 = lampBuf.Load2(LAMP(base + 136));
            uint type = w1.z >> 30;
            uint planes = w2.y >> 24;
            float radius = f16tof32(girth & 65535);
            float tube = f16tof32(girth >> 16);
            float range = f16tof32(w3.x >> 16);
            float3 lampPos = asfloat(w0.xyz);
            float3 axis = float3(f16tof32(w1.y & 65535), f16tof32(w1.y >> 16), f16tof32(w1.z & 65535));
            axis = mad(rsqrt(mad(axis.z, axis.z, mad(axis.x, axis.x, mad(axis.y, axis.y, 0.0)))), axis, 0.0);
            float3 to = lampPos - pos;
            float square = Dot(to, to);
            float3 way = Unit(to);
            float down = -Dot(to, axis);

            float clear = 1.0;
            [loop]
            for (uint i = 0; i < planes; i++) {
                float4 plane = asfloat(lampBuf.Load4(LAMP(base + 160 + (i << 5))));
                float t = saturate(mad(plane.z, -to.z, mad(plane.x, -to.x, plane.y * -to.y)) + plane.w);
                clear = (t * t) * clear;
            }
            clear = ((w1.z >> 27) & 1) != 0 ? 1.0 - clear : clear;

            float fade = 1.0;
            [branch]
            if (((w3.y >> 2) & 1) != 0 && planes != 0) {
                [branch]
                if (!(1.0 <= clear)) {
                    [loop]
                    for (uint i = 0; i < planes; i++) {
                        float4 plane = asfloat(lampBuf.Load4(LAMP(base + 144 + (i << 5))));
                        [branch]
                        if (!and(0.0 <= plane.w + mad(-lampPos.z, plane.z, mad(-lampPos.x, plane.x, -lampPos.y * plane.y)), (modes.z & 8) != 0)) {
                            float t = saturate((-Dot(Unit(plane.xyz), n) - fadeCb.z) * (1.0 / (fadeCb.w - fadeCb.z)));
                            fade = ((t * t) * fade) * (-2.0 * t + 3.0);
                        }
                    }
                }
            }

            float3 off = to;
            float far = square;
            [branch]
            if (type == 2) {
                float3 stem = mad(tube, axis, 0.0);
                float3 foot = mad(axis, -(tube * 0.5), lampPos);
                float t = saturate(Dot(pos - foot, stem) * (1.0 / Dot(stem, stem)));
                off = mad(t, stem, foot - pos);
                far = Dot(off, off);
            }
            float e = f16tof32(w0.w & 65535) * far;
            e = saturate(mad(-e, e, 1.0));
            float strength = ((e * e) * clear) * saturate(mad(far, f16tof32(w2.y & 65535), asfloat(w2.x)));
            [branch]
            if (type == 1) {
                uint swell = lampBuf.Load(LAMP(base + 68));
                uint skirt = lampBuf.Load(LAMP(base + 92));
                float3 side = mad(-axis, down, -to);
                float c = saturate(mad(saturate(-Dot(axis, way)), f16tof32(w1.w & 65535), f16tof32(w1.w >> 16)));
                float c2 = c * c;
                float t = saturate(max(0.0, down - f16tof32(skirt >> 16)) * f16tof32(skirt & 65535));
                float first = f16tof32(swell >> 16);
                float u = saturate(mad((t * t) * (f16tof32(swell & 65535) - first), mad(t, -2.0, 3.0), first) * Long(side));
                strength = ((strength * c) * mad(c2 * c2, mad(-c, c, mad(-c, c, 3.0)), mad(c, -c, c))) * mad(-(u * u), mad(u, -2.0, 3.0), 1.0);
            }

            float extent = select(type == 3, sqrt(mad(tube, tube, mad(radius, radius, 0.0))), select(type == 2, mad(tube, 0.5, radius), radius));
            bool wants = and(0.0 < strength * fade, or(Dot(n, to) > -extent, soft));
            uint map = (w1.x >> 9) & 511;
            bool bare = map == 511;
            float rest = 0.0;
            [branch]
            if (!bare && type == 1) {
                float2 ramp = asfloat(mapBuf.Load2(MAP(map * 136 + 128)));
                rest = saturate(mad(sqrt(square), ramp.x, ramp.y));
            }

            bool spread = false;
            float2 lit = select(wants, 1.0, 0.0);
            [branch]
            if (and(wants, 1.0 > rest)) {
                float facing = Dot(n, way);
                float2 open = 1.0;
                [branch]
                if (!bare) {
                    ask.axis = axis;
                    ask.type = type;
                    ask.away = 0.0 >= facing;
                    ask.size = select(glassy, 1.0, abs(facing));
                    float push = select(0.0 < saturate(facing), dent * (1.0 / max(0.03125, saturate(facing))), 0.0);
                    ask.back = select(glassy, 0.0, select(and(ask.away, turned), 0.075000003 + push, push));

                    uint4 r9 = listCb[9];
                    uint4 r10 = listCb[10];
                    uint2 maps = map;
                    float share = 0.0;
                    uint step = 1;
                    [branch]
                    if (r9.x == map || r10.x == map) {
                        uint4 row = r9.x == map ? r9 : r10;
                        float edge = Edge(row.y, pos, z);
                        float left = mad(edge, asfloat(row.z), 1.0);
                        [branch]
                        if (WaveActiveAnyTrue(1.0 > left)) {
                            maps.x = row.y;
                            [branch]
                            if (WaveActiveAnyTrue(!(0.00999999978 > left))) {
                                share = 0.0 - asfloat(row.z) * edge;
                                step = 0;
                            } else {
                                maps.y = row.y;
                            }
                        }
                    }
                    float2 before = 0.0;
                    [loop]
                    for (; step < 2; step++) {
                        float2 seen = Shade(ask, step == 0 ? maps.x : maps.y, spread);
                        before = step == 0 ? seen : before;
                        open = seen;
                    }
                    open = mad(before - open, share, open);
                }

                float2 touch = 1.0;
                [branch]
                if (and((w1.z & 0x10000) != 0, or(bare, !(0.03125 > open.x)))) {
                    uint image = WaveActiveAnyTrue(faded) ? listCb[33].w : listCb[33].z;
                    float3 toward = to;
                    [branch]
                    if (type == 2)
                        toward = mad(Bound(Dot(pos - lampPos, axis), tube * -0.5, tube * 0.5), axis, to);
                    float span = mad(toward.z, toward.z, mad(toward.y, toward.y, toward.x * toward.x));
                    float room = max(0.0, sqrt(span) - f16tof32((place >> 17) & 65535));
                    [branch]
                    if (0.0 < room) {
                        float2 bounds = asfloat(viewBuf.Load2(VIEW(240)));
                        float2 look = asfloat(viewBuf.Load2(VIEW(252)));
                        float3 more = asfloat(viewBuf.Load3(VIEW(272)));
                        float dim = mad(-0.00392156886, float(lampBuf.Load(LAMP(base + 96)) >> 24), 1.0);
                        float reach = select(bare, Bound(bounds.x * z, 0.0, bounds.y), mad(mad(4.5, saturate(0.0500000007 * (-10.0 + z)), 1.5 - bounds.x), dim, bounds.x));
                        float3 aim = type == 2 ? Unit(toward) : way;
                        float3 end = mad(toward * rsqrt(span), min(reach, room), start);
                        float grip = saturate(20.0 * max(0.0, Dot(n, aim)));

                        float4 c0 = asfloat(sceneCb[22]);
                        float4 c1 = asfloat(sceneCb[23]);
                        float4 c2 = asfloat(sceneCb[24]);
                        float4 c3 = asfloat(sceneCb[25]);
                        float4 stop = c3 + mad(c2, end.z, mad(c1, end.y, c0 * end.x));
                        float2 go = c3.zw + mad(c2.zw, start.z, mad(c1.zw, start.y, c0.zw * start.x));
                        float per = 1.0 / stop.w;
                        float perGo = 1.0 / go.y;
                        float2 uv = eye.size.zw * centre;
                        float3 run = float3(mad((stop.x + stop.w) * 0.5, per, -uv.x), mad((-stop.y + stop.w) * 0.5, per, -uv.y), mad(-go.x, perGo, stop.z * per));
                        float2 wideStep = eye.size.xy * (STRIDE[0] * run.xy);
                        float3 walk = mad(STRIDE[0] * run, rsqrt(mad(wideStep.x, wideStep.x, wideStep.y * wideStep.y)), float3(uv, go.x * perGo));
                        float ahead = mad(stop.z, per, -walk.z);
                        float bulk = select(Among(0x600000, kind), 20.0, 1.0);
                        float thick = max(abs(ahead), (walk.z - ahead) * mad(mad(bulk, -more.z, more.y), dim, more.z * bulk));

                        float next = float((tick + 1) & 63);
                        float2 grains;
                        grains.x = frac(52.9829178 * frac(mad(0.0671105608, mad(5.58823776, next, centre.x), 0.00583714992 * mad(5.58823776, next, centre.y))));
                        grains.y = frac(GOLDEN + grains.x);

                        Texture2D<float4> t = ResourceDescriptorHeap[min((image << 5) >> 5, LAST_VIEW)];
                        uint wide, high;
                        t.GetDimensions(wide, high);
                        float2 nudge = float2(0.001953125 / float(max(wide, 1)), 0.001953125 / float(max(high, 1)));
                        float2 pass = 1.0;
                        float2 ending = 1.0;
                        [unroll]
                        for (uint i = 0; i < 6; i++) {
                            float3 leg = STRIDE[i] * run;
                            float slab = STRIDE[i] * thick;
                            float2 seen = float2(t.SampleLevel(edgeSamp, mad(grains.x, leg.xy, walk.xy) + nudge, 0.0).x, t.SampleLevel(edgeSamp, mad(grains.y, leg.xy, walk.xy) + nudge, 0.0).x);
                            float2 here;
                            here.x = i < 3 ? mad(STRIDE[i], thick, mad(leg.z, grains.x, walk.z)) : mad(leg.z, grains.x, slab) + walk.z;
                            here.y = mad(grains.y, leg.z, mad(STRIDE[i], thick, walk.z));
                            float2 clearer = select(abs(here - abs(seen)) < slab, 1.0 - select(0.0 > seen, look.x, more.x), 1.0);
                            if (i < 5) {
                                pass = pass * clearer;
                                walk = mad(STRIDE[i], run, walk);
                            } else {
                                ending = clearer;
                            }
                        }
                        float2 mild = mad(mad(pass, ending, -1.0), grip, 1.0);
                        mild = saturate(mad(mad(pass, ending, -mild), saturate(look.y * z), mild));
                        touch = mad(-1.0 + mild, saturate(13.333333 * room), 1.0);
                    }
                }
                lit = touch * open;
            }

            float total = lit.x * fade;
            bool counts = uint(mad(total, scale, 0.5)) != 0;
            float2 whole = saturate(select(wants, rest, 0.0) + float2(total, lit.y));
            uint code = uint(mad(whole.x, scale, 0.5));
            uint ownCode = uint(mad(whole.y, scale, 0.5));

            bool listed = false;
            [branch]
            if (WaveActiveAnyTrue(and(counts, range * range > square))) {
                listed = (w3.y & 1) == 0;
                [branch]
                if (!listed && (w1.z & 0x10000000) != 0) {
                    float3 here = pos - origin;
                    float3 low = WaveActiveMin(select(and(counts, wants), here, 1e30));
                    float3 high = WaveActiveMax(select(and(counts, wants), here, -1e30));
                    listed = Boxed(low, high, lampPos - origin, lampBuf.Load(LAMP(base + 508)), min(listCb[6].x, 256), lane);
                }
            }

            bool same = !WaveActiveAnyTrue(!(WaveReadLaneFirst(code) == code)) && !WaveActiveAnyTrue(!(WaveReadLaneFirst(whole.y) == whole.y));
            float sum = WaveActiveSum(whole.x);
            float squares = WaveActiveSum(whole.x * whole.x);
            uint count = WaveActiveCountBits(true);
            uint spreads = WaveActiveCountBits(spread);
            uint value = 0;
            [branch]
            if (lane == 0) {
                int2 tile = asint(placeBuf.Load2(PLACE((place & 511) << 3)));
                tile = tile / 8 + int2(group.xy);
                float per = 1.0 / float(count & 255);
                float mean = sum * per;
                bool plain = or(asfloat(countBuf.Load(COUNT(12))) >= mad(-mean, mean, squares * per), and(same, code == ownCode));
                bool many = listCb[5].z <= spreads;
                [branch]
                if (!plain) {
                    uint index;
                    countBuf.InterlockedAdd(COUNT(0), 1, index);
                    [branch]
                    if (listCb[5].y > index) {
                        countBuf.InterlockedMax(COUNT(4), index);
                        value = 256 + index;
                        [branch]
                        if (many) {
                            uint slot;
                            countBuf.InterlockedAdd(COUNT(16), 1, slot);
                            spreadBuf.Store3(SPREAD(slot * 12), uint3(((uint(tile.y) << 14) & 0xffc000) | (uint(tile.x) & 16383) | 0x2000000, (group.y << 16) | group.x, 0));
                        }
                    } else {
                        plain = true;
                    }
                }
                if (plain) {
                    value = uint(mad(mean, scale, 0.5));
                    many = false;
                }
                tileOut[tile] = asfloat(value).xxxx;
                [branch]
                if (listed) {
                    uint slot;
                    countBuf.InterlockedAdd(COUNT(20), 1, slot);
                    litBuf.Store2(LIT(slot * 8), uint2(value, ((group.y << 11) | group.x) | (lamp << 22) | (many ? 0x80000000 : 0)));
                }
            }
            value = WaveReadLaneFirst(value);
            [branch]
            if (value >= 256) {
                uint index = value - 256;
                uint columns = listCb[5].x;
                uint rank = index / columns;
                uint2 corner = uint2((index - rank * columns) * (coarse ? 4 : 8), rank << 3);
                uint pair = WaveReadLaneAt(code, twin & 31);
                pair = select(twin < 32, pair, ownCode);
                corner.y = corner.y + (lane >> 2);
                [branch]
                if (coarse) {
                    float both = asfloat(odd == 0 ? (pair << 4) | code : (code << 4) | pair);
                    corner.x = corner.x + (lane & 3);
                    codeOut[corner] = both;
                    copyOut[corner] = both;
                } else {
                    corner.x = corner.x + ((lane & 3) << 1);
                    codeOut[corner] = asfloat(code);
                    copyOut[corner] = asfloat(code);
                    corner.x = corner.x | 1;
                    codeOut[corner] = asfloat(pair);
                    copyOut[corner] = asfloat(pair);
                }
            }
        }
    }
}
