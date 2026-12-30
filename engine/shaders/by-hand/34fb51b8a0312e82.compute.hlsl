// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer GatherCb : register(b128, space1) { uint4 gatherCb[4096]; };
cbuffer SceneCb : register(b129, space1) { uint4 sceneCb[4096]; };
cbuffer CameraCb : register(b130, space1) { uint4 cameraCb[4096]; };
cbuffer PastCb : register(b131, space1) { uint4 pastCb[4096]; };

ByteAddressBuffer viewBuf : register(t128, space1);
ByteAddressBuffer pastExposureBuf : register(t129, space1);
ByteAddressBuffer exposureBuf : register(t130, space1);

Texture2D<float4> pastCoatTex : register(t0, space4);
Texture2D<float4> pastLightTex : register(t1, space4);
Texture2D<float4> pastGlossTex : register(t2, space4);
Texture2D<float4> toneTex : register(t3, space4);
Texture2D<float4> coarseTex : register(t4, space4);
Texture2D<float4> pastNormalTex : register(t5, space4);
Texture2D<uint4> holeTex : register(t6, space4);
Texture2D<uint4> kindTex : register(t7, space4);
Texture2D<float4> motionTex : register(t8, space4);
Texture2D<float4> depthTex : register(t9, space4);
Texture2D<float4> pastDepthTex : register(t10, space4);
Texture2D<float4> normalTex : register(t11, space4);
Texture2D<float4> glossTex : register(t12, space4);
Texture2D<float4> pastNoteTex : register(t13, space4);
Texture2D<uint4> openTex : register(t14, space4);
Texture2D<uint4> markTex : register(t15, space4);
Texture2D<uint4> pastDistanceTex : register(t16, space4);
Texture2D<float4> coatTex : register(t17, space4);
Texture2D<uint4> distanceTex : register(t18, space4);
Texture2D<float4> lightTex : register(t19, space4);

RWTexture2D<float4> glossPackedOut : register(u0, space4);
RWTexture2D<float4> glossOut : register(u1, space4);
RWTexture2D<float4> depthOut : register(u2, space4);
RWTexture2D<float4> normalOut : register(u3, space4);
RWTexture2D<float4> noteOut : register(u4, space4);
RWTexture2D<float4> coatPackedOut : register(u5, space4);
RWTexture2D<float4> coatKeptOut : register(u6, space4);
RWTexture2D<float4> coatOut : register(u7, space4);
RWTexture2D<float4> lightOut : register(u8, space4);
RWTexture2D<float4> lightPackedOut : register(u9, space4);
RWTexture2D<float4> distanceOut : register(u10, space4);

SamplerState nearSamp : register(s0, space0);
SamplerState softSamp : register(s1, space0);

#define NOTHING float4(0.0, 0.0, 0.0, 0.0)

uint Nudge(uint i) { return ((ud[1].z >> (i << 1)) & 3) << 2; }

#define VIEW(o) (Nudge(0) + (o))
#define PAST_EXPOSURE(o) (Nudge(1) + (o))
#define EXPOSURE(o) (Nudge(2) + (o))

float4 Gather(uint row) { return asfloat(gatherCb[row]); }
float4 Past(uint row) { return asfloat(pastCb[row]); }

struct Eye
{
    float4 a;
    float4 b;
    float3 c;
};

struct Four
{
    float4 r;
    float4 g;
    float4 b;
};

float3 Ray(Eye e, float x, float y)
{
    return float3(mad(e.a.z, x, mad(e.a.w, y, e.b.x)), mad(e.b.y, x, mad(e.b.z, y, e.b.w)), mad(e.c.x, x, mad(y, e.c.y, e.c.z)));
}

float3 Unfold(uint bits)
{
    float x = mad(0.000488400517, float(bits & 4095), -1.0);
    float y = mad(0.000488400517, float((bits >> 12) & 4095), -1.0);
    float z = (1.0 - abs(x)) - abs(y);
    float t = saturate(-z);
    y = (y >= 0.0 ? -t : t) + y;
    x = (x >= 0.0 ? -t : t) + x;
    float k = rsqrt(mad(z, z, mad(x, x, y * y)));
    return float3(x * k, y * k, k * z);
}

float3 Direction(float4 texel)
{
    return Unfold((uint(255.0 * texel.y) << 8 | uint(255.0 * texel.x)) | uint(255.0 * texel.z) << 16);
}

float Inverse(float x)
{
    uint bits = asuint(x);
    uint base = (252 - ((bits >> 23) & 255)) << 23;
    int m = int((bits & 8388607) | 8388608);
    int q = min(max(int((asuint(1.0 / x) & 2147483647) - base), 8388609), 16777216);
    q -= (((m * q) >> 11) * (q >> 11) + 16777216) >> 25;
    int left = (m * q) << 1;
    return asfloat(base + uint((q - (left > m ? 1 : 0)) + (left < -m ? 1 : 0)));
}

float Luma(float3 c) { return mad(0.0720999986, c.z, mad(0.212500006, c.x, 0.715399981 * c.y)); }

Four Around(Texture2D<float4> from, float2 corner)
{
    Four f;
    f.r = from.GatherRed(softSamp, corner);
    f.g = from.GatherGreen(softSamp, corner);
    f.b = from.GatherBlue(softSamp, corner);
    return f;
}

float Mix(float4 c, float4 w) { return mad(c.x, w.x, mad(c.y, w.y, mad(c.w, w.w, c.z * w.z))); }

float3 Blend(Four f, float4 w) { return float3(Mix(f.r, w), Mix(f.g, w), Mix(f.b, w)); }

float3 Times(float k, float3 c) { return select(or(k == 0.0, c == 0.0), 0.0, k * c); }

float Bend(float x) { return 1.0 < x ? sqrt(x) : x; }

float Follow(float past, float now, float amount)
{
    now = Bend(now);
    float x = mad(Bend(past) - now, amount, now);
    return 1.0 < x ? x * x : x;
}

float4 Packed(float3 c)
{
    c = min(max(c, 0.0), 65408.0);
    float e = asfloat(2139095040 & (125845504 + asuint(max(max(max(1.52587891e-05, c.x), c.y), c.z))));
    return asfloat((asuint(e + c.z) << 18 | ((asuint(e) << 4) + 268435456)) | asuint(e + c.y) << 9 | (511 & asuint(e + c.x))).xxxx;
}

float3 Spread(uint bits)
{
    return saturate(float3(0.0158730168 * float(bits & 63), 0.0322580636 * float((bits >> 6) & 31), 0.0322580636 * float((bits >> 11) & 31)));
}

#ifdef LOOKS_SHARED
#define LANES 32
#define EACH_ROUND 4

groupshared uint asking;
groupshared float4 askedNormal[LANES];
groupshared uint askedKind[LANES];

uint PlaceOf(uint mask, uint rank)
{
    uint place = 0;
    [unroll] for (uint wide = 16; wide != 0; wide >>= 1) {
        if (countbits(mask & ((1u << (place + wide)) - 1)) <= rank)
            place += wide;
    }
    return place;
}

#endif

#ifndef RESTED
#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
struct Nearby
{
    float3 now;
    float nowWeight;
    float3 light;
    float weight;
    float3 gloss;
    float glossWeight;
    float most;
    int2 best;
    bool hiderMoves;
};

float3 Bent(float3 c) { return select(1.0 < c, sqrt(c), c); }

float3 Sound(float3 c) { return min(max(c, 0.0), 65408.0); }

uint Kind(uint kinds)
{
    return (kinds & 3) == 1 ? 1 : (kinds & 7) == 2 ? 2 : (kinds & 64) != 0 || (kinds & 7) == 3 ? 3 : 0;
}

bool StandsStill(float3 pos, float2 from)
{
    float3 clip = Past(29).xyw + mad(Past(28).xyw, pos.z, mad(Past(27).xyw, pos.y, Past(26).xyw * pos.x));
    return 0.0 < clip.z && length(from - mad(clip.xy / clip.z, float2(0.5, -0.5), 0.5)) <= 0.002;
}

#ifdef HOLD
float DepthThen(float3 pos, float z, float2 from)
{
    float3 clip = Past(29).xyw + mad(Past(28).xyw, pos.z, mad(Past(27).xyw, pos.y, Past(26).xyw * pos.x));
    return clip.z <= 0.0 || length(from - mad(clip.xy / clip.z, float2(0.5, -0.5), 0.5)) <= 0.002 ? clip.z : z;
}
#endif

Nearby LookNearby(uint2 pixel, float4 screen, Eye eye, float2 push, float2 nudge, float exposure, float3 pos, float3 n, float z, uint kind, bool glossy, bool bare)
{
    Nearby by = (Nearby)0;
    bool holed = cameraCb[157].w != 0 && cameraCb[157].z != 0;
    int2 last = int2(screen.xy) - 1;
    float turn = 6.2831853 * frac(52.9829189 * frac(dot(float2(pixel), float2(0.06711056, 0.00583715))));
    uint looks = bare ? 16 : 8;
    for (uint i = 0; i < looks; i++) {
        float wide = sqrt((float(i) + 0.5) / float(looks));
        float2 way;
        sincos(mad(float(i), 2.39996323, turn), way.y, way.x);
        int2 spot = int2(round(mad(0.026 * screen.x * wide, way, float2(pixel))));
        if (any(spot < 0) || any(last < spot))
            continue;
        float depth = depthTex.Load(int3(spot, 0)).x;
        if (depth == 0.0 || (holed && holeTex.Load(int3(spot >> 4, 0)).x != 0))
            continue;
        float2 uv = screen.zw * (0.5 + float2(spot));
        float spotZ = eye.a.x / ((eye.a.y + 1.0) - depth);
        float3 spotPos = spotZ * Ray(eye, mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0));
        bool same = abs(dot(spotPos - pos, n)) <= 0.012 * z;
        bool hides = !same && bare && spotZ < 0.97 * z;
        if (!same && !hides)
            continue;
        float2 from = bare ? mad(push, motionTex.SampleLevel(nearSamp, uv + nudge, 0.0).xy, uv) : 0.0;
        if (hides) {
            by.hiderMoves = or(by.hiderMoves, !StandsStill(spotPos, from));
            continue;
        }
        float facing = dot(Direction(normalTex.Load(int3(spot, 0))), n);
        if (facing < 0.85 || Kind(kindTex.Load(int3(spot, 0)).y) != kind)
            continue;
        float weight = (1.15 - wide) * facing * facing;
        by.now += weight * Bent(Sound(exposure * lightTex.Load(int3(spot, 0)).xyz));
        by.nowWeight += weight;
        if (any(from <= 0.0) || any(1.0 <= from))
            continue;
        int2 there = min(int2(screen.xy * from), last);
        float wasZ = abs(pastDepthTex.Load(int3(there, 0)).x);
        uint note = asuint(pastNoteTex.Load(int3(there, 0)).x);
        uint seen = note & 15;
#ifdef HOLD
        spotZ = DepthThen(spotPos, spotZ, from);
#endif
        if (wasZ == 0.0 || 0.05 * spotZ < abs(wasZ - spotZ) || (note >> 6) != kind || seen < 3)
            continue;
        weight *= float(seen);
        by.light += weight * Sound(pastLightTex.Load(int3(there, 0)).xyz);
        by.weight += weight;
        if (glossy) {
            float3 gloss = Sound(pastGlossTex.Load(int3(there, 0)).xyz);
            if (any(0.0 < gloss)) {
                by.gloss += weight * gloss;
                by.glossWeight += weight;
            }
        }
        if (by.most < weight) {
            by.most = weight;
            by.best = there;
        }
    }
    return by;
}

#ifdef LOOKS_SHARED
#define IS_NOW 1
#define IS_PAST 2
#define IS_GLOSS 4
#define IS_MOVING 8

groupshared uint askingTwice;
groupshared float3 askedPos[LANES];
groupshared float4 seenNow[LANES];
groupshared float4 seenPast[LANES];
groupshared float3 seenGloss[LANES];
groupshared uint2 seenAt[LANES];

void LookFor(
    uint asker, uint i, uint looks, uint lane, uint2 corner, float4 screen, Eye eye, float2 push, float2 nudge, float exposure)
{
    uint2 pixel = corner + uint2(asker & 7, asker >> 3);
    float3 pos = askedPos[asker];
    float3 n = askedNormal[asker].xyz;
    float z = askedNormal[asker].w;
    uint kind = askedKind[asker] & 3;
    bool glossy = (askedKind[asker] & 4) != 0;
    bool bare = looks == 16;
    bool holed = cameraCb[157].w != 0 && cameraCb[157].z != 0;
    int2 last = int2(screen.xy) - 1;
    float turn = 6.2831853 * frac(52.9829189 * frac(dot(float2(pixel), float2(0.06711056, 0.00583715))));
    float wide = sqrt((float(i) + 0.5) / float(looks));
    float2 way;
    sincos(mad(float(i), 2.39996323, turn), way.y, way.x);
    int2 spot = int2(round(mad(0.026 * screen.x * wide, way, float2(pixel))));
    seenAt[lane] = 0;
    if (any(spot < 0) || any(last < spot))
        return;
    float depth = depthTex.Load(int3(spot, 0)).x;
    if (depth == 0.0 || (holed && holeTex.Load(int3(spot >> 4, 0)).x != 0))
        return;
    float2 uv = screen.zw * (0.5 + float2(spot));
    float spotZ = eye.a.x / ((eye.a.y + 1.0) - depth);
    float3 spotPos = spotZ * Ray(eye, mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0));
    bool same = abs(dot(spotPos - pos, n)) <= 0.012 * z;
    bool hides = !same && bare && spotZ < 0.97 * z;
    if (!same && !hides)
        return;
    float2 from = bare ? mad(push, motionTex.SampleLevel(nearSamp, uv + nudge, 0.0).xy, uv) : 0.0;
    if (hides) {
        if (!StandsStill(spotPos, from))
            seenAt[lane] = uint2(IS_MOVING, 0);
        return;
    }
    float facing = dot(Direction(normalTex.Load(int3(spot, 0))), n);
    if (facing < 0.85 || Kind(kindTex.Load(int3(spot, 0)).y) != kind)
        return;
    float weight = (1.15 - wide) * facing * facing;
    seenNow[lane] = float4(Bent(Sound(exposure * lightTex.Load(int3(spot, 0)).xyz)), weight);
    seenAt[lane] = uint2(IS_NOW, 0);
    if (any(from <= 0.0) || any(1.0 <= from))
        return;
    int2 there = min(int2(screen.xy * from), last);
    float wasZ = abs(pastDepthTex.Load(int3(there, 0)).x);
    uint note = asuint(pastNoteTex.Load(int3(there, 0)).x);
    uint seen = note & 15;
    if (wasZ == 0.0 || 0.05 * spotZ < abs(wasZ - spotZ) || (note >> 6) != kind || seen < 3)
        return;
    weight *= float(seen);
    seenPast[lane] = float4(Sound(pastLightTex.Load(int3(there, 0)).xyz), weight);
    uint what = IS_NOW | IS_PAST;
    if (glossy) {
        float3 gloss = Sound(pastGlossTex.Load(int3(there, 0)).xyz);
        if (any(0.0 < gloss)) {
            seenGloss[lane] = gloss;
            what |= IS_GLOSS;
        }
    }
    seenAt[lane] = uint2(what, uint(there.y) << 16 | uint(there.x));
}

void Gathered(inout Nearby by, uint block)
{
    uint first = (block & (EACH_ROUND - 1)) << 3;
    for (uint slot = first; slot < first + 8; slot++) {
        uint2 at = seenAt[slot];
        by.hiderMoves = or(by.hiderMoves, (at.x & IS_MOVING) != 0);
        if ((at.x & IS_NOW) == 0)
            continue;
        float4 now = seenNow[slot];
        by.now += now.w * now.xyz;
        by.nowWeight += now.w;
        if ((at.x & IS_PAST) == 0)
            continue;
        float4 past = seenPast[slot];
        by.light += past.w * past.xyz;
        by.weight += past.w;
        if ((at.x & IS_GLOSS) != 0) {
            by.gloss += past.w * seenGloss[slot];
            by.glossWeight += past.w;
        }
        if (by.most < past.w) {
            by.most = past.w;
            by.best = int2(at.y & 65535, at.y >> 16);
        }
    }
}

Nearby LookTogether(
    bool asks, uint lane, uint2 corner, float4 screen, Eye eye, float2 push, float2 nudge, float exposure, float3 pos, float3 n, float z,
    uint kind, bool glossy, bool bare)
{
    Nearby by = (Nearby)0;
    if (asks) {
        askedPos[lane] = pos;
        askedNormal[lane] = float4(n, z);
        askedKind[lane] = kind | (glossy ? 4 : 0);
        InterlockedOr(asking, 1u << lane);
        if (bare)
            InterlockedOr(askingTwice, 1u << lane);
    }
    GroupMemoryBarrierWithGroupSync();
    uint once = asking;
    uint twice = askingTwice;
    uint half = countbits(once);
    uint blocks = half + countbits(twice);
    uint before = (1u << lane) - 1;
    uint own = countbits(once & before);
    uint ownNext = half + countbits(twice & before);
    for (uint round = 0; round < blocks; round += EACH_ROUND) {
        uint block = round + (lane >> 3);
        if (block < blocks) {
            bool next = half <= block;
            uint asker = next ? PlaceOf(twice, block - half) : PlaceOf(once, block);
            uint looks = (twice >> asker & 1) != 0 ? 16 : 8;
            LookFor(asker, (lane & 7) + (next ? 8 : 0), looks, lane, corner, screen, eye, push, nudge, exposure);
        }
        GroupMemoryBarrierWithGroupSync();
        if (asks && own - round < EACH_ROUND)
            Gathered(by, own);
        if (asks && bare && ownNext - round < EACH_ROUND)
            Gathered(by, ownNext);
        GroupMemoryBarrierWithGroupSync();
    }
    return by;
}
#endif
#endif

#ifdef HOLD
#ifdef COROQ_CUT_GI_DISOCCLUSION_FILL
#error the hold is made with the light of what is nearby
#endif

static const int WHOLE = 7;
static const int CALM = 10;
static const int UPS = 4;
static const int DOWNS = 6;
static const int BORROWED = 2;
static const int FILLED = 3;
static const int KEPT_BESIDE = 4;
static const float AT_REST = 40.0;
static const float UNDER_WAY = 32.0;
static const float STILL = 1.5;
static const float WIDE_LOBE = 0.8;
static const float LAG = 0.24;
static const float LIGHT_CHANGES = 2.0;
static const float SHINE_CHANGES = 3.0;
static const float ALONE_CHANGES = 4.0;
static const float FAR_BRIGHTER = 1.5;
static const float FACES_ELSEWHERE = 0.05;
static const float REACH = 2.4;
static const float RUNS = 2.0;

static const int2 Near[8] = { int2(-2, -2), int2(2, -2), int2(-2, 2), int2(2, 2), int2(0, -2), int2(-2, 0), int2(2, 0), int2(0, 2) };
static const float2 Round[8] = {
    float2(1.0, 0.0), float2(0.7071, 0.7071), float2(0.0, 1.0), float2(-0.7071, 0.7071),
    float2(-1.0, 0.0), float2(-0.7071, -0.7071), float2(0.0, -1.0), float2(0.7071, -0.7071)
};
static const float Rings[3] = { 0.2, 0.5, 1.0 };

struct Found
{
    int4 x;
    int4 y;
    float4 weight;
    float4 off;
    float4 facing;
    uint4 notes;
};

int Stored(int run) { return CALM - clamp(run, 1 - DOWNS, UPS - 1); }

int Run(int stored) { return stored < WHOLE ? 0 : CALM - stored; }

float3 Turned(float2 texel)
{
    float x = mad(texel.x, 2.0, -1.0);
    float y = mad(texel.y, 2.0, -1.0);
    float z = (1.0 - abs(x)) - abs(y);
    float t = saturate(-z);
    return normalize(float3((x >= 0.0 ? -t : t) + x, (y >= 0.0 ? -t : t) + y, z));
}

float Dice(uint2 pixel, float3 light, float z)
{
    uint3 s = asuint(light);
    uint h = (pixel.x * 2654435761u) ^ (pixel.y * 2246822519u) ^ (s.x * 3266489917u) ^ (s.y * 668265263u) ^ (s.z * 374761393u);
    h ^= asuint(z) * 2869860233u;
    h ^= h >> 15;
    h *= 739982445u;
    h ^= h >> 12;
    h *= 695872825u;
    h ^= h >> 15;
    return float(h >> 8) * 5.96046448e-08;
}

float4 PackedBy(float3 c, float dice)
{
    c = min(max(c, 0.0), 65408.0);
    float e = asfloat(2139095040 & (125845504 + asuint(max(max(max(1.52587891e-05, c.x), c.y), c.z))));
    float unit = 1.1920929e-07 * e;
    c = clamp(mad(dice - 0.5, unit, c), 0.0, 511.25 * unit);
    return asfloat((asuint(e + c.z) << 18 | ((asuint(e) << 4) + 268435456)) | asuint(e + c.y) << 9 | (511 & asuint(e + c.x))).xxxx;
}

float3 OnTheGrid(float3 c, float dice)
{
    c = min(max(c, 0.0), 65408.0);
    float unit = 1.1920929e-07 * asfloat(2139095040 & (125845504 + asuint(max(max(max(1.52587891e-05, c.x), c.y), c.z))));
    return min(floor(c / unit + dice), 511.0) * unit;
}

Four Only(Four from, float4 share, bool4 of, out bool some)
{
    float4 by = select(of, share, 0.0);
    float part = (by.x + by.y) + (by.z + by.w);
    some = 0.0 < part;
    by = select(of, (some ? 1.0 / part : 0.0).xxxx, 0.0);
    from.r = by * from.r;
    from.g = by * from.g;
    from.b = by * from.b;
    return from;
}

float Level(float3 c) { return Luma(Bent(c)); }

int Way(float2 level, float ratio)
{
    if (level.x > mad(FAR_BRIGHTER * ratio, level.y, 0.0001))
        return 2;
    return level.x > mad(ratio, level.y, 0.0001) ? 1 : level.y > mad(ratio, level.x, 0.0001) ? -1 : 0;
}

Found LookAround(int2 first, float2 at, int2 last, float z, float3 n, uint kind, bool metal, float reach)
{
    Found found = (Found)0;
    found.x = clamp(first.x, 0, last.x);
    found.y = clamp(first.y, 0, last.y);
    float unit = 1.0 / max(9.99999975e-06, z);
    for (int down = -2; down <= 3; down++) {
        for (int across = -2; across <= 3; across++) {
            int2 spot = first + int2(across, down);
            if (any(spot < 0) || any(last <= spot))
                continue;
            float spotZ = pastDepthTex.Load(int3(spot, 0)).x;
            uint note = asuint(pastNoteTex.Load(int3(spot, 0)).x);
            if (spotZ == 0.0 || (note >> 6) != kind || (metal && 0.0 < spotZ))
                continue;
            spotZ = abs(spotZ);
            float off = abs(spotZ - z) * unit;
            float2 way = float2(spot) - at;
            int seen = int(note & 15);
            float weight = (1.0 - saturate(off * reach)) * float(1 + (WHOLE <= seen ? 15 : seen)) / (1.0 + dot(way, way));
            int quarter = (1 <= across ? 1 : 0) + (1 <= down ? 2 : 0);
            if (weight <= found.weight[quarter])
                continue;
            float facing = dot(Turned(pastNormalTex.Load(int3(spot, 0)).xy), n);
            weight *= 0.75 <= facing ? 1.0 : FACES_ELSEWHERE;
            if (weight <= found.weight[quarter])
                continue;
            found.x[quarter] = spot.x;
            found.y[quarter] = spot.y;
            found.weight[quarter] = weight;
            found.off[quarter] = off;
            found.facing[quarter] = facing;
            found.notes[quarter] = note;
        }
    }
    return found;
}

Four Taken(Texture2D<float4> from, Found found)
{
    float3 a = from.Load(int3(found.x.x, found.y.x, 0)).xyz;
    float3 b = from.Load(int3(found.x.y, found.y.y, 0)).xyz;
    float3 c = from.Load(int3(found.x.z, found.y.z, 0)).xyz;
    float3 d = from.Load(int3(found.x.w, found.y.w, 0)).xyz;
    Four f;
    f.r = float4(a.x, b.x, c.x, d.x);
    f.g = float4(a.y, b.y, c.y, d.y);
    f.b = float4(a.z, b.z, c.z, d.z);
    return f;
}

bool RunsBeside(int2 pixel, float4 screen, Eye eye, float2 push, float2 nudge, float2 went, float z)
{
    int2 last = int2(screen.xy) - 1;
    float metre = 1.0 / max(1.0e-5, 2.0 * screen.w * length(float3(eye.a.w, eye.b.z, eye.c.y)) * z);
    uint looks = REACH * metre < 6.0 ? 8 : 24;
    for (uint i = 0; i < looks; i++) {
        float away = clamp(Rings[i >> 3] * REACH * metre, 2.0 + 2.0 * float(i >> 3), 160.0);
        int2 spot = clamp(pixel + int2(round(away * Round[i & 7])), 0, last);
        float2 uv = screen.zw * (0.5 + float2(spot));
        float2 by = push * motionTex.SampleLevel(nearSamp, uv + nudge, 0.0).xy;
        float2 own = by * screen.xy - went;
        if (dot(own, own) <= RUNS * RUNS || (kindTex.Load(int3(spot, 0)).y & 8) != 0)
            continue;
        float spotZ = eye.a.x / ((eye.a.y + 1.0) - depthTex.Load(int3(spot, 0)).x);
        if (abs(spotZ - z) < 1.5 * REACH && !StandsStill(spotZ * Ray(eye, mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0)), uv + by))
            return true;
    }
    return false;
}

uint LikeNearby(int2 pixel, int2 last, Eye eye, float z, uint kind)
{
    uint like = 0;
    for (uint i = 0; i < 8; i++) {
        int3 spot = int3(clamp(pixel + Near[i], 0, last), 0);
        float depth = depthTex.Load(spot).x;
        float spotZ = eye.a.x / ((eye.a.y + 1.0) - depth);
        if (depth != 0.0 && abs(spotZ - z) < 0.05 * z && Kind(kindTex.Load(spot).y) == kind)
            like |= 1u << i;
    }
    return like;
}

uint HeldNearby(int2 pixel, int2 last, int2 shift, uint like)
{
    for (uint i = 0; i < 8; i++) {
        int2 there = clamp(clamp(pixel + Near[i], 0, last) + shift, 0, last);
        if (((like >> i) & 1) != 0 && int(asuint(pastNoteTex.Load(int3(there, 0)).x) & 15) < WHOLE)
            like &= ~(1u << i);
    }
    return like;
}

float2 LightLevels(int2 pixel, int2 last, int2 shift, uint like, uint held, float z, float2 own, float2 scale)
{
    float2 sum = own;
    float2 number = 1.0;
    for (uint i = 0; i < 8; i++) {
        int3 spot = int3(clamp(pixel + Near[i], 0, last), 0);
        int3 there = int3(clamp(spot.xy + shift, 0, last), 0);
        if (((like >> i) & 1) == 0 || 0.05 * z <= abs(abs(pastDepthTex.Load(there).x) - z))
            continue;
        float2 part = float2(1.0, float((held >> i) & 1));
        sum += part * float2(Level(scale.x * lightTex.Load(spot).xyz), Level(scale.y * pastLightTex.Load(there).xyz));
        number += part;
    }
    return sum / number;
}

bool WasMetal(int2 there, int2 last) { return pastDepthTex.Load(int3(clamp(there, 0, last), 0)).x < 0.0; }

uint MetalNearby(int2 pixel, int2 last, int2 shift, uint like)
{
    for (uint i = 0; i < 8; i++) {
        int2 spot = clamp(pixel + Near[i], 0, last);
        if (((like >> i) & 1) != 0 && ((markTex.Load(int3(spot, 0)).y & 4) == 0 || !WasMetal(spot + shift, last)))
            like &= ~(1u << i);
    }
    return like;
}

float2 Levels(Texture2D<float4> now, Texture2D<float4> before, int2 pixel, int2 last, int2 shift, uint like, uint held, bool own, float2 scale)
{
    float2 sum = 0.0;
    float2 number = 0.0;
    if (own) {
        sum = float2(Level(scale.x * now.Load(int3(pixel, 0)).xyz), Level(scale.y * before.Load(int3(clamp(pixel + shift, 0, last), 0)).xyz));
        number = 1.0;
    }
    for (uint i = 0; i < 8; i++) {
        if (((like >> i) & 1) == 0)
            continue;
        int3 spot = int3(clamp(pixel + Near[i], 0, last), 0);
        float2 part = float2(1.0, float((held >> i) & 1));
        sum += part * float2(Level(scale.x * now.Load(spot).xyz), Level(scale.y * before.Load(int3(clamp(spot.xy + shift, 0, last), 0)).xyz));
        number += part;
    }
    sum /= max(number, 1.0);
    return number.y == 0.0 ? sum.xx : sum;
}

float Brightest(Texture2D<float4> now, int2 pixel, int2 last, float scale)
{
    float most = Level(scale * now.Load(int3(pixel, 0)).xyz);
    for (uint i = 0; i < 8; i++)
        most = max(most, Level(scale * now.Load(int3(clamp(pixel + Near[i], 0, last), 0)).xyz));
    return most;
}

int ShineWay(Texture2D<float4> now, Texture2D<float4> before, int2 pixel, int2 last, int2 shift, uint like, uint held, bool own, float2 scale)
{
    float2 level = Levels(now, before, pixel, last, shift, like, held, own, scale);
    if (like != 0)
        return Way(level, SHINE_CHANGES);
    level.x = Brightest(now, pixel, last, scale.x);
    return min(Way(level, ALONE_CHANGES), 0);
}

float3 Filled(Texture2D<float4> now, int2 pixel, int2 last, float3 own, uint like, float scale, float tone)
{
    float3 sum = own;
    float number = 1.0;
    for (uint i = 0; i < 8; i++) {
        float3 c = scale * now.Load(int3(clamp(pixel + Near[i], 0, last), 0)).xyz;
        if (((like >> i) & 1) == 0 || (c.x + c.y) + c.z <= 0.0)
            continue;
        sum += c / mad(tone, Luma(c), 1.0);
        number += 1.0;
    }
    return sum / number;
}
#endif

[numthreads(8, 4, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
#ifdef LOOKS_SHARED
    uint lane = local.y << 3 | local.x;
    if (lane == 0) {
        asking = 0;
        askingTwice = 0;
    }
    GroupMemoryBarrierWithGroupSync();
#endif
    uint2 pixel = uint2((group.x << 3) + local.x, (group.y << 2) + local.y);
    float4 screen = Gather(1);
    float2 at = float2(pixel);
    float2 uv = saturate(screen.zw * (0.5 + at));
    uint2 grid;
    motionTex.GetDimensions(grid.x, grid.y);
    Eye eye;
    eye.a = asfloat(viewBuf.Load4(VIEW(8)));
    eye.b = asfloat(viewBuf.Load4(VIEW(24)));
    eye.c = asfloat(viewBuf.Load3(VIEW(40)));
    float2 push = asfloat(viewBuf.Load2(VIEW(76)));
    float2 exposure = asfloat(exposureBuf.Load2(EXPOSURE(0)));
    float pastExposure = asfloat(pastExposureBuf.Load(PAST_EXPOSURE(0)));
    float depth = depthTex.Load(int3(pixel, 0)).x;
    uint hole = holeTex.Load(int3(pixel >> 4, 0)).x;
    float4 texel = normalTex.Load(int3(pixel, 0));
    uint open = openTex.Load(int3(pixel, 0)).x;
    uint kinds = kindTex.Load(int3(pixel, 0)).y;
    uint marks = markTex.Load(int3(pixel, 0)).y;
    float3 light = lightTex.Load(int3(pixel, 0)).xyz;
    uint far = distanceTex.Load(int3(pixel >> 1, 0)).x;
    float2 motion = motionTex.SampleLevel(nearSamp, uv + 0.001953125 / float2(max(grid, 1)), 0.0).xy;

#ifdef LOOKS_SHARED
    bool lit = !or(screen.y + -1.0 < at.y, screen.x + -1.0 < at.x);
    if (lit && or(depth == 0.0, and(and(cameraCb[157].w != 0, cameraCb[157].z != 0), hole != 0))) {
        lit = false;
#else
    const bool lit = true;
    if (or(screen.y + -1.0 < at.y, screen.x + -1.0 < at.x))
        return;
    if (or(depth == 0.0, and(and(cameraCb[157].w != 0, cameraCb[157].z != 0), hole != 0))) {
#endif
        if (gatherCb[2].w == 0) {
            lightOut[pixel] = NOTHING;
            glossOut[pixel] = NOTHING;
        } else {
            lightPackedOut[pixel] = NOTHING;
            glossPackedOut[pixel] = NOTHING;
        }
        depthOut[pixel] = asfloat(viewBuf.Load(VIEW(56))).xxxx;
        normalOut[pixel] = NOTHING;
#ifndef LOOKS_SHARED
        return;
#endif
    }

    float2 from = mad(push, motion, uv);
    float2 there = float2(mad(from.x, 2.0, -1.0), mad(from.y, -2.0, 1.0));
    float2 cell = mad(screen.xy, from, -0.5);
    float2 corner = screen.zw * (1.0 + floor(cell));
    bool followed = lit && gatherCb[2].x != 0 && abs(there.x) < 1.0 && abs(there.y) < 1.0;
    float4 was;
    float4 wasX;
    float4 wasY;
    uint4 notes;
    uint wasFar = far;
    if (followed) {
        was = abs(pastDepthTex.GatherRed(nearSamp, corner));
        wasX = pastNormalTex.GatherRed(nearSamp, corner);
        wasY = pastNormalTex.GatherGreen(nearSamp, corner);
        notes = asuint(pastNoteTex.GatherRed(nearSamp, corner));
        wasFar = pastDistanceTex.Load(int3(uint2(round(0.5 * cell)), 0)).x;
    }

    float z = eye.a.x * (1.0 / ((eye.a.y + 1.0) - depth));
    float3 pos = z * Ray(eye, mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0));
    float3 n = Direction(texel);
    bool held = (kinds & 3) == 1;
    bool lent = held || (kinds & 7) == 2;
    uint kind = held ? 1 : lent ? 2 : ((kinds >> 6) & 1) != 0 || (kinds & 7) == 3 ? 3 : 0;
    light = exposure.x * light;

    float4 share = 0.0;
    float amount = 0.0;
    float hold = 1.0;
    float deepest = 0.0;
    int count = 1;
#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
    int frames = 0;
    float3 past = 0.0;
#endif
#ifdef HOLD
    int2 rim = int2(screen.xy) - 1;
    float2 nudge = 0.001953125 / float2(max(grid, 1));
    float3 traced = light;
    bool lasts = false;
    bool rests = true;
    bool spread = false;
    bool4 metals = false;
    bool shone = true;
    int stored = 1;
    int2 shift = int2(0, 0);
    uint like = 0;
    float brief = 0.0;
    Found around = (Found)0;
#endif
    if (followed) {
        float3 clip = Past(29).xyw + mad(Past(28).xyw, pos.z, mad(Past(27).xyw, pos.y, Past(26).xyw * pos.x));
        float w = 1.0 / clip.z;
        float slipX = mad(-0.5, clip.x * w, -0.5 + from.x);
        float slipY = from.y - mad(clip.y * w, -0.5, 0.5);
        float moved = sqrt(mad(slipY, slipY, slipX * slipX));
        float swift = saturate(999.999939 * moved);
        float4 edge = Gather(16);
        float4 rule = Gather(8);
        float reach = 0.5 < swift ? edge.z : Gather(7).w;
        float slack = rule.w * saturate(250.0 * moved);

        float2 f = min(frac(cell), 0.99999994);
        float2 g = 1.0 - f;
        int2 first = int2(cell);
        int2 last = int2(screen.xy + -1.0);
        bool2 here = first < last;
        bool2 next = first + 1 < last;
        bool4 found = and(was != 0.0, bool4(and(here.x, next.y), and(next.x, next.y), and(next.x, here.y), and(here.x, here.y)));

        float unit = 1.0 / max(9.99999975e-06, z);
        float4 gap = was - z;
        float4 off = min(abs(gap), abs(edge.w + gap)) * unit;
        bool4 good = and(found, (notes >> 6) == kind);
        float alike = 1.0;
        if (0.0 < rule.w) {
            float4 x = mad(wasX, 2.0, -1.0);
            float4 y = mad(wasY, 2.0, -1.0);
            float4 h = (1.0 - abs(x)) - abs(y);
            float4 t = saturate(-h);
            y = select(y >= 0.0, -t, t) + y;
            x = select(x >= 0.0, -t, t) + x;
            float4 k = rsqrt(mad(h, h, mad(x, x, y * y)));
            float4 facing = mad(k * h, n.z, mad(x * k, n.x, (y * k) * n.y));
            good = and(good, !(0.75 > facing));
            if (lent) {
                float4 near = select(found, saturate(100.0 * ((0.00999999978 - slack) + facing)), 0.0);
                alike = max(max(near.x, near.y), max(near.z, near.w));
            }
        }
#ifdef HOLD
        float2 own = float2(slipX, slipY) * screen.xy;
        lasts = dot(own, own) < STILL * STILL;
        if (lasts || clip.z <= 0.0)
            good = and(good, abs(was - clip.z) * Gather(7).w < clip.z);
#endif
        float4 keep = select(good, 1.0 - saturate(off * reach), 0.0);
        share = float4(g.x * f.y, f.y * f.x, g.y * f.x, g.y * g.x);
        float4 part = share * keep;
        float whole = mad(share.y, keep.y, mad(share.x, keep.x, mad(share.z, keep.z, part.w)));
        Four before = Around(pastLightTex, corner);
        float4 coarseZ = coarseTex.GatherGreen(softSamp, uv);
        float4 coarseV = coarseTex.GatherRed(softSamp, uv);
#ifdef HOLD
        float2 went = (from - float2(slipX, slipY) - uv) * screen.xy;
        metals = pastDepthTex.GatherRed(nearSamp, corner) < 0.0;
        rests = dot(went, went) < STILL * STILL;
        if (!rests)
            shift = int2(round(cell - at));
        if (lasts && rests && whole <= 0.0 && 0.0 < rule.w) {
            around = LookAround(first, cell, last, clip.z, n, kind, (marks & 4) != 0, reach);
            whole = (around.weight.x + around.weight.y) + (around.weight.z + around.weight.w);
            spread = 0.0 < whole;
        }
        if (spread) {
            part = around.weight;
            off = around.off;
            notes = around.notes;
            before = Taken(pastLightTex, around);
            float4 near = select(0.0 < around.weight, saturate(100.0 * ((0.00999999978 - slack) + around.facing)), 0.0);
            alike = lent ? max(max(near.x, near.y), max(near.z, near.w)) : 1.0;
        }
#endif
        float per = 0.0 < whole ? Inverse(whole) : 0.0;
        float4 fresh = mad(saturate(64.0 * off), -0.5 * swift, 1.0);
        float fade = mad(fresh.y, part.y, mad(fresh.x, part.x, mad(fresh.z, part.z, fresh.w * part.w)));
        float4 seen = float4(notes & 15);
        float shots = mad(part.y, seen.y, mad(part.x, seen.x, mad(part.z, seen.z, part.w * seen.w)));
        count = int(mad(shots, per, 0.5)) + 1;
#ifdef HOLD
        float most = max(max(part.x, part.y), max(part.z, part.w));
        int top = int(part.w == most ? seen.w : part.z == most ? seen.z : part.x == most ? seen.x : seen.y);
        count = whole <= 0.0 ? 1 : top + 1 < WHOLE ? top + 1 : 15;
#endif
        fade = 0.0 < whole ? (fade * per) * alike : 1.0;
        share = part * per;
#ifdef COROQ_CUT_GI_DISOCCLUSION_FILL
        float3 past = pastExposure * Blend(before, share);
#else
        frames = 0.0 < whole ? 1 + int(max(max(seen.x, seen.y), max(seen.z, seen.w))) : 0;
        past = pastExposure * Blend(before, share);
#endif

        if (0.0 < Gather(13).w && 0.0 < whole && (open & 128) == 0 && (kinds & 7) != 5 && (kinds & 23) != 3) {
            float3 coarse = Gather(32).xyz;
            float2 c = min(frac(mad(coarse.xy, uv, -0.5)), 0.99999994);
            float2 d = 1.0 - c;
            float4 level = select(0.0500000007 > abs(coarseZ - z) * (1.0 / max(0.00100000005, z)), 1.0, 0.0);
            float4 q = float4((c.y * level.x) * d.x, (c.x * level.y) * c.y, (c.x * level.z) * d.y, (d.x * level.w) * d.y);
            float sum = (q.x + q.y) + (q.z + q.w);
            float clear = 0.0 < sum ? saturate(mad(coarseV.z, q.z, mad(coarseV.w, q.w, mad(coarseV.x, q.x, coarseV.y * q.y))) * (1.0 / sum)) : 1.0;
            clear = clear * clear;
            clear = clear * clear;
            float rough = 0.142857149 * float((open >> 4) & 7);
            float4 wasRough = 0.333333343 * float4((notes >> 4) & 3);
            float2 span = Gather(11).zw;
            float k = 1.0 / (span.x - span.y);
            k = isinf(k) ? abs(k) : k;
            float turn = saturate(k * (abs(rough - mad(wasRough.x, share.x, mad(wasRough.y, share.y, mad(wasRough.w, share.w, wasRough.z * share.z)))) - span.y));
            fade = ((clear * fade) * turn) * mad(coarse.z, -1.0 + rough, 1.0);
        }

        float steady = 0.0666666701 * float(15 & open);
        if (lent && 0.0 < Gather(25).x)
            steady = mad(Gather(25).y, 1.0 - steady, steady);
        float pace = Gather(30).z;
#ifdef HOLD
        int grown = count;
#endif
        count = min(int(max(1.0, pace * ((16.0 * fade) * steady))), count);
#ifdef HOLD
        stored = count < WHOLE ? count : CALM;
        if (lasts && 0.0 < whole) {
            float2 scale = float2(exposure.x, pastExposure);
            float2 level = float2(Level(light), Level(past));
            like = LikeNearby(int2(pixel), rim, eye, z, kind);
            uint held = HeldNearby(int2(pixel), rim, shift, like);
            int way;
            if (like != 0) {
                level = LightLevels(int2(pixel), rim, shift, like, held, z, level, scale);
                way = Way(level, LIGHT_CHANGES);
            } else {
                level.x = Brightest(lightTex, int2(pixel), rim, scale.x);
                way = min(Way(level, ALONE_CHANGES), 0);
            }
            if (way == 0 && (marks & 4) != 0) {
                uint metal = MetalNearby(int2(pixel), rim, shift, like);
                way = ShineWay(coatTex, pastCoatTex, int2(pixel), rim, shift, metal, held & metal, WasMetal(int2(pixel) + shift, rim), scale);
            }
            if (way == 0 && (marks & 8) != 0)
                way = ShineWay(glossTex, pastGlossTex, int2(pixel), rim, shift, like, held, true, scale);
            int run = Run(top);
            run = way != 0 ? run + way : run - sign(run);
            bool opens = WHOLE <= top && way != 0 && (UPS <= run || run <= -DOWNS);
            count = opens ? 1 : grown;
            stored = opens ? 1 : WHOLE <= top ? Stored(run) : count < WHOLE ? count : CALM;
            if ((kinds & 8) == 0 && RunsBeside(int2(pixel), screen, eye, push, nudge, went, z)) {
                count = min(count, KEPT_BESIDE);
                stored = min(stored, KEPT_BESIDE);
            }
            frames = count;
        }
#endif
        amount = 1.0 - 1.0 / float(min(int(lent ? gatherCb[8].z : gatherCb[8].y), count));
        hold = pace * steady;
#ifdef HOLD
        brief = amount;
        if (lasts && 15 <= count)
            amount = max(amount, 1.0 - 1.0 / (rests ? AT_REST : UNDER_WAY));
#endif
#ifdef COROQ_CUT_GI_DISOCCLUSION_FILL
        light = float3(Follow(past.x, light.x, amount), Follow(past.y, light.y, amount), Follow(past.z, light.z, amount));
#endif
        deepest = -max(max(max(was.w, was.z), was.x), was.y);
#ifdef HOLD
        if (spread)
            deepest = min(deepest, -1.0);
#endif
    }

#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
    int2 lender = -1;
    float3 lentGloss = 0.0;
    bool glossLent = false;
#ifdef LOOKS_SHARED
    bool glossy = (marks & 8) != 0;
    bool asks = lit && gatherCb[2].x != 0 && frames <= 5;
    float2 nudge = 0.001953125 / float2(max(grid, 1));
    Nearby by = LookTogether(asks, lane, pixel - local.xy, screen, eye, push, nudge, exposure.x, pos, n, z, kind, glossy, frames == 0);
    if (!lit)
        return;
    if (asks) {
#else
    if (gatherCb[2].x != 0 && frames <= 5) {
        bool glossy = (marks & 8) != 0;
        Nearby by = LookNearby(pixel, screen, eye, push, 0.001953125 / float2(max(grid, 1)), exposure.x, pos, n, z, kind, glossy, frames == 0);
#endif
        if (1.0 < by.nowWeight) {
            light = lerp(Bent(light), by.now / by.nowWeight, 0.85);
            light = select(1.0 < light, light * light, light);
        }
#ifdef HOLD
        if (lasts && 0 < frames)
            by.weight = 0.0;
#endif
        if (!by.hiderMoves && 4.0 < by.weight) {
            lender = by.best;
            past = (pastExposure / by.weight) * by.light;
            glossLent = 4.0 < by.glossWeight;
            if (glossLent)
                lentGloss = (pastExposure / by.glossWeight) * by.gloss;
            if (!glossy || glossLent)
                count = 9;
        }
    }
    bool borrowed = 0 <= lender.x;
#ifdef HOLD
    if (borrowed && count == 9)
        stored = 0 < frames ? WHOLE - 1 : BORROWED;
#endif
    if (followed || borrowed) {
        float kept = borrowed ? 0.9 : amount;
        light = float3(Follow(past.x, light.x, kept), Follow(past.y, light.y, kept), Follow(past.z, light.z, kept));
    }
#endif

    if (gatherCb[2].w == 0)
        lightOut[pixel] = float4(exposure.y * light, 0.0);
    else
#ifdef HOLD
        lightPackedOut[pixel] = lasts ? PackedBy(exposure.y * light, Dice(pixel, traced, z)) : Packed(exposure.y * light);
#else
        lightPackedOut[pixel] = Packed(exposure.y * light);
#endif

    depthOut[pixel] = ((marks & 4) != 0 ? -z : z).xxxx;
    float fold = 1.0 / ((abs(n.y) + abs(n.x)) + abs(n.z));
    float over = saturate(n.z * -fold);
    normalOut[pixel] = float4(mad(mad(n.x, fold, n.x >= 0.0 ? over : -over), 0.5, 0.5), mad(mad(n.y, fold, n.y >= 0.0 ? over : -over), 0.5, 0.5), 0.0, 0.0);
#ifdef HOLD
    count = clamp(stored, 1, 15);
#endif
    noteOut[pixel] = asfloat((kind << 6 | uint(0.428571463 * float((open >> 4) & 7)) << 4) | uint(min(15, count))).xxxx;

    if ((marks & 12) != 0) {
        float tone = toneTex.Load(int3(0, 0, 0)).x;
        float3 coat = 0.0;
        float3 gloss = 0.0;
        Four coats = (Four)0;
        Four glosses = (Four)0;
        if ((marks & 4) != 0) {
            coat = coatTex.Load(int3(pixel, 0)).xyz;
            if (0.0 < amount)
                coats = Around(pastCoatTex, corner);
#ifdef HOLD
            if (spread)
                coats = Taken(pastCoatTex, around);
            else if (lasts && 0.0 < amount)
                coats = Only(coats, share, metals, shone);
#endif
        }
        if ((marks & 8) != 0) {
            gloss = glossTex.Load(int3(pixel, 0)).xyz;
            if (0.0 < amount)
                glosses = Around(pastGlossTex, corner);
#ifdef HOLD
            if (spread)
                glosses = Taken(pastGlossTex, around);
#endif
        }
        tone = asfloat(sceneCb[9].x) * tone;
        float3 back = deepest * float3(mad(Gather(21).x, there.x, mad(Gather(21).y, there.y, Gather(21).z)), mad(Gather(22).x, there.x, mad(Gather(22).y, there.y, Gather(22).z)), mad(Gather(23).x, there.x, mad(Gather(23).y, there.y, Gather(23).z)));
        float k = rsqrt(mad(pos.z, pos.z, mad(pos.y, pos.y, pos.x * pos.x)));
        float m = rsqrt(mad(back.z, back.z, mad(back.x, back.x, back.y * back.y)));
        float same = mad(-(k * pos.z), m * back.z, mad(k * -pos.x, m * back.x, -((k * pos.y) * (m * back.y))));
        float blend = (amount * hold) * saturate(200.000198 * (-0.995000005 + same));
#ifdef HOLD
        float facesAlike = saturate(200.000198 * (-0.995000005 + same));
        float onCoat = (brief * hold) * facesAlike;
        float onGloss = onCoat;
        if (lasts && 0.0 < amount) {
            float images = clamp(LAG / max(length(k * pos + m * back), 1.0e-5), 1.0, UNDER_WAY);
            bool wide = WIDE_LOBE <= 0.0666666701 * float(15 & open);
            onCoat = max(onCoat, facesAlike * (wide ? amount : min(amount, 1.0 - 1.0 / images)));
            onGloss = max(onGloss, facesAlike * amount);
        }
#endif
        if ((marks & 4) != 0) {
            float3 c = exposure.x * coat;
            c = Times(1.0 / mad(tone, Luma(c), 1.0), c);
#ifdef HOLD
            blend = shone ? onCoat : 0.0;
            if (lasts && frames <= FILLED && like != 0)
                c = Filled(coatTex, int2(pixel), rim, c, like, exposure.x, tone);
#endif
            if (0.0 < amount) {
                float3 past = pastExposure * Blend(coats, share);
                c = mad(mad(past, 1.0 / mad(Luma(past), tone, 1.0), -c), blend, c);
            }
#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
            if (borrowed) {
                float3 past = pastExposure * pastCoatTex.Load(int3(lender, 0)).xyz;
                c = lerp(c, past / mad(Luma(past), tone, 1.0), 0.9);
            }
#endif
            c = exposure.y * Times(1.0 / mad(-Luma(c), tone, 1.0), c);
#ifdef HOLD
            if (lasts)
                c = OnTheGrid(c, Dice(pixel, exposure.x * coat, z));
#endif
            if (sceneCb[42].x == 0)
                coatOut[pixel] = float4(c, 0.0);
            else
                coatPackedOut[pixel] = Packed(c);
            coatKeptOut[pixel] = float4(c, 0.0);
        }
        if ((marks & 8) != 0) {
            float3 c = exposure.x * gloss;
            if (0.0 < amount) {
                float4 w = select(0.0 < (glosses.g + glosses.r) + glosses.b, share, 0.0);
                float3 past = (1.0 / ((w.w + w.z) + (w.x + w.y))) * Blend(glosses, w);
                c = Times(1.0 / mad(tone, Luma(c), 1.0), c);
#ifdef HOLD
                blend = onGloss;
                if (lasts && frames <= FILLED && like != 0)
                    c = Filled(glossTex, int2(pixel), rim, c, like, exposure.x, tone);
#endif
                if (0.0 < past.x || 0.0 < past.y || 0.0 < past.z) {
                    past = pastExposure * past;
                    c = mad(mad(past, 1.0 / mad(Luma(past), tone, 1.0), -c), blend, c);
                }
                c = Times(1.0 / mad(-Luma(c), tone, 1.0), c);
            }
#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
            if (glossLent) {
                c = Times(1.0 / mad(tone, Luma(c), 1.0), c);
                c = lerp(c, lentGloss / mad(Luma(lentGloss), tone, 1.0), 0.9);
                c = Times(1.0 / mad(-Luma(c), tone, 1.0), c);
            }
#endif
            if (sceneCb[42].x == 0)
                glossOut[pixel] = float4(exposure.y * c, 0.0);
            else
#ifdef HOLD
                glossPackedOut[pixel] = lasts ? PackedBy(exposure.y * c, Dice(pixel, exposure.x * gloss, z)) : Packed(exposure.y * c);
#else
                glossPackedOut[pixel] = Packed(exposure.y * c);
#endif
        }
    }
    if ((marks & 8) == 0) {
        if (sceneCb[42].x == 0)
            glossOut[pixel] = NOTHING;
        else
            glossPackedOut[pixel] = NOTHING;
    }

    if (((pixel.x | pixel.y) & 1) == 0) {
        float3 d = Spread(far);
#ifdef HOLD
        amount = brief;
#endif
        d = saturate(mad(Spread(wasFar) - d, amount, d));
#ifndef COROQ_CUT_GI_DISOCCLUSION_FILL
        if (borrowed)
            d = lerp(d, Spread(pastDistanceTex.Load(int3(lender >> 1, 0)).x), 0.9);
#endif
        distanceOut[(pixel + 1) >> 1] = asfloat((uint(31.0 * d.y) << 6 | uint(63.0 * d.x)) | uint(31.0 * d.z) << 11).xxxx;
    }
}

#else

#define ALIKE 0.75
#define APART 0.15
#define RINGS 5
#define BESIDE 8

static const int2 Beside[BESIDE] = { int2(2, 0), int2(-2, 0), int2(0, 2), int2(0, -2), int2(2, 2), int2(-2, -2), int2(2, -2), int2(-2, 2) };

struct Spot
{
    float3 n;
    float z;
    uint kind;
};

float3 Turned(float2 texel)
{
    float x = mad(texel.x, 2.0, -1.0);
    float y = mad(texel.y, 2.0, -1.0);
    float z = (1.0 - abs(x)) - abs(y);
    float t = saturate(-z);
    return normalize(float3((x >= 0.0 ? -t : t) + x, (y >= 0.0 ? -t : t) + y, z));
}

bool Alike(int2 at, Spot spot, float2 size)
{
    if (or(any(at < 0), any(at >= int2(size))))
        return false;
    float gap = abs(pastDepthTex.Load(int3(at, 0)).x) - spot.z;
    if (or(gap == -spot.z, APART * spot.z < min(abs(gap), abs(Gather(16).w + gap))))
        return false;
    if (asuint(pastNoteTex.Load(int3(at, 0)).x) >> 6 != spot.kind)
        return false;
    return ALIKE < dot(Turned(pastNormalTex.Load(int3(at, 0)).xy), spot.n);
}

float3 Gleam(int2 at, inout float seen)
{
    float3 gleam = pastGlossTex.Load(int3(at, 0)).xyz;
    seen += any(0.0 < gleam) ? 1.0 : 0.0;
    return gleam;
}

#ifdef LOOKS_SHARED
struct Held
{
    float3 light;
    float3 coat;
    float3 gloss;
    float beside;
    float gleams;
    uint note;
};

groupshared int2 askedNear[LANES];
groupshared float3 heldLight[LANES];
groupshared float3 heldCoat[LANES];
groupshared float3 heldGloss[LANES];
groupshared uint2 heldNote[LANES];

void LookFor(uint asker, uint ring, uint lane, float2 size)
{
    Spot spot;
    spot.n = askedNormal[asker].xyz;
    spot.z = askedNormal[asker].w;
    spot.kind = askedKind[asker];
    int2 there = askedNear[asker] + (Beside[lane & 7] << ring);
    bool alike = Alike(there, spot, size);
    heldNote[lane] = 0;
    if (alike) {
        heldLight[lane] = pastLightTex.Load(int3(there, 0)).xyz;
        heldCoat[lane] = pastCoatTex.Load(int3(there, 0)).xyz;
        heldGloss[lane] = pastGlossTex.Load(int3(there, 0)).xyz;
        heldNote[lane] = uint2(1, asuint(pastNoteTex.Load(int3(there, 0)).x));
    }
}

void Gathered(inout Held held, uint first)
{
    for (uint slot = first; slot < first + 8; slot++) {
        uint2 note = heldNote[slot];
        if (note.x == 0)
            continue;
        float3 gleam = heldGloss[slot];
        held.beside += 1.0;
        held.light += heldLight[slot];
        held.coat += heldCoat[slot];
        held.gloss += gleam;
        held.gleams += any(0.0 < gleam) ? 1.0 : 0.0;
        held.note = note.y;
    }
}

Held LookTogether(bool asks, uint lane, float2 size, int2 near, Spot spot)
{
    Held held = (Held)0;
    if (asks) {
        askedNear[lane] = near;
        askedNormal[lane] = float4(spot.n, spot.z);
        askedKind[lane] = spot.kind;
    }
    for (uint ring = 0; ring < RINGS; ring++) {
        if (lane == 0)
            asking = 0;
        GroupMemoryBarrierWithGroupSync();
        asks = asks && held.beside == 0.0;
        if (asks)
            InterlockedOr(asking, 1u << lane);
        GroupMemoryBarrierWithGroupSync();
        uint still = asking;
        uint blocks = countbits(still);
        if (blocks == 0)
            break;
        uint own = countbits(still & ((1u << lane) - 1));
        for (uint round = 0; round < blocks; round += EACH_ROUND) {
            uint block = round + (lane >> 3);
            if (block < blocks)
                LookFor(PlaceOf(still, block), ring, lane, size);
            GroupMemoryBarrierWithGroupSync();
            if (asks && own - round < EACH_ROUND)
                Gathered(held, (own - round) << 3);
            GroupMemoryBarrierWithGroupSync();
        }
    }
    return held;
}
#endif

[numthreads(8, 4, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint2 pixel = uint2((group.x << 3) + local.x, (group.y << 2) + local.y);
    float4 screen = Gather(1);
    float2 at = float2(pixel);
#ifdef LOOKS_SHARED
    bool lit = !or(screen.y + -1.0 < at.y, screen.x + -1.0 < at.x);
#else
    if (or(screen.y + -1.0 < at.y, screen.x + -1.0 < at.x))
        return;
#endif
    float depth = depthTex.Load(int3(pixel, 0)).x;
    uint hole = holeTex.Load(int3(pixel >> 4, 0)).x;
#ifdef LOOKS_SHARED
    if (lit && or(depth == 0.0, and(and(cameraCb[157].w != 0, cameraCb[157].z != 0), hole != 0))) {
        lit = false;
#else
    if (or(depth == 0.0, and(and(cameraCb[157].w != 0, cameraCb[157].z != 0), hole != 0))) {
#endif
        if (gatherCb[2].w == 0) {
            lightOut[pixel] = NOTHING;
            glossOut[pixel] = NOTHING;
        } else {
            lightPackedOut[pixel] = NOTHING;
            glossPackedOut[pixel] = NOTHING;
        }
        depthOut[pixel] = asfloat(viewBuf.Load(VIEW(56))).xxxx;
        normalOut[pixel] = NOTHING;
#ifndef LOOKS_SHARED
        return;
#endif
    }

    float2 uv = saturate(screen.zw * (0.5 + at));
    uint2 grid;
    motionTex.GetDimensions(grid.x, grid.y);
    float2 motion = motionTex.SampleLevel(nearSamp, uv + 0.001953125 / float2(max(grid, 1)), 0.0).xy;
    Eye eye;
    eye.a = asfloat(viewBuf.Load4(VIEW(8)));
    eye.b = asfloat(viewBuf.Load4(VIEW(24)));
    eye.c = asfloat(viewBuf.Load3(VIEW(40)));
    uint kinds = kindTex.Load(int3(pixel, 0)).y;
    uint marks = markTex.Load(int3(pixel, 0)).y;
    bool held = (kinds & 3) == 1;
    bool lent = held || (kinds & 7) == 2;
    Spot spot;
    spot.n = Direction(normalTex.Load(int3(pixel, 0)));
    spot.z = eye.a.x * (1.0 / ((eye.a.y + 1.0) - depth));
    spot.kind = held ? 1 : lent ? 2 : ((kinds >> 6) & 1) != 0 || (kinds & 7) == 3 ? 3 : 0;

    float2 from = mad(asfloat(viewBuf.Load2(VIEW(76))), motion, uv);
    float2 cell = mad(screen.xy, from, -0.5);
    float2 corner = screen.zw * (1.0 + floor(cell));
    float4 share = 0.0;
    float whole = 0.0;
    float fade = 1.0;
    float count = 0.0;
    uint note = 0;
#ifdef LOOKS_SHARED
    if (lit && and(all(0.0 < from), all(from < 1.0))) {
#else
    if (and(all(0.0 < from), all(from < 1.0))) {
#endif
        float4 was = abs(pastDepthTex.GatherRed(nearSamp, corner));
        float4 wasX = pastNormalTex.GatherRed(nearSamp, corner);
        float4 wasY = pastNormalTex.GatherGreen(nearSamp, corner);
        uint4 notes = asuint(pastNoteTex.GatherRed(nearSamp, corner));
        float3 pos = spot.z * Ray(eye, mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0));
        float3 clip = Past(29).xyw + mad(Past(28).xyw, pos.z, mad(Past(27).xyw, pos.y, Past(26).xyw * pos.x));
        float2 slip = mad(float2(-0.5, 0.5), clip.xy * (1.0 / clip.z), -0.5 + from);
        float moved = length(slip);
        float swift = saturate(999.999939 * moved);
        float4 edge = Gather(16);
        float slack = Gather(8).w * saturate(250.0 * moved);

        float2 f = min(frac(cell), 0.99999994);
        float2 g = 1.0 - f;
        int2 first = int2(cell);
        int2 last = int2(screen.xy + -1.0);
        bool2 here = first < last;
        bool2 next = first + 1 < last;
        bool4 found = and(was != 0.0, bool4(and(here.x, next.y), and(next.x, next.y), and(next.x, here.y), and(here.x, here.y)));
        float4 gap = was - spot.z;
        float4 off = min(abs(gap), abs(edge.w + gap)) * (1.0 / max(9.99999975e-06, spot.z));
        bool4 good = and(found, (notes >> 6) == spot.kind);
        float alike = 1.0;
        if (0.0 < Gather(8).w) {
            float4 facing;
            [unroll] for (uint k = 0; k < 4; k++)
                facing[k] = dot(Turned(float2(wasX[k], wasY[k])), spot.n);
            good = and(good, !(ALIKE > facing));
            if (lent) {
                float4 near = select(found, saturate(100.0 * ((0.00999999978 - slack) + facing)), 0.0);
                alike = max(max(near.x, near.y), max(near.z, near.w));
            }
        }
        float4 keep = select(good, 1.0 - saturate(off * (0.5 < swift ? edge.z : Gather(7).w)), 0.0);
        float4 part = float4(g.x * f.y, f.y * f.x, g.y * f.x, g.y * g.x) * keep;
        whole = (part.x + part.y) + (part.z + part.w);
        if (0.0 < whole) {
            share = part * (1.0 / whole);
            fade = dot(share, mad(saturate(64.0 * off), -0.5 * swift, 1.0)) * alike;
            count = float(int(0.5 + dot(share, float4(notes & 15))));
            count = min(count, max(1.0, Gather(30).z * (16.0 * fade)));
            float most = max(max(share.x, share.y), max(share.z, share.w));
            note = share.x == most ? notes.x : share.y == most ? notes.y : share.z == most ? notes.z : notes.w;
        }
    }

    float3 light = 0.0;
    float3 coat = 0.0;
    float3 gloss = 0.0;
#ifdef LOOKS_SHARED
    uint lane = local.y << 3 | local.x;
    Held beheld = LookTogether(lit && !(0.0 < whole), lane, screen.xy, int2(0.5 + clamp(cell, 0.0, screen.xy + -1.0)), spot);
    if (!lit)
        return;
#endif
    if (0.0 < whole) {
        light = Blend(Around(pastLightTex, corner), share);
        if ((marks & 4) != 0)
            coat = Blend(Around(pastCoatTex, corner), share);
        if ((marks & 8) != 0) {
            Four glosses = Around(pastGlossTex, corner);
            float4 w = select(0.0 < (glosses.g + glosses.r) + glosses.b, share, 0.0);
            float gleams = (w.w + w.z) + (w.x + w.y);
            gloss = 0.0 < gleams ? (1.0 / gleams) * Blend(glosses, w) : 0.0;
        }
    } else {
        int2 near = int2(0.5 + clamp(cell, 0.0, screen.xy + -1.0));
#ifdef LOOKS_SHARED
        float beside = beheld.beside;
        float gleams = beheld.gleams;
        light = beheld.light;
        coat = beheld.coat;
        gloss = beheld.gloss;
        note = beheld.note;
#else
        float beside = 0.0;
        float gleams = 0.0;
        [loop] for (uint ring = 0; and(ring < RINGS, beside == 0.0); ring++) {
            [loop] for (uint k = 0; k < BESIDE; k++) {
                int2 there = near + (Beside[k] << ring);
                if (Alike(there, spot, screen.xy)) {
                    beside += 1.0;
                    light += pastLightTex.Load(int3(there, 0)).xyz;
                    coat += pastCoatTex.Load(int3(there, 0)).xyz;
                    gloss += Gleam(there, gleams);
                    note = asuint(pastNoteTex.Load(int3(there, 0)).x);
                }
            }
        }
#endif
        if (beside == 0.0) {
            beside = 1.0;
            light = pastLightTex.Load(int3(near, 0)).xyz;
            coat = pastCoatTex.Load(int3(near, 0)).xyz;
            gloss = Gleam(near, gleams);
            note = asuint(pastNoteTex.Load(int3(near, 0)).x);
        }
        light *= 1.0 / beside;
        coat *= 1.0 / beside;
        gloss *= 1.0 / max(1.0, gleams);
    }

    float again = asfloat(exposureBuf.Load(EXPOSURE(4))) * asfloat(pastExposureBuf.Load(PAST_EXPOSURE(0)));
    if (gatherCb[2].w == 0)
        lightOut[pixel] = float4(again * light, 0.0);
    else
        lightPackedOut[pixel] = Packed(again * light);
    if ((marks & 4) != 0) {
        if (sceneCb[42].x == 0)
            coatOut[pixel] = float4(again * coat, 0.0);
        else
            coatPackedOut[pixel] = Packed(again * coat);
        coatKeptOut[pixel] = float4(again * coat, 0.0);
    }
    if ((marks & 8) == 0)
        gloss = 0.0;
    if (sceneCb[42].x == 0)
        glossOut[pixel] = float4(again * gloss, 0.0);
    else
        glossPackedOut[pixel] = (marks & 8) != 0 ? Packed(again * gloss) : NOTHING;

    depthOut[pixel] = ((marks & 4) != 0 ? -spot.z : spot.z).xxxx;
    float fold = 1.0 / ((abs(spot.n.y) + abs(spot.n.x)) + abs(spot.n.z));
    float over = saturate(spot.n.z * -fold);
    float2 folded = mad(spot.n.xy, fold, select(spot.n.xy >= 0.0, over, -over));
    normalOut[pixel] = float4(mad(folded, 0.5, 0.5), 0.0, 0.0);
    noteOut[pixel] = asfloat((spot.kind << 6 | (note & 48)) | uint(count)).xxxx;
    if (((pixel.x | pixel.y) & 1) == 0) {
        int2 far = int2(round(0.5 * clamp(cell, 0.0, screen.xy + -1.0)));
        distanceOut[(pixel + 1) >> 1] = asfloat(pastDistanceTex.Load(int3(far, 0)).x).xxxx;
    }
}

#endif
