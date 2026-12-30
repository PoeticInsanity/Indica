// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer RuleCb : register(b128, space1) { uint4 ruleCb[4096]; };
cbuffer SceneCb : register(b129, space1) { uint4 sceneCb[4096]; };
#if BARE
cbuffer CloudCb : register(b130, space1) { uint4 cloudCb[4096]; };
#else
cbuffer WaterCb : register(b130, space1) { uint4 waterCb[4096]; };
#endif
cbuffer SkinCb : register(b131, space1) { uint4 skinCb[4096]; };
cbuffer PlaceCb : register(b132, space1) { uint4 placeCb[4096]; };
cbuffer BasinCb : register(b133, space1) { uint4 basinCb[4096]; };
cbuffer ListCb : register(b134, space1) { uint4 listCb[4096]; };

ByteAddressBuffer frameBuf : register(t128, space1);
ByteAddressBuffer sunBuf : register(t129, space1);
ByteAddressBuffer viewBuf : register(t130, space1);
ByteAddressBuffer skyBuf : register(t131, space1);
ByteAddressBuffer mapBuf : register(t132, space1);

ByteAddressBuffer lookBuf : register(t0, space4);
ByteAddressBuffer axisBuf : register(t1, space4);
ByteAddressBuffer ditherBuf : register(t2, space4);
ByteAddressBuffer pieceBuf : register(t3, space4);
ByteAddressBuffer listBuf : register(t4, space4);
Texture2D<float4> mapTex : register(t5, space4);
Texture2D<uint4> markTex : register(t6, space4);
Texture2D<float4> halfDepthTex : register(t7, space4);
Texture2D<float4> depthTex : register(t8, space4);
Texture2D<float4> farFogTex : register(t9, space4);
Texture2D<float4> farTintTex : register(t10, space4);
Texture2D<float4> stainTex : register(t11, space4);
Texture2D<float4> nearestTex : register(t12, space4);
Texture2D<float4> hairDepthTex : register(t13, space4);
Texture2D<float4> nearTintTex : register(t14, space4);
Texture2D<float4> cloudTex : register(t15, space4);
Texture2D<float4> boundsTex : register(t16, space4);
Texture2DArray<float4> noiseTex : register(t17, space4);
Texture2D<float4> nearFogTex : register(t18, space4);
Texture2D<float4> softTex : register(t19, space4);
Buffer<uint> wetBuf : register(t20, space4);
Texture2D<float4> grainTex : register(t21, space4);
Texture2D<uint4> openTex : register(t22, space4);
Texture2D<float4> kindTex : register(t23, space4);
Texture2D<float4> thinTex : register(t24, space4);
Texture2D<float4> coatTex : register(t25, space4);
Texture2D<float4> pieceTex : register(t26, space4);
Texture2D<float4> normalTex : register(t27, space4);
Texture2D<float4> strandTex : register(t28, space4);

RWBuffer<uint> tileBuf : register(u0, space4);
RWTexture2D<float4> tintOut : register(u1, space4);
RWTexture2D<float4> shadeOut : register(u2, space4);

SamplerState wrapSamp : register(s0, space0);
SamplerState softSamp : register(s1, space0);
#if BARE
SamplerState edgeSamp : register(s2, space0);
#else
SamplerState nearSamp : register(s2, space0);
SamplerComparisonState mapSamp : register(s3, space0);
SamplerState edgeSamp : register(s4, space0);
#endif

#define LAST_TEXEL 134217727
#define LAST_VIEW 606782
#define LEAST 9.99999975e-05
#define VAGUE 16384
#if STAINED
#define Mad(a, b, c) ((a) * (b) + (c))
#else
#define Mad mad
#endif

#define FRAME(o) (((ud[2].x << 2) & 12) + (o))
#define SUN(o) ((ud[2].x & 12) + (o))
#define VIEW(o) (((ud[2].x >> 2) & 12) + (o))
#define SKY(o) (((ud[2].x >> 4) & 12) + (o))
#define MAP(o) (((ud[2].x >> 6) & 12) + (o))
#define LOOK(o) (((ud[2].x >> 28) & 12) + (o))
#define AXIS(o) (((ud[2].x >> 26) & 12) + (o))
#define DITHER(o) (((ud[2].x >> 24) & 12) + (o))
#define PIECE(o) (((ud[2].x >> 22) & 12) + (o))
#define LIST(o) (((ud[2].x >> 20) & 12) + (o))

static const float REACH[12] = { 0.0441941731, 0.0950907245, 0.157517999, 0.229639664, 0.310293138, 0.398655891, 0.494105875, 0.596151292, 0.704390585, 0.818487585, 0.938155591, 1.06314647 };
static const float SHARE[12] = { 0.955805838, 0.904909253, 0.842481971, 0.770360351, 0.689706862, 0.601344109, 0.505894125, 0.403848708, 0.295609415, 0.181512415, 0.0618444085, -0.063146472 };
static const float EDGE[13] = { 0.0009765625, 0.00195312488, 0.00904224627, 0.0248119198, 0.052734375, 0.0962818339, 0.158926517, 0.24414061, 0.35539636, 0.49616611, 0.669921935, 0.880135894, 1.13028038 };
static const float2 TURN[12] = {
    float2(0.258819073, 0.965925813), float2(0.707106888, 0.70710665), float2(0.965925813, 0.258819163), float2(-0.258819431, 0.965925694),
    float2(0.707106829, -0.707106769), float2(-0.965925694, 0.258819491), float2(0.96592629, 0.258817255), float2(0.707106531, 0.707107067),
    float2(0.258819818, 0.965925634), float2(0.965926647, -0.258816004), float2(-0.707105637, 0.707107961), float2(0.258819222, -0.965925753)
};
static const bool ACROSS[12] = { false, true, false, true, false, true, true, false, true, false, true, false };

static const uint SHINES = 0x28600060;
static const uint THIN = 0x101C189C;
static const uint HAIR = 0x01800010;
static const uint COATED = 0x20600000;
static const uint FLAT = 0x20680000;

#if STAINED
static const float BAND[7] = { 0.0009765625, 0.015625, 0.0723379403, 0.198495358, 0.42187497, 0.770254731, 1.27141225 };
static const float AWAY[6] = { 0.125, 0.268957138, 0.445528179, 0.649519026, 0.877641559, 1.1275692 };
static const float2 LEAN[6] = {
    float2(-0.50000006, 0.866025388), float2(-3.37766238e-07, 1.0), float2(0.866025269, 0.500000238),
    float2(0.866025031, -0.500000715), float2(5.9624405e-08, -1.0), float2(0.500000775, 0.866024971)
};
static const bool OVER[6] = { true, false, false, false, false, true };

groupshared uint stained[4];
#endif
groupshared uint behind[4];

bool Among(uint kinds, uint kind) { return ((kinds >> kind) & 1) != 0; }

float4 Rule(uint row) { return asfloat(ruleCb[row]); }
float4 Map(uint at) { return asfloat(mapBuf.Load4(MAP(at))); }
float3 Map3(uint at) { return asfloat(mapBuf.Load3(MAP(at))); }
#if BARE
float4 Cloud(uint row) { return asfloat(cloudCb[row]); }
#else
float4 Cloud(uint row) { return Map(row * 16); }
#endif
float Pick(float4 v, uint i) { return select(i == 3, v.w, select(i == 2, v.z, select(i == 1, v.y, v.x))); }

float3 Unit(float3 v)
{
    float k = rsqrt(Mad(v.z, v.z, Mad(v.x, v.x, v.y * v.y)));
    return select(or(v == 0.0, k == 0.0), 0.0, v * k);
}

float3 Normal(float3 p)
{
    uint low = uint(255.0 * p.y) << 8 | uint(255.0 * p.x);
    float a = Mad(0.000488400517, float(4095 & low), -1.0);
    float b = Mad(0.000488400517, float((((uint(255.0 * p.z) << 16) | low) >> 12) & 4095), -1.0);
    float3 n = float3(a, b, (1.0 - abs(a)) - abs(b));
    float fold = saturate(-n.z);
    n.x = select(0.0 <= a, -fold, fold) + a;
    n.y = select(0.0 <= b, -fold, fold) + b;
    return n * rsqrt(Mad(n.z, n.z, Mad(n.x, n.x, n.y * n.y)));
}

float3 Coat(float3 n, int3 at, uint cell, bool fur, float2 lie, bool mixed, out float through)
{
    float4 strand = strandTex.Load(at);
    float4 coat = coatTex.Load(at);
    float3 top = n;
    through = fur ? 0.0 : strand.w;
    [branch]
    if (fur) {
        uint high = uint(255.0 * strand.y);
        uint entry = ((high << 8) & 1792) | uint(255.0 * strand.x);
        [branch]
        if (entry != 2047) {
            float3 a = asfloat(axisBuf.Load3(AXIS(entry * 32)));
            float3 b = asfloat(axisBuf.Load3(AXIS(entry * 32 + 12)));
            float3 along = Unit(Mad(b, -Mad(a.z, b.z, Mad(a.x, b.x, a.y * b.y)), a));
            float3 beside = Unit(float3(Mad(b.z, a.y, -(b.y * a.z)), Mad(b.x, a.z, -(b.z * a.x)), Mad(b.y, a.x, -(b.x * a.y))));
            float4 grain = asfloat(skinCb[3]);
            float strength = (high & 8) == 0 ? strand.z : 0.0;
            [branch]
            if (0.0196078438 < strength) {
                float2 lean = Mad(lie, 2.0, -1.0);
                float3 curl = asfloat(skinCb[5].xyz);
                float3 h = Mad(beside, lean.y, along * lean.x);
                float3 to = Mad(-h, rsqrt(Mad(h.z, h.z, Mad(h.x, h.x, h.y * h.y))), -b);
                float power = log2(saturate(curl.x * sqrt(Mad(lean.x, lean.x, lean.y * lean.y))));
                float share = exp2(or(curl.z == 0.0, power == 0.0) ? 0.0 : curl.z * power);
                float3 m = Mad(-share, curl.y * to, Mad(curl.y, to, b));
                top = Unit(Mad(Mad(m, rsqrt(Mad(m.z, m.z, Mad(m.x, m.x, m.y * m.y))), -n), strength, n));
            }
            [branch]
            if (1.0 > strand.z) {
                float2 d = grain.z * Mad(grainTex.SampleLevel(wrapSamp, grain.w * lie, 0.0).xy, 2.0, -1.0);
                n = Unit(Mad(Mad(d.x, along, d.y * beside), 1.0 - strand.z, n));
            }
        }
    } else {
        mixed = mixed && ((wetBuf[min(cell >> 5, LAST_TEXEL)] >> (cell & 31)) & 1) != 0;
    }
    float share = 1.0 - coat.w;
    return mixed ? Unit(Mad(share, Unit(Mad(Normal(coat.xyz) - n, share, n)) - top, top)) : top;
}

#if STAINED
float3 Drip(bool under, float3 stain, uint i, float area)
{
    float part = saturate(-BAND[i] + min(BAND[i + 1], area));
    return select(under, part * stain, part);
}
#endif

float2 Way(float2 turn, bool across, float2 along, float2 beside)
{
    return across ? float2(Mad(turn.x, beside.x, -(turn.y * along.x)), Mad(-turn.x, along.y, -(turn.y * beside.y)))
                  : float2(Mad(turn.x, along.x, -(turn.y * beside.x)), Mad(turn.x, beside.y, turn.y * along.y));
}

float2 Nudge(Texture2D<float4> t)
{
    uint w, h;
    t.GetDimensions(w, h);
    return float2(0.001953125 / float(max(w, 1)), 0.001953125 / float(max(h, 1)));
}

struct Walk
{
    float3 at;
    float3 step;
    float2 nudge;
    float grain;
    float grow;
    float stride;
    float radius;
    float limit;
    float thick;
    float back;
    float backOpen;
    float front;
    float later;
    float far;
    uint view;
    bool ball;
};

float Slab(Walk w, float s, float z, float frontOpen)
{
    bool leaf = 0.0 > s;
    s = abs(s);
    bool hit = and(w.limit - z < select(leaf, w.back, w.thick) * (w.limit - s), !(s < z));
    return select(hit, select(leaf, w.backOpen, frontOpen), 1.0);
}

float Ball(Walk w, float s, float z, float stride, float frontOpen)
{
    bool leaf = 0.0 > s;
    bool hit = abs(Mad(w.radius, stride, z) - abs(s)) < w.radius * stride;
    return select(hit, select(leaf, w.backOpen, frontOpen), 1.0);
}

float Seen(Walk w, float s, float z, float stride, float frontOpen)
{
    [branch]
    if (w.ball)
        return Ball(w, s, z, stride, frontOpen);
    return Slab(w, s, z, frontOpen);
}

float Look(Walk w, float2 at)
{
    Texture2D<float4> t = ResourceDescriptorHeap[w.view];
    return t.SampleLevel(edgeSamp, at + w.nudge, 0.0).x;
}

void Next(inout Walk w)
{
    w.at = w.at + w.step;
    w.step = w.step * w.grow;
    w.stride = w.stride * w.grow;
}

#if CHECKERED
[numthreads(128, 1, 1)]
#else
[numthreads(256, 1, 1)]
#endif
void main(uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    uint word = tileBuf[min(listBuf.Load(LIST((listCb[0].x & 31) << 3)) + group.x + ud[1].w, LAST_TEXEL)];
#ifdef COROQ_CUT_WIDE_TILES
    uint2 tile = uint2(word & 255, (word >> 8) & 255);
#else
    uint2 tile = uint2(word & 511, (word >> 9) & 255);
#endif
    uint flags = word >> 16;
#if CHECKERED
    uint2 pixel = uint2((tile.x << 4) + ((index & 7) << 1), (tile.y << 4) + (index >> 3));
    pixel.x = pixel.x | ((frameBuf.Load(FRAME(1520)) + pixel.y) & 1);
#else
    uint2 pixel = (tile << 4) + uint2((index & 7) | ((index >> 2) & 8), ((index >> 3) & 3) | ((index >> 6) << 2));
#endif
    int3 at = int3(pixel, 0);

    float4 size = asfloat(viewBuf.Load4(VIEW(68)));
    float4 lens = asfloat(viewBuf.Load4(VIEW(8)));
    float3 sun = asfloat(sunBuf.Load3(SUN(272)));
    uint mark = markTex.Load(at).y;
    float kindRaw = kindTex.Load(at).w;
    float4 packed = normalTex.Load(at);
    float4 piece = pieceTex.Load(at);
    float depth = depthTex.Load(at).x;
    float noise = noiseTex.Load(int4(pixel & 63, 0, 0)).x;
    float4 thin = thinTex.Load(at);
    float soft = softTex.Load(at).x;
    uint cell = uint(size.x) * pixel.y + pixel.x;
    uint dither = ditherBuf.Load(DITHER((cell >> 5) << 2));

    uint kind = uint(255.0 * kindRaw) & 31;
    float3 n = Normal(packed.yzw);

    bool inside = and(size.x > float(pixel.x), size.y > float(pixel.y));
    bool coated = Among(COATED, kind);
    float through = select(kind == 27, 0.0666666701 * float((uint(255.0 * thin.w) >> 4) & 15), select(Among(THIN | 0x60, kind), thin.w, 0.0));
    [branch]
    if (coated)
        n = Coat(n, at, cell, kind != 29, thin.yz, (uint(255.0 * piece.x) & 64) != 0, through);
    bool leafy = 0.0 < through;
    bool shines = or(Among(SHINES, kind), and(leafy, Among(THIN, kind)));
    bool lit = and(inside, and((mark & 7) != 7, or(shines, 0.0 <= 0.00999999978 + Mad(-n.z, sun.z, Mad(n.x, -sun.x, -(sun.y * n.y))))));
    bool wide = (ruleCb[15].w & 32) != 0;
    bool vague = false;
    bool go = false;
    float shade = 0.0;
    float facing = 0.0;
    float z = 0.0;
    float2 aim = 0.0;
    float3 tint = 0.0;
    Walk w = (Walk)0;

    uint tick = 0;
    uint2 shift = 0;
    uint2 border = 0;
    uint look = 0;
    uint c = 0;
    bool mapped = false;
    bool away = false;
    bool covered = false;
    float zMap = 0.0;
    float grain = 0.0;
    float sine = 0.0;
    float cosine = 0.0;
    float fade = 1.0;
    float deepen = 0.0;
    float grid = 0.0;
    float ref = 0.0;
    float slack = 0.0;
    float ease = 0.0;
    float ring = 0.0;
    float p = 1.0;
    float2 uv = 0.0;
    float2 place = 0.0;
    float2 bounds = 0.0;
    float3 toward = 0.0;
    float3 open3 = 0.0;
    float3 stain = 0.0;
    float4 texel = 0.0;
    float4 rims = 0.0;

    [branch]
    if (lit) {
        tick = frameBuf.Load(FRAME(1520));
        shift = frameBuf.Load2(FRAME(1532));
#if !BARE
        float unit = asfloat(frameBuf.Load(FRAME(308)));
        bool whole = asfloat(frameBuf.Load(FRAME(1324))) == 1.0;
        float3 m0 = Map3(0);
        float3 m1 = Map3(16);
        float4 m2 = Map(32);
        mapped = mapBuf.Load(MAP(60)) != 0;
        float dimness = asfloat(mapBuf.Load(MAP(76)));
        float3 soften = Map3(80);
        float4 radii = Map(96);
        float4 slacks = Map(112);
        border = mapBuf.Load2(MAP(136));
        float3 s0 = Map3(144);
        float3 s1 = Map3(160);
        float3 s2 = Map3(176);
        float3 s3 = Map3(192);
        float3 o0 = Map3(208);
        float3 o1 = Map3(224);
        float3 o2 = Map3(240);
        float3 o3 = Map3(256);
        float4 grids = Map(272);
        float4 slopes = Map(288);
        float4 tops = Map(304);
        texel = Map(336);
        bool tall = mapBuf.Load(MAP(452)) != 0;
        float2 nudgeNear = Nudge(nearestTex);
        float2 nudgeBounds = Nudge(boundsTex);
#endif

        uv = size.zw * (0.5 + float2(pixel));
        p = Rule(0).w * (Rule(4).x + Mad(uv.x, 2.0, -1.0));
        float q = Rule(1).w * (Rule(4).y + Mad(uv.y, -2.0, 1.0));
        float3 ray = Mad(Rule(1).xyz, q, Rule(0).xyz * p) - Rule(2).xyz;
        z = lens.x * (1.0 / ((lens.y + 1.0) - abs(depth)));
        toward = select(ray == 0.0, 0.0, z * ray);
        zMap = z;
        [branch]
        if (and(Among(HAIR, kind), 1.0 - packed.x == 0.0))
            zMap = lens.x * (1.0 / ((lens.y + 1.0) - hairDepthTex.Load(at).x));
        float3 pos = Mad(zMap, ray, Rule(3).xyz);

        grain = frac(Mad(0.618034005, float(tick & 63), noise));
#if !BARE
        float angle = (grain - round(grain)) * 6.28318548;
        sine = sin(angle);
        cosine = cos(angle);
#endif

        bool cloudy = (flags & 8) != 0;
        bool over = false;
        float2 rim = 0.0;
        float3 veil = 0.0;
        float4 r2 = 0.0;
        float2 range = 0.0;
        [branch]
        if (cloudy) {
            float4 r0 = Cloud(33);
            float4 r1 = Cloud(34);
            r2 = Cloud(35);
            range = asfloat(skyBuf.Load2(SKY(580)));
            float2 sky = float2(r0.w + Mad(r0.z, pos.z, Mad(r0.y, pos.y, r0.x * pos.x)), r1.w + Mad(r1.z, pos.z, Mad(r1.y, pos.y, r1.x * pos.x)));
            rim = abs(Mad(sky, 2.0, -1.0));
            over = and(rim.x <= 1.0, rim.y <= 1.0);
            veil = select(over, cloudTex.SampleLevel(softSamp, sky, 1.0).xyz, 0.0);
        }

        [branch]
        if (and(leafy, (mark & 7) == 0)) {
            uint id = uint(255.0 * piece.w) << 8 | uint(255.0 * piece.z);
            look = lookBuf.Load(LOOK((pieceBuf.Load(PIECE(id * 48 + 12)) >> 16) * 32 + 24));
        }

        facing = Mad(sun.z, n.z, Mad(sun.x, n.x, sun.y * n.y));
        away = 0.0 < facing;
        tint = 1.0;

#if BARE
        [branch]
        if (cloudy) {
            float thick = -1.44269502 * min(veil.z, max(0.0, Mad(veil.y, r2.w + Mad(r2.z, pos.z, Mad(r2.y, pos.y, r2.x * pos.x)), -veil.x)));
            float clear = saturate(exp2(thick) + range.y);
            p = Mad(range.x - clear, select(over, saturate(10.0 * (-0.899999976 + max(rim.x, rim.y))), 1.0), clear);
        } else {
            p = 1.0;
        }
        fade = select((ruleCb[17].z & 2) != 0, 1.0 - saturate(0.100000001 * (-75.0 + zMap)), 0.0);
        float turned = saturate(5.0 * facing);
        shade = select((look & 0x100000) != 0, saturate(Mad(-(turned * turned), -2.0 * turned + 3.0, 1.0)), 1.0);
        shade = select(LEAST < shade, shade * p, shade);
#else
        [branch]
        if (mapped) {
            float3 here = zMap * Mad(m2.xyz, ray.z, Mad(m1, ray.y, m0 * ray.x));
            float lean = select(coated, 0.0, unit * (Mad(piece.x, 5.75904179, -2.87952089) * abs(Mad(piece.x, 2.0, -1.0))));
            float tilt = Mad(-n.z, ray.z, Mad(n.x, -ray.x, -(n.y * ray.y))) * lean;
            float spread = Mad(1.5, abs(max(min(tilt, unit * -0.5), min(max(tilt, unit * -0.5), unit * 0.5))), select(kind != 6, min(abs(lean), unit * 0.5) * 0.5, 0.0));

            float margin = Mad(-m2.w, grain, 0.5);
            float3 p0 = Mad(s0, here, o0);
            float3 p1 = Mad(s1, here, o1);
            float3 p2 = Mad(s2, here, o2);
            float3 p3 = Mad(s3, here, o3);
            rims = max(abs(float4(p0.x, p1.x, p2.x, p3.x)), abs(float4(p0.y, p1.y, p2.y, p3.y)));
            [branch]
            if (tall)
                rims = max(5.00000048 * max(0.0, -0.400000006 + abs(-0.5 + float4(p0.z, p1.z, p2.z, p3.z))), rims);
            bool in0 = and(rims.x < Mad(radii.x, -texel.z, margin), or(whole, ((dither >> (cell & 31)) & 1) != 0));
            bool in1 = rims.y < Mad(radii.y, -texel.z, margin);
            bool in2 = rims.z < Mad(radii.z, -texel.z, margin);
            c = select(in0, 0u, select(in1, 1u, select(in2, 2u, 3u)));
            float3 spot = select(c == 3, p3, select(c == 2, p2, select(c == 1, p1, p0)));
            place = float2(0.5 + spot.x, 0.25 * ((0.5 + float(c)) + spot.y));
            grid = Pick(grids, c);
            deepen = Pick(float4(s0.z, s1.z, s2.z, s3.z), c);
            float push = min(Mad(saturate(facing + 1.0) * (1.0 / texel.x), Pick(slopes, c), grid), Pick(tops, c));
            bool grows = and(away, and(c == 0, (look & 0x300000) == 0x200000));
            float extra = Mad(7.0, 1.0 - abs(facing), 2.0);
            ref = Mad(-push, select(grows, extra + grain, grain), Mad(-((1.0 / Mad(float(c) + float(c), saturate(-0.0500000007 * (-35.0 + zMap)), 1.0)) * spread), deepen, spot.z) - select(grows, extra * grid, grid));

            open3.x = mapTex.SampleCmpLevelZero(mapSamp, float2(Mad(texel.z, sine + sine, place.x), Mad(texel.w, 0.5 * cosine, place.y)), ref);
            open3.y = mapTex.SampleCmpLevelZero(mapSamp, float2(Mad(texel.z, -cosine, place.x), Mad(texel.w, 0.25 * sine, place.y)), ref);
            open3.z = mapTex.SampleCmpLevelZero(mapSamp, float2(Mad(texel.z, 0.5 * sine, place.x), Mad(texel.w, -0.125 * cosine, place.y)), ref);
            covered = nearestTex.SampleLevel(nearSamp, place + nudgeNear, 0.0).x < ref;
            stain = stainTex.SampleLevel(softSamp, place, 0.0).xyz;
            bounds = boundsTex.SampleLevel(nearSamp, place + nudgeBounds, 0.0).xy;

            [branch]
            if (cloudy) {
                float thick = -1.44269502 * min(veil.z, max(0.0, Mad(veil.y, r2.w + Mad(r2.z, pos.z, Mad(r2.y, pos.y, r2.x * pos.x)), -veil.x)));
                float clear = saturate(exp2(thick) + range.y);
                p = Mad(range.x - clear, select(over, saturate(10.0 * (-0.899999976 + max(rim.x, rim.y))), 1.0), clear);
            } else {
                p = 1.0;
            }

            float haze = saturate(1.33333337 * (1.0 - p));
            uint mode = waterCb[115].w;
            float deep = asfloat(waterCb[116].w) - (pos.z - asfloat(sceneCb[12].z));
            [branch]
            if (and((mode & 3) != 0, asfloat(waterCb[116].w) > pos.z - asfloat(sceneCb[12].z))) {
                float3 dim = asfloat(waterCb[115].xyz);
                float3 fog = asfloat(waterCb[116].xyz);
                [branch]
                if ((mode & 8) != 0) {
                    float4 far = asfloat(basinCb[0]);
                    float4 near = asfloat(basinCb[1]);
                    float2 flat = pos.xy - asfloat(sceneCb[12].xy);
                    float2 edge = saturate(abs(Mad(-0.5, near.zw, flat) - near.xy) * (1.0 / (near.zw * 0.5)));
                    float t = saturate(5.00000048 * (-0.800000012 + max(edge.x, edge.y)));
                    t = (t * t) * (-2.0 * t + 3.0);
                    float2 nearAt = float2((flat.x - near.x) * (1.0 / near.z), Mad(-(flat.y - near.y), 1.0 / near.w, 1.0));
                    float2 farAt = float2((flat.x - far.x) * (1.0 / far.z), Mad(-(flat.y - far.y), 1.0 / far.w, 1.0));
                    float4 dimNear = nearTintTex.SampleLevel(softSamp, nearAt, 0.0);
                    float4 dimFar = farTintTex.SampleLevel(softSamp, farAt, 0.0);
                    float4 fogNear = nearFogTex.SampleLevel(softSamp, nearAt, 0.0);
                    float4 fogFar = farFogTex.SampleLevel(softSamp, farAt, 0.0);
                    dimNear = Mad(t, dimFar - dimNear, dimNear);
                    fogNear = Mad(t, fogFar - fogNear, fogNear);
                    float3 dimmed = select(or(dimNear.xyz == 0.0, dimNear.w == 0.0), 0.0, dimNear.xyz * dimNear.w);
                    float3 fogged = fogNear.xyz * fogNear.w;
                    dim = select((mode & 32) != 0, dim * dimmed, dimmed);
                    fog = select((mode & 32) != 0, fog * fogged, fogged);
                }
                [branch]
                if ((mode & 16) != 0) {
                    float4 dimTo = asfloat(waterCb[112]);
                    float3 fogTo = asfloat(waterCb[113].xyz);
                    dim = Mad(dimTo.w, dimTo.xyz - dim, dim);
                    fog = Mad(dimTo.w, fogTo - fog, fog);
                }
                float3 most = max(fog, dim);
                float loss = -1.44269502 * ((most.y + most.x) + most.z);
                haze = max(haze, 1.0 - exp2(dimness * (loss * max(0.0, deep * (1.0 / max(LEAST, -m2.z))))));
            }
            slack = Mad(soften.y, saturate(haze), soften.x) * Pick(slacks, c);
            ease = select((mark & 8) == 0, soft, 1.0);
            ring = Mad(soften.z + -1.0, ease, 1.0) * Pick(radii, c);
#if STAINED
        }
    }

    if (index < 4)
        stained[index] = 0;
    GroupMemoryBarrierWithGroupSync();
    if (and(and(lit, mapped), any(stain != 1.0)))
        InterlockedOr(stained[index >> 6], shines ? 2 : 1);
    GroupMemoryBarrierWithGroupSync();
    bool dyed = (stained[index >> 6] & (shines ? 2 : 1)) != 0;

    [branch]
    if (lit) {
        [branch]
        if (mapped) {
#endif
            float sum = (open3.x + open3.y) + open3.z;
            float third = 0.333333343 * sum;
            bool apart = or(!(2.0 < (ref - bounds.x) * slack), ref > Mad(0.5, deepen, bounds.y));
            vague = !or(or(2.0 > ring, c == 3), and(ruleCb[18].y != 0, apart));
#if STAINED
            vague = or(dyed, vague);
            float3 dye = 1.0;
#else
            float3 dye = select(covered, stain, 1.0);
#endif
            shade = select(vague, 0.0, third);

            [branch]
            if (and(vague, or(LEAST <= third, !away))) {
                float2 ringAt = float2(ring * cosine, ring * sine);
                float2 along = float2(texel.z * ringAt.x, ringAt.x * (0.25 * texel.w));
                float2 beside = float2(texel.z * ringAt.y, ringAt.y * (0.25 * texel.w));
                float drop = (ring * (Mad(ease, 0.5, 0.5) * 2.0)) * grid;
                float2 nudge = Nudge(mapTex);
                float found[12];
                [unroll]
                for (uint i = 0; i < 12; i++) {
                    found[i] = mapTex.SampleLevel(nearSamp, Mad(REACH[i], Way(TURN[i], ACROSS[i], along, beside), place) + nudge, 0.0).x;
                }
#if STAINED
                float nearest[12];
                float3 drops[6];
                [branch]
                if (dyed) {
                    float2 nudgeNear = Nudge(nearestTex);
                    float2 nudgeStain = Nudge(stainTex);
                    [unroll]
                    for (uint i = 0; i < 12; i++)
                        nearest[i] = nearestTex.SampleLevel(nearSamp, Mad(REACH[i], Way(TURN[i], ACROSS[i], along, beside), place) + nudgeNear, 0.0).x;
                    [unroll]
                    for (uint j = 0; j < 6; j++)
                        drops[j] = stainTex.SampleLevel(nearSamp, Mad(AWAY[j], Way(LEAN[j], OVER[j], along, beside), place) + nudgeStain, 0.0).xyz;
                }
#endif
                bool shut[12];
                float total = 0.0;
                float depths = 0.0;
                [unroll]
                for (uint j = 0; j < 12; j++) {
                    shut[j] = Mad(-REACH[j], drop, ref) > found[j];
                    float share = select(shut[j], SHARE[j], 0.0);
                    total = share + total;
                    depths = Mad(share, found[j], depths);
                }
                float gap = select(or(0.0 < total, 0.0 > total), Mad(1.0 / max(9.99999975e-06, total), -depths, ref) * slack, 0.0);
                gap = max(0.03125, saturate(gap * (1.0 / ring)));
                float area = gap * gap;
                float free = select(away, EDGE[0], 0.000325520843 * sum);
                [unroll]
                for (uint k = 0; k < 12; k++)
                    free = select(shut[k], 0.0, saturate(-EDGE[k] + min(EDGE[k + 1], area))) + free;
                free = free * (1.0 / area);
                free = select(away, free * third, free);
                float squared = free * free;
                float bell = Mad(squared, Mad(free, -2.0, 3.0), -squared);
#if STAINED
                [branch]
                if (dyed) {
                    shade = Mad(bell * ease, saturate(3.0 * gap), squared);
                    bool under[12];
                    total = 0.0;
                    depths = 0.0;
                    [unroll]
                    for (uint i = 0; i < 12; i++) {
                        under[i] = Mad(-REACH[i], drop, ref) > nearest[i];
                        float share = select(under[i], SHARE[i], 0.0);
                        total = share + total;
                        depths = Mad(share, nearest[i], depths);
                    }
                    gap = select(or(0.0 < total, 0.0 > total), Mad(1.0 / max(9.99999975e-06, total), -depths, ref) * slack, 0.0);
                    gap = max(0.03125, saturate(gap * (1.0 / ring)));
                    area = gap * gap;
                    float3 edge = 1.0;
                    [branch]
                    if (covered) {
                        float3 near = stainTex.SampleLevel(softSamp, float2(Mad(texel.z, sine + sine, place.x), Mad(texel.w, 0.5 * cosine, place.y)), ref).xyz;
                        near = stainTex.SampleLevel(softSamp, float2(Mad(texel.z, -cosine, place.x), Mad(texel.w, 0.25 * sine, place.y)), ref).xyz + near;
                        near = near + stainTex.SampleLevel(softSamp, float2(Mad(texel.z, 0.5 * sine, place.x), Mad(texel.w, -0.125 * cosine, place.y)), ref).xyz;
                        edge = Mad(Mad(0.333333343, near, -1.0), third, 1.0);
                    }
                    dye = Mad(BAND[0], edge, Drip(under[0], drops[0], 0, area));
                    [unroll]
                    for (uint j = 1; j < 6; j++)
                        dye = dye + Drip(under[j], drops[j], j, area);
                    dye = dye * (1.0 / area);
                } else
#endif
                shade = Mad(saturate(3.0 * gap) * ease, bell, squared);
            }

            float most = min(1.0, min(min(rims.x, rims.y), rims.z));
            most = select(int(asfloat(border.y)) == 3, most, min(most, rims.w));
            float blend = saturate(Mad(most, 16.6666679, -7.0));
            blend = select(border.x != 0, blend * blend, 0.0);
            fade = select(border.x != 0, 1.0 - saturate(Mad(most, 16.6666679, -6.0)), 0.0);
            tint = saturate(blend + dye);
            shade = saturate(blend + shade);
            float turned = saturate(5.0 * facing);
            shade = select((look & 0x100000) != 0, saturate(Mad(-(turned * turned), -2.0 * turned + 3.0, 1.0)) * shade, shade);
            shade = select(LEAST < shade, shade * p, shade);
        }
#endif

        [branch]
        if (and(LEAST < shade, (flags & 8196) != 0)) {
            float hold;
            [branch]
            if ((ruleCb[17].z & 2) != 0) {
                hold = 0.00392156886 * float(openTex.Load(at).x & 255);
                hold = saturate(hold * hold);
            } else {
                float2 third = 0.333333343 * float2(shift + pixel);
                third = frac(third);
                uint turn = (tick + uint(int(Mad(9.0, third.y, 3.0 * third.x)))) % 9;
                float around = select(turn != 0, 0.100000001 * float((0x18476352u >> (28 & ((turn << 2) + 28))) & 15), 0.9);
                around = Mad(around, 0.5, -trunc(0.5 * around));
                around = (around - round(around)) * 6.28318548;
                float s = sin(around);
                float k = cos(around);
                float2 here = float2(pixel);
                uint x0 = uint(Mad(-1.04999995, k, here.x)) >> 1;
                uint x1 = uint(Mad(1.04999995, s, here.x)) >> 1;
                uint x2 = uint(Mad(1.04999995, k, here.x)) >> 1;
                uint y0 = uint(Mad(1.04999995, s, here.y)) >> 1;
                uint y1 = uint(Mad(1.04999995, k, here.y)) >> 1;
                uint y2 = uint(Mad(-1.04999995, s, here.y)) >> 1;
                float4 near = float4(halfDepthTex.Load(int3(x0, y0, 0)).x, halfDepthTex.Load(int3(x1, y1, 0)).x, halfDepthTex.Load(int3(x2, y2, 0)).x, halfDepthTex.Load(int3(x0, y2, 0)).x);
                uint4 seen = uint4(openTex.Load(int3(x0, y0, 0)).x, openTex.Load(int3(x1, y1, 0)).x, openTex.Load(int3(x2, y2, 0)).x, openTex.Load(int3(x0, y2, 0)).x);
                uint own = openTex.Load(int3(pixel >> 1, 0)).x;
                float4 counts = select(0.075000003 > abs(Mad(-abs(zMap), 1.0 / abs(near), 1.0)), 1.0, 0.0);
                float4 value = 0.00392156886 * float4(seen & 255);
                float total = ((counts.x + counts.y) + counts.z) + counts.w;
                float sum = Mad(value.w * value.w, counts.w, Mad(value.z * value.z, counts.z, Mad(value.x * value.x, counts.x, (value.y * value.y) * counts.y)));
                bool still = (((seen.x | seen.y) | (seen.z | seen.w) | own) & 8192) != 0;
                float mine = 0.00392156886 * float(own & 255);
                hold = select(total == 0.0, select(still, 0.0, mine * mine), sum * (1.0 / total));
#if BARE
                hold = select(still, hold, saturate(hold));
#else
                hold = select(still, hold, saturate(hold + fade));
#endif
            }
            shade = hold * shade;
        }

#if !BARE
        tint = Mad(Rule(5).z, 1.0 - tint, tint);
#endif
        go = LEAST < shade;

        [branch]
        if (go) {
            float blend = saturate(fade * -2.0 + 1.0);
            bool faded = blend != 0.0;
            bool held = (mark & 8) != 0;
            bool plain = or(faded, and(!held, (mark & 3) != 1));
            float4 r6 = Rule(6);
            float4 r7 = Rule(7);
            float4 r15 = Rule(15);
            float4 r16 = Rule(16);
            float4 r17 = Rule(17);
            float ramp = saturate((z - r16.x) * (1.0 / (r16.y - r16.x)));
            ramp = (ramp * ramp) * (-2.0 * ramp + 3.0);
            float reach = Mad(r7.x, blend, r6.x);
            float dark = Mad(r7.z, blend, r6.z);
            float back = Mad(r15.y, blend, r15.x);
            reach = max(z, select(plain, 2.5, 0.4)) * select(faded, Mad(r16.w - reach, ramp, reach), select(plain, reach, Rule(11).y));
            reach = select(faded, Mad(Mad(reach, Mad(0.649999976, blend, 1.0), -8.0), blend, 8.0), min(select(plain, 8.0, 0.2), reach));
            dark = sqrt(select(faded, Mad(r17.x - dark, ramp, dark), select(plain, dark, Rule(9).z)));
            back = select(faded, Mad(ramp, r16.z - back, back), select(plain, back, r15.z));
            uint bits = select(and(faded, blend > grain), ruleCb[15].w & 0xffffffef, ruleCb[15].w);
            w.thick = select(plain, Mad(r7.y, blend, r6.y), Rule(11).z);
            w.back = select((bits & 4) != 0, back, w.thick);
            w.backOpen = 1.0 - dark;
            w.front = select((bits & 4) != 0, select(held, 0.9, r17.y), dark);
            w.later = select((bits & 16) == 0, 1.0, 0.0) * w.front;
            w.far = select(and(plain, and((mark & 7) != 3, (mark & 7) != 4)), Rule(9).w, 0.0125);
            w.stride = 1.0 / select(plain, 32.0, 6.0);
            w.grow = select(plain, 1.25, 1.15);
            w.grain = grain;
            w.limit = Rule(3).w + 1.0;
            w.ball = (bits & 512) != 0;

            float3 start = Mad(r6.w, n * z, toward);
            [branch]
            if (or(or((mark & 64) != 0, !plain), and(leafy, and(!Among(FLAT, kind), (mark & 7) != 5)))) {
                float2 last = size.xy + -1.0;
                int dx = float(pixel.x) == last.x ? -1 : 1;
                int dy = float(pixel.y) == last.y ? -1 : 1;
                int2 most = int2(last);
                float right = depthTex.Load(int3(min(int(pixel.x) + dx, most.x), min(int(pixel.y), most.y), 0)).x;
                float below = depthTex.Load(int3(min(int(pixel.x), most.x), min(int(pixel.y) + dy, most.y), 0)).x;
                float4 l1 = asfloat(viewBuf.Load4(VIEW(24)));
                float3 l2 = asfloat(viewBuf.Load3(VIEW(40)));
                float x = Mad((float(pixel.x) + 0.5) * 2.0, size.z, -1.0);
                float y = Mad(-((float(pixel.y) + 0.5) * 2.0), size.w, 1.0);
                float x1 = Mad(float(dx) * 2.0, size.z, x);
                float y1 = Mad(-(float(dy) * 2.0), size.w, y);
                float zx = lens.x * (1.0 / ((lens.y + 1.0) - abs(right)));
                float zy = lens.x * (1.0 / ((lens.y + 1.0) - abs(below)));
                float3 u = float3(Mad(Mad(lens.z, x1, Mad(lens.w, y, l1.x)), zx, -toward.x), Mad(Mad(l1.y, x1, Mad(l1.z, y, l1.w)), zx, -toward.y), Mad(Mad(l2.x, x1, Mad(y, l2.y, l2.z)), zx, -toward.z));
                float3 v = float3(Mad(Mad(lens.z, x, Mad(lens.w, y1, l1.x)), zy, -toward.x), Mad(Mad(l1.y, x, Mad(l1.z, y1, l1.w)), zy, -toward.y), Mad(Mad(l2.x, x, Mad(y1, l2.y, l2.z)), zy, -toward.z));
                float3 g = float3(Mad(v.y, u.z, -(v.z * u.y)), Mad(v.z, u.x, -(v.x * u.z)), Mad(v.x, u.y, -(v.y * u.x)));
                float k = rsqrt(Mad(g.z, g.z, Mad(g.x, g.x, g.y * g.y)));
                k = select(k == 0.0, 0.0, k * select(dx != dy, -1.0, 1.0));
                g = k * g;
                g = g * rsqrt(Mad(g.z, g.z, Mad(g.x, g.x, g.y * g.y)));
                float bend = Mad(g.z, n.z, Mad(g.x, n.x, g.y * n.y));
                bend = bend * bend;
                start = Mad(saturate(Mad(-bend, bend, 1.0)) * Mad(0.00499999989, grain, 0.00499999989), g, start);
            }

            float3 end = start - sun * reach;
            float4 clip = Rule(34) + Mad(Rule(33), end.z, Mad(Rule(32), end.y, Rule(31) * end.x));
            float per = 1.0 / clip.w;
            aim = (float2(clip.x, -clip.y) + clip.w) * 0.5;
            float2 row = asfloat(sceneCb[25].zw) + Mad(asfloat(sceneCb[24].zw), start.z, Mad(asfloat(sceneCb[23].zw), start.y, asfloat(sceneCb[22].zw) * start.x));
            float perStart = 1.0 / row.y;
            float last = clip.z * per;
            w.step.xy = Mad(aim, per, -uv) * w.stride;
            w.step.z = Mad(perStart, -row.x, last) * w.stride;
            aim = aim * per;
            float2 wideStep = size.xy * w.step.xy;
            float inv = rsqrt(Mad(wideStep.x, wideStep.x, wideStep.y * wideStep.y));
            float head = ruleCb[18].z != 0 ? 2.0 : 1.0;
            w.at = Mad(w.step * head, inv, float3(uv, row.x * perStart));
            float left = last - w.at.z;
            w.radius = max(abs(left), w.at.z - left);
            w.view = min((placeCb[33].z << 5) >> 5, LAST_VIEW);
            Texture2D<float4> screenTex = ResourceDescriptorHeap[w.view];
            w.nudge = Nudge(screenTex);
        }
    }

    float open = 1.0;
    [branch]
    if (wide) {
        if (index < 4)
            behind[index] = 0;
        GroupMemoryBarrierWithGroupSync();
        uint side = shines ? 2 : 1;
        [branch]
        if (go) {
            for (uint i = 0; i < 4; i++) {
                open = Seen(w, Look(w, Mad(w.step.xy, w.grain, w.at.xy)), Mad(w.step.z, w.grain, w.at.z), w.stride, 1.0 - w.front) * open;
                Next(w);
            }
            if (0.0 > depthTex.SampleLevel(edgeSamp, Mad(aim - w.at.xy, w.grain, w.at.xy) + Nudge(depthTex), 0.0).x)
                InterlockedOr(behind[index >> 6], side);
        }
        GroupMemoryBarrierWithGroupSync();
        [branch]
        if (go && (behind[index >> 6] & side) != 0) {
            for (uint i = 0; i < 8; i++) {
                open = Seen(w, Look(w, Mad(w.step.xy, w.grain, w.at.xy)), Mad(w.step.z, w.grain, w.at.z), w.stride, 1.0 - 0.0 * w.front) * open;
                Next(w);
            }
        }
    } else if (go) {
        float found[12];
        float z[12];
        float wide[12];
        [unroll]
        for (uint i = 0; i < 12; i++) {
            float3 at = i == 11 ? Mad(w.grow * w.grain, w.step, w.step) + w.at : Mad(w.step, w.grain, w.at);
            found[i] = Look(w, at.xy);
            z[i] = at.z;
            wide[i] = w.stride;
            if (i < 10)
                Next(w);
            else
                w.stride = w.stride * w.grow;
        }
        [branch]
        if (w.ball) {
            [unroll]
            for (uint j = 0; j < 12; j++)
                open = Ball(w, found[j], z[j], wide[j], 1.0 - (j < 4 ? w.front : w.later)) * open;
        } else {
            [unroll]
            for (uint j = 0; j < 12; j++)
                open = Slab(w, found[j], z[j], 1.0 - (j < 4 ? w.front : w.later)) * open;
        }
    }

    [branch]
    if (go) {
        float kept = Mad(-1.0 + open, select(-0.0 > facing, 1.0, 0.0), 1.0);
        open = Mad(open - kept, saturate(w.far * z), kept);
        shade = saturate(open) * shade;
    }
    shade = select(lit, Mad(Rule(5).z, 1.0 - shade, shade), shade);
    if (inside) {
        shade = sqrt(shade);
        shadeOut[pixel] = shade;
        tintOut[pixel] = tint.xyzx;
#if CHECKERED
        pixel.x = pixel.x ^ 1;
        shadeOut[pixel] = shade;
        tintOut[pixel] = tint.xyzx;
#endif
    }
#if !BARE
    if (WaveActiveAnyTrue(vague) && WaveIsFirstLane()) {
        uint2 tiles = (uint2(size.xy) + 15) >> 4;
        InterlockedOr(tileBuf[min((tiles.x * tile.y + tile.x) + ((tiles.y * tiles.x) << 1), LAST_TEXEL)], VAGUE);
    }
#endif
}
