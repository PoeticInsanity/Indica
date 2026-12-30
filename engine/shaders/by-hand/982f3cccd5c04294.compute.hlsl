// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define HALF_TURN 3.14159274
#define PER_TURN 0.318309873
#define PER_SPHERE 0.0795774683
#define DECAY -1.44269502
#define FAINT 9.99999997e-07
#define TINY 9.99999975e-05
#define DARK 0.0500000007
#define OUTSIDE 1e30
#define LAST_TEXEL 134217727
#define LARGEST 3.40282347e+38

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer FrameCb : register(b128, space1) { float4 frameCb[4096]; };
cbuffer LampCb : register(b129, space1) { float4 lampCb[4096]; };
cbuffer AreaCb : register(b130, space1) { float4 areaCb[4096]; };
cbuffer ShadeCb : register(b131, space1) { float4 shadeCb[4096]; };
cbuffer EyeCb : register(b132, space1) { float4 eyeCb[4096]; };
ByteAddressBuffer lensBuf : register(t128, space1);
ByteAddressBuffer scaleBuf : register(t129, space1);
ByteAddressBuffer formerBuf : register(t130, space1);
ByteAddressBuffer groundBuf : register(t131, space1);
ByteAddressBuffer sceneBuf : register(t132, space1);
ByteAddressBuffer skyBuf : register(t133, space1);
ByteAddressBuffer sunBuf : register(t134, space1);
Buffer<float4> tileBuf : register(t0, space4);
Texture2D<float4> stateTex : register(t1, space4);
Texture2D<float4> awayTex : register(t2, space4);
Texture2D<float4> veilTex : register(t3, space4);
Texture2D<float4> glowTex : register(t4, space4);
Texture2D<float4> moveTex : register(t5, space4);
Texture2D<float4> oldAwayTex : register(t6, space4);
Texture2D<float4> oldVeilTex : register(t7, space4);
Texture2D<float4> oldGlowTex : register(t8, space4);
Texture2DArray<float4> noiseTex : register(t9, space4);
Texture2D<float4> cloudTex : register(t10, space4);
Texture2D<float4> phaseTex : register(t11, space4);
Texture1D<float4> toneTex : register(t12, space4);
Texture2D<float4> shadeTex : register(t13, space4);
Texture2DArray<float4> roundTex : register(t14, space4);
Texture2D<float4> glossTex : register(t15, space4);
Texture2D<float4> aroundTex : register(t16, space4);
Texture2D<float4> outerTex : register(t17, space4);
Texture2D<float4> innerTex : register(t18, space4);
Texture2D<float4> outerMoreTex : register(t19, space4);
Texture2D<float4> innerMoreTex : register(t20, space4);
RWTexture2D<float4> veilOut : register(u0, space4);
RWTexture2D<float4> litVeilOut : register(u1, space4);
RWTexture2D<float4> fullOut : register(u2, space4);
RWTexture2D<float4> glowOut : register(u3, space4);
RWTexture2D<float4> litGlowOut : register(u4, space4);
RWTexture2D<float4> spareOut : register(u5, space4);
RWTexture2D<float4> glowPacked : register(u6, space4);
RWTexture2D<float4> litGlowPacked : register(u7, space4);
RWTexture2D<float4> sparePacked : register(u8, space4);
SamplerState nearSamp : register(s0, space0);
SamplerState tiledSamp : register(s1, space0);
SamplerState softSamp : register(s2, space0);
SamplerState mipSamp : register(s3, space0);

groupshared float4 veils[64];
groupshared float4 glows[64];
groupshared float4 moves[64];

static const int STEPS[50] =
{
    -10, 6, -17, -9, -1, 7, 15, -8, 0, 8, -15, -7, 1, 9, 17, -6, 10,
    -18, -2, 14, -9, -1, 7, -16, -8, 0, 8, 16, -7, 1, 9, -14, 2, 18,
    -18, -2, 14, -16, 16, -14, 2, 18,
    -10, 6, -17, 15, -15, 17, -6, 10,
};

struct Point
{
    float3 beam;
    float3 way;
    float2 whole;
    float away;
    float far;
};

struct Tally
{
    float3 veil;
    float3 glow;
    float weight;
    float3 veilSum;
    float3 glowSum;
    float3 veilSquares;
    float3 glowSquares;
    float count;
    float3 nearVeil;
    float3 nearGlow;
    float nearest;
    float2 moved;
    float most;
};

struct Past
{
    float3 veil;
    float3 glow;
    float weight;
};

float Times(float a, float b) { return or(a == 0.0, b == 0.0) ? 0.0 : a * b; }

float3 Kept(float3 part, float3 light) { return select(part == 0.0, 0.0, light); }

float Middle(float a, float b, float c) { return max(min(a, b), min(max(a, b), c)); }

float3 Middle3(float3 a, float3 b, float3 c) { return max(min(a, b), min(max(a, b), c)); }

float2 Part(float2 v) { return min(frac(v), 0.99999994); }

float2 Corner(uint which) { return float2((which ^ which >> 1) & 1, which >> 1 & 1); }

void Take(inout Tally t, uint cell, float2 own, float away, float far, float slope)
{
    float4 veil = veils[cell];
    float4 glow = glows[cell];
    float4 move = moves[cell];

    bool more = glow.w > t.most;
    t.most = more ? glow.w : t.most;
    t.moved = more ? move.xy : t.moved;

    float2 off = own - move.zw;
    float square = mad(off.y, off.y, off.x * off.x);
    float weight = rcp(mad(square, square, 1.0));
    float gap = veil.w - away;
    float ratio = Times(abs(gap), rcp(veil.w));

    float part = saturate(1.0 - slope * min(ratio, LARGEST));
    float share = part * weight;
    t.weight = mad(part, weight, t.weight);
    t.glow = mad(share, glow.xyz, t.glow);
    t.veil = mad(share, veil.xyz, t.veil);

    [branch] if (or(ratio < 0.5, and(far < veil.w, far < away)))
    {
        float even = rcp(mad(square, 2.0, 1.0));
        t.count = even + t.count;
        t.glowSum = mad(even, glow.xyz, t.glowSum);
        t.veilSum = mad(even, veil.xyz, t.veilSum);
        t.glowSquares = mad(glow.xyz * glow.xyz, even, t.glowSquares);
        t.veilSquares = mad(veil.xyz * veil.xyz, even, t.veilSquares);
    }

    float near = weight * rcp(1.0 + abs(gap));
    bool closer = near > t.nearest;
    t.nearest = closer ? near : t.nearest;
    t.nearGlow = closer ? glow.xyz : t.nearGlow;
    t.nearVeil = closer ? veil.xyz : t.nearVeil;
}

bool4 Fits(float2 at, float away, float far, bool beyond, out float4 red, out float4 green, out float4 blue)
{
    float4 aways = oldAwayTex.GatherRed(nearSamp, at);
    red = oldVeilTex.GatherRed(nearSamp, at);
    green = oldVeilTex.GatherGreen(nearSamp, at);
    blue = oldVeilTex.GatherBlue(nearSamp, at);
    bool4 close = or(abs(aways - away) < frameCb[79].w * aways, and(beyond.xxxx, !(far >= aways)));
    return or(close, and(and(DARK > red, DARK > green), DARK > blue));
}

float4 Shares(float2 part)
{
    float2 rest = 1.0 - part;
    return float4(rest.x * part.y, part.y * part.x, rest.y * part.x, rest.y * rest.x);
}

float Mixed(float4 value, float4 share)
{
    return mad(value.z, share.z, mad(value.w, share.w, mad(value.x, share.x, share.y != 0.0 ? value.y * share.y : 0.0)));
}

void Add(inout Past past, float2 at, float2 part, float weight, bool guarded, bool4 fits, float4 red, float4 green, float4 blue)
{
    float4 reds = oldGlowTex.GatherRed(nearSamp, at);
    float4 greens = oldGlowTex.GatherGreen(nearSamp, at);
    float4 blues = oldGlowTex.GatherBlue(nearSamp, at);
    float4 share = select(fits, Shares(part), 0.0);
    [branch] if (any(0.0 < share))
    {
        share *= rcp((share.x + share.y) + (share.z + share.w));
        past.weight = past.weight + weight;
        [flatten] if (or(!guarded, weight != 0.0))
        {
            past.veil = mad(weight, float3(Mixed(red, share), Mixed(green, share), Mixed(blue, share)), past.veil);
            past.glow = mad(weight, float3(Mixed(reds, share), Mixed(greens, share), Mixed(blues, share)), past.glow);
        }
    }
}

float Blend(Tally t, Point p, float2 uv, bool own, inout float3 veil, inout float3 glow)
{
    float2 at = t.moved + uv;
    [branch] if (!(and(all(and(at < 1.0, at > 0.0)), and(t.count > 0.0, !(frameCb[29].w <= 0.0)))))
        return 0.0;

    float2 size = frameCb[27].zw;
    float2 per = rcp(size);
    float2 spot = mad(size, at, -0.5);
    float2 texel = floor(spot);
    float2 middle = 0.5 + texel;
    float2 off = mad(size, at, -middle);
    float2 square = off * off;
    float2 rest = mad(off, off, -off);
    float2 halved = 0.5 * off;
    float2 last = halved * rest;
    float2 start = mad(off, off, -(mad(off, square, off) * 0.5));
    float2 both = mad(-halved, rest, 1.0) - start;
    float2 second = 1.0 + mad(1.5, square * off, -(2.5 * square));
    float2 aim = mad(mad(both - second, rcp(both), middle) * per, size, -0.5);
    float2 low = mad((-0.5 + texel) * per, size, -0.5);
    float2 high = mad((2.5 + texel) * per, size, -0.5);

    float2 aimTexel = floor(aim);
    float2 aimAt = (1.0 + aimTexel) * per;
    float2 lowAt = (1.0 + floor(low)) * per;
    float2 highAt = (1.0 + floor(high)) * per;
    float2 aimPart = Part(aim);
    float2 lowPart = Part(low);
    float2 highPart = Part(high);

    bool beyond = p.far < p.away;
    float2 tops[5] = { float2(aimAt.x, lowAt.y), float2(lowAt.x, aimAt.y), aimAt, float2(highAt.x, aimAt.y),
        float2(aimAt.x, highAt.y) };
    float2 parts[5] = { float2(aimPart.x, lowPart.y), float2(lowPart.x, aimPart.y), aimPart,
        float2(highPart.x, aimPart.y), float2(aimPart.x, highPart.y) };
    float weights[5] = { both.x * start.y, both.y * start.x, both.y * both.x, both.y * last.x, both.x * last.y };

    Past past = (Past)0;
    bool4 middleFits = false;
    [unroll] for (uint n = 0; n < 5; ++n)
    {
        float4 red, green, blue;
        bool4 fits = Fits(tops[n], p.away, p.far, beyond, red, green, blue);
        if (n == 2)
            middleFits = fits;
        Add(past, tops[n], parts[n], weights[n], n == 0, fits, red, green, blue);
    }
    if (past.weight != 0.0)
    {
        float all_ = rcp(past.weight);
        past.veil *= all_;
        past.glow *= all_;
    }
    past.veil = max(0.0, past.veil);
    past.glow = max(0.0, past.glow);

    float2 ownAt = (1.0 + texel) * per;
    float4 alphas = oldVeilTex.GatherAlpha(nearSamp, ownAt);
    [branch] if (any(aimTexel != texel))
    {
        float4 red, green, blue;
        middleFits = Fits(ownAt, p.away, p.far, beyond, red, green, blue);
    }
    float4 share = select(middleFits, Shares(spot - texel), 0.0);
    [branch] if (!any(0.0 < share))
        return 0.0;
    share *= rcp((share.x + share.y) + (share.z + share.w));
    float images = mad(3.0, Mixed(alphas, share), 1.0);
    [branch] if (!(0.0 < images))
        return 0.0;

    float each = rcp(t.count);
    int kept = min(4, int(ceil(images)) + (own ? 1 : 0));
    float3 glowMean = each * t.glowSum;
    float3 veilMean = each * t.veilSum;
    float3 glowSpread = sqrt(abs(mad(each, t.glowSquares, -(glowMean * glowMean))));
    float3 veilSpread = sqrt(abs(mad(each, t.veilSquares, -(veilMean * veilMean))));
    float3 oldGlow = asfloat(formerBuf.Load((ud[2].x >> 2) & 12)) * past.glow;
    float3 heldGlow = Middle3(oldGlow, mad(each, t.glowSum, -(glowSpread + glowSpread)), mad(2.0, glowSpread, glowMean));
    float3 heldVeil = Middle3(past.veil, mad(each, t.veilSum, -(veilSpread + veilSpread)), mad(2.0, veilSpread, veilMean));

    float slack = mad(0.144199997, glowSpread.z, mad(0.425000012, glowSpread.x, 1.43079996 * glowSpread.y));
    float before = mad(0.0720999986, oldGlow.z, mad(0.212500006, oldGlow.x, 0.715399981 * oldGlow.y));
    float after = mad(0.0720999986, heldGlow.z, mad(0.212500006, heldGlow.x, 0.715399981 * heldGlow.y));
    float loose = saturate(rcp(slack) * (abs(before - after) - slack));
    float keep = own ? 1.0 - rcp(float(kept)) : 1.0;
    keep = mad(loose, 0.200000003 - keep, keep);
    veil = mad(heldVeil - veil, keep, veil);
    glow = mad(keep, heldGlow - glow, glow);
    return 0.333333343 * float(kept - 1);
}

float Lobe(float bend, float mine, float twice, float level)
{
    float inner = mad(bend, -(twice * level), mad(mine, mine, 1.0));
    return Times(mad(-mine, mine, 1.0), rcp(exp2(1.5 * log2(inner))));
}

struct Turn
{
    float3 near;
    float scale;
    float wide;
};

Turn Turned(float level)
{
    float side = abs(level);
    float root = sqrt(1.0 - side);
    float bend = mad(side, mad(side, mad(side, -0.0187292993, 0.0742610022), -0.212114394), 1.57072878);
    bool ahead = 0.0 < level;
    Turn turn;
    turn.near = phaseTex.SampleLevel(softSamp, float2(ahead ? 0.4375 : 0.5625, saturate(2.86478901 * (root * bend))), 0.0).xyz;
    turn.scale = ahead ? frameCb[71].x : frameCb[71].y;
    turn.wide = saturate(1.9098593 * (-0.52359879 + (ahead ? mad(-root, bend, HALF_TURN) : root * bend)));
    return turn;
}

float3 Phase(Turn turn, float3 shape)
{
    float3 sum = 0.0;
    [branch] if (shape.x > 0.0)
        sum = shape.x * phaseTex.SampleLevel(softSamp, float2(0.3125 * shape.y, turn.wide), 0.0).xyz;
    if (shape.z > 0.0)
        sum = mad(shape.z * turn.near, turn.scale, sum);
    return sum;
}

void Sky(Point p, inout float3 veil, inout float3 glow)
{
    uint shift = ud[2].x;
    uint onGround = (shift >> 4) & 12;
    uint onScene = (shift >> 6) & 12;
    uint onSky = (shift >> 8) & 12;
    float3 way = p.way;
    float3 eye = eyeCb[12].xyz;

    uint2 cell = uint2(int2(p.whole)) & 63;
    float lod = 4.0 * saturate(5.00000048 * (0.199999988 - max(0.0, way.z)));
    float image = float(sceneBuf.Load(1520 + onScene) & 15);
    float2 noise = float2(noiseTex.Load(uint4(cell, 0, 0)).x, noiseTex.Load(uint4(cell.yx, 0, 0)).x);
    noise = Part(mad(0.618034005, image, noise));
    float2 middle = asfloat(groundBuf.Load2(600 + onGround));
    float3 from = float3(-middle.x - eye.x, -middle.y - eye.y, frameCb[145].z - eye.z);
    float along = mad(from.z, way.z, mad(from.x, way.x, from.y * way.y));
    float square = mad(from.z, from.z, mad(from.x, from.x, from.y * from.y));
    float reach = sqrt(mad(along, along, frameCb[82].z - square)) - along;
    float2 spot = mad(reach, way.xy, -eye.xy);
    float2 jitter = mad(0.00150000001, noise, -0.000750000007);
    float2 broad = mad(2.0, mad(frameCb[81].w, spot, frameCb[82].xy), jitter);
    float2 fine = mad(frameCb[81].z, spot, frameCb[82].xy + jitter);
    float2 shape = cloudTex.SampleLevel(tiledSamp, broad, lod).xy;
    float detail = cloudTex.SampleLevel(tiledSamp, fine, lod).z;
    float cover = saturate(mad(shape.y * (1.0 - detail), frameCb[83].y, frameCb[83].x * (shape.x * detail)));
    float thick = cover * cover;

    float3 one = lampCb[9].xyz;
    float3 two = lampCb[10].xyz;
    float levelOne = mad(one.z, way.z, mad(one.x, way.x, one.y * way.y));
    float levelTwo = mad(two.z, way.z, mad(two.x, way.x, two.y * way.y));
    Turn turnOne = Turned(levelOne);
    Turn turnTwo = Turned(levelTwo);

    float3 ambient = asfloat(skyBuf.Load3(72 + onSky)) * frameCb[35].w;
    float height = exp2(0.25 * log2(0.000125000006 * frameCb[84].w));
    float3 tone = frameCb[69].xyz * toneTex.SampleLevel(softSamp, height, 0.0).xyz;
    float3 lightOne = asfloat(sceneBuf.Load3(1240 + onScene)) * tone;
    float2 powers = asfloat(sceneBuf.Load2(1252 + onScene));
    float3 lightTwo = asfloat(sceneBuf.Load3(1264 + onScene)) * tone;

    float bend = frameCb[83].z;
    float less = 0.666666687 * bend;
    float least = frameCb[135].w;
    float firstLobe = Lobe(bend, bend, 2.0, levelOne);
    float lobeOne = max(least, PER_SPHERE * mad(Lobe(bend, less, 1.33333337, levelOne), thick, firstLobe));
    float lobeTwo = max(least, PER_SPHERE * mad(Lobe(bend, less, 1.33333337, levelTwo), thick, Lobe(bend, bend, 2.0, levelTwo)));
    float3 light = mad(powers.x, lightOne * (lobeOne + Phase(turnOne, frameCb[42].xyz)), ambient);
    light = mad(powers.y, lightTwo * (lobeTwo + Phase(turnTwo, frameCb[42].xyz)), light);

    float3 depth = frameCb[60].xyz * thick;
    float3 through = exp2(DECAY * depth);
    float3 shine = frameCb[54].xyz * thick * light * (1.0 - through) * rcp(max(FAINT, depth));
    glow = mad(shine, veil, glow);
    veil = through * veil;

    float round = max(0.100000001, PER_SPHERE * firstLobe);
    light = mad(powers.x, lightOne * (round + Phase(turnOne, frameCb[43].xyz)), ambient);
    light = mad(powers.y, lightTwo * (round + Phase(turnTwo, frameCb[43].xyz)), light);
    float amount = frameCb[77].z * exp2(Times(frameCb[77].w, log2(1.0 - max(0.0, way.z))));
    depth = frameCb[61].xyz * amount;
    through = exp2(DECAY * depth);
    shine = frameCb[55].xyz * (amount * light) * (1.0 - through) * rcp(max(FAINT, depth));
    glow = mad(shine, veil, glow);
    veil = through * veil;
}

float Hidden(float slope)
{
    float over = mad(mad(0.160631999, slope, -0.502758026), slope, 0.413332999);
    float under = mad(mad(0.598172009, slope, 0.81299299), slope, 1.46522999) * slope;
    return 1.60000002 > slope ? over * rcp(under) : 0.0;
}

void Lit(Point p, float3 there, float shade, float up, float rough, float scale, inout float3 spread, inout float3 mirror)
{
    uint shift = ud[2].x;
    uint onGround = (shift >> 4) & 12;
    uint onSky = (shift >> 8) & 12;
    uint onSun = (shift >> 10) & 12;
    float3 to = asfloat(sunBuf.Load3(272 + onSun));
    float3 sun = asfloat(skyBuf.Load(84 + onSky)) * asfloat(sunBuf.Load3(300 + onSun));
    float4 mix = asfloat(groundBuf.Load4(264 + onGround));
    float3 lay = asfloat(groundBuf.Load3(1996 + onGround));
    float3 n = asfloat(groundBuf.Load3(236 + onGround));

    float2 uv = mad(lay.z, there.xy, lay.xy);
    float height = exp2(0.25 * log2(0.000125000006 * (there.z - eyeCb[12].z)));
    float4 l0 = roundTex.SampleLevel(softSamp, float3(uv, 0.0), 0.0);
    float4 l1 = roundTex.SampleLevel(softSamp, float3(uv, 1.0), 0.0);
    float4 l2 = roundTex.SampleLevel(softSamp, float3(uv, 2.0), 0.0);
    float4 l3 = roundTex.SampleLevel(softSamp, float3(uv, 3.0), 0.0);
    float4 l4 = roundTex.SampleLevel(softSamp, float3(uv, 4.0), 0.0);
    float4 l5 = roundTex.SampleLevel(softSamp, float3(uv, 5.0), 0.0);
    float3 l6 = roundTex.SampleLevel(softSamp, float3(uv, 6.0), 0.0).xyz;
    float3 tone = toneTex.SampleLevel(softSamp, height, 0.0).xyz;

    float3 around = 0.886227548 * l0.xyz;
    around = mad(1.02332771 * n.z, l2.xyz, around);
    around = mad(1.02332771 * n.y, l1.xyz, around);
    around = mad(1.02332771 * n.x, float3(l0.w, l1.w, l2.w), around);
    around = mad(n.z * (0.858085215 * n.y), l4.xyz, around);
    around = mad(n.z * (0.858085215 * n.x), l3.xyz, around);
    around = mad(n.x * (0.858085215 * n.y), l5.xyz, around);
    around = mad(mad(n.z * n.z, 0.743124902, -0.247708291), l6, around);
    around = mad(0.429042608 * mad(n.x, n.x, -(n.y * n.y)), float3(l3.w, l4.w, l5.w), around);
    around = mix.z * max(0.0, scale * around) * rcp(max(0.00100000005, shade));
    float3 light = mad(mix.w * (1.0 - shade), mad(-sun, tone, around), sun * tone) * shade;

    float3 between = -p.way - to;
    between *= rsqrt(mad(between.z, between.z, mad(between.x, between.x, between.y * between.y)));
    float down = saturate(-to.z);
    float top = saturate(between.z);
    float facing = saturate(mad(-to.z, between.z, mad(-to.x, between.x, -(to.y * between.y))));
    float drawn = mad(mix.x - mix.y, shade, mix.y);

    float square = up * up;
    float width = max(0.00100000005, rough * rough);
    float mask = sqrt(mad(square, mad(-width, width, 1.0), width * width));
    if (0.0 < drawn)
    {
        float more = mad(drawn, 1.0 - rough, rough);
        width = max(0.00999999978, more * more);
        mask = Hidden(up * (rsqrt(1.0 - square) * rcp(width)));
    }
    float perWidth = rcp(max(TINY, width * width));
    float perTop = rcp(max(TINY, top * top));
    float bell = exp2(-DECAY * mad(perWidth, -perTop, perWidth));
    float veiled = (1.0 + mask) + Hidden(down * (rsqrt(mad(-down, down, 1.0)) * rcp(width)));
    float away = 1.0 - facing;
    float away2 = away * away;
    float edge = mad(away2 * away2 * away, 0.980000019, 0.0199999996);
    float lobe = perTop * perTop * (PER_TURN * down * perWidth) * bell * rcp(max(TINY, 4.0 * up * down * veiled));
    spread = PER_SPHERE * light;
    mirror = Kept(lobe, edge * light) * lobe;
}

float Shade(float3 there)
{
    uint onGround = (ud[2].x >> 4) & 12;
    float3 flat = float3(
        shadeCb[33].w + mad(shadeCb[33].z, there.z, mad(shadeCb[33].y, there.y, shadeCb[33].x * there.x)),
        shadeCb[34].w + mad(shadeCb[34].z, there.z, mad(shadeCb[34].y, there.y, shadeCb[34].x * there.x)),
        shadeCb[35].w + mad(shadeCb[35].z, there.z, mad(shadeCb[35].y, there.y, shadeCb[35].x * there.x)));
    float2 side = abs(mad(flat.xy, 2.0, -1.0));
    float2 limits = asfloat(groundBuf.Load2(580 + onGround));
    bool outside = or(side.x > 1.0, side.y > 1.0);
    float3 map = shadeTex.SampleLevel(softSamp, flat.xy, 1.0).xyz;
    map = outside ? 0.0 : map;
    float edge = outside ? 1.0 : saturate(10.0 * (-0.899999976 + max(side.x, side.y)));
    float shade = saturate(exp2(DECAY * min(map.z, max(0.0, mad(map.y, flat.z, -map.x)))) + limits.y);
    return mad(limits.x - shade, edge, shade);
}

void Ground(Point p, inout float3 veil, inout float3 glow)
{
    uint onSky = (ud[2].x >> 8) & 12;
    float2 eye = eyeCb[12].xy;
    float3 there = p.beam * p.away;
    float2 spot = mad(p.beam.xy, p.away, -eye);
    float perFar = rcp(p.far);
    float mirrored = saturate(perFar * p.away);
    float spreadOut = saturate((perFar + perFar) * mad(-0.5, p.far, p.away));
    float up = Middle(-p.way.z, TINY, 1.0);
    float rough = frameCb[146].w;
    float scale = asfloat(scaleBuf.Load(8 + (ud[2].x & 12)));
    float shade = Shade(there);

    float3 spread = 0.0;
    float3 mirror = 0.0;
    [branch] if (0.0 < shade)
        Lit(p, there, shade, up, rough, scale, spread, mirror);

    float2 gloss = glossTex.SampleLevel(mipSamp, float2(up, rough), 0.0).xy;
    float per = rsqrt(mad(abs(p.way.z), abs(p.way.z), mad(p.way.x, p.way.x, p.way.y * p.way.y)));
    float around = per * rcp(mad(abs(p.way.z), per, 1.0));
    mirror = mad(scale, aroundTex.SampleLevel(tiledSamp, mad(p.way.xy * around, 0.5, 0.5), 0.0).xyz, mirror);
    float share = mad(0.980000019, gloss.x, 0.0199999996 * gloss.y);

    uint flags = asuint(frameCb[115].w);
    float3 a = frameCb[115].xyz;
    float3 b = frameCb[116].xyz;
    [branch] if ((flags & 8) != 0)
    {
        float4 outer = areaCb[0];
        float4 inner = areaCb[1];
        float2 perInner = rcp(inner.zw);
        float2 perOuter = rcp(outer.zw);
        float2 fromInner = spot - inner.xy;
        float2 fromOuter = spot - outer.xy;
        float2 innerUv = float2(fromInner.x * perInner.x, mad(-fromInner.y, perInner.y, 1.0));
        float2 outerUv = float2(fromOuter.x * perOuter.x, mad(-fromOuter.y, perOuter.y, 1.0));
        float4 innerA = innerTex.SampleLevel(softSamp, innerUv, 0.0);
        float4 outerA = outerTex.SampleLevel(softSamp, outerUv, 0.0);
        float4 innerB = innerMoreTex.SampleLevel(softSamp, innerUv, 0.0);
        float4 outerB = outerMoreTex.SampleLevel(softSamp, outerUv, 0.0);
        float2 past = saturate(abs(mad(inner.zw, -0.5, spot) - inner.xy) * rcp(inner.zw * 0.5));
        float step = saturate(5.00000048 * (-0.800000012 + max(past.x, past.y)));
        step = step * step * mad(-2.0, step, 3.0);
        innerA = mad(step, outerA - innerA, innerA);
        innerB = mad(step, outerB - innerB, innerB);
        a = innerA.xyz * innerA.w;
        b = innerB.xyz * innerB.w;
        if ((flags & 40) == 40)
        {
            a = frameCb[115].xyz * a;
            b = frameCb[116].xyz * b;
        }
    }
    if ((flags & 16) != 0)
    {
        a = mad(frameCb[112].w, frameCb[112].xyz - a, a);
        b = mad(frameCb[112].w, frameCb[113].xyz - b, b);
    }

    float3 thick = max(b, a);
    float3 gone = 1.0 - exp2(-1442.69507 * thick);
    float3 full = mad(PER_SPHERE, asfloat(skyBuf.Load3(72 + onSky)), spread);
    float3 body = float3(gone.x * a.x * full.x, full.y * a.y * gone.y, full.z * a.z * gone.z) * rcp(max(FAINT, thick));
    float3 shown = mad((1.0 - share) * spreadOut, body, share * mirrored * mirror);
    float amount = max(DARK, saturate(mad(p.away, frameCb[161].x, frameCb[161].y)));
    glow = mad(Kept(veil, shown) * veil, amount, glow);
    veil = 0.0;
}

float4 Packed(float3 colour)
{
    colour = min(max(colour, 0.0), 65408.0);
    float most = max(max(max(1.52587891e-05, colour.x), colour.y), colour.z);
    uint scale = (asuint(most) + 0x07804000) & 0x7f800000;
    uint3 parts = asuint(asfloat(scale) + colour);
    return asfloat(((scale << 4) + 0x10000000) | parts.z << 18 | parts.y << 9 | (parts.x & 511)).xxxx;
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint shift = ud[2].x;
    uint onLens = (shift & 3) << 2;
    uint onScale = shift & 12;
    uint2 shelf = asuint(frameCb[185].xy);
    uint tile = asuint(tileBuf[min(shelf.y * shelf.x + (group.x + ud[1].w), LAST_TEXEL)].x);
    uint2 corner = uint2(tile >> 16, tile & 0xffff);
    float2 halves = frameCb[28].zw;

    int2 cell = int2(corner << 2) - 2 + int2(local.xy);
    bool inside = and(all(cell >= 0), all(float2(cell) < halves));
    uint2 full = corner * 8 + local.xy;
    uint2 mine = full >> 1;
    uint quarter = (full.y & 1) << 1 | (full.x & 1);
    float2 ownCorner = Corner(quarter);
    uint2 place = mine * 2 + uint2(ownCorner);

    float exposure = asfloat(scaleBuf.Load(onScale));
    float3 lensX = asfloat(lensBuf.Load3(16 + onLens));
    float3 lensY = asfloat(lensBuf.Load3(28 + onLens));
    float3 lensZ = asfloat(lensBuf.Load3(40 + onLens));
    float2 state = stateTex.Load(uint3(cell, 0)).xy;
    float3 veilHere = veilTex.Load(uint3(cell, 0)).xyz;
    float3 glowHere = glowTex.Load(uint3(cell, 0)).xyz;
    float3 moveHere = moveTex.Load(uint3(cell, 0)).xyw;
    uint marched = uint(stateTex.Load(uint3(mine, 0)).x);

    Point p;
    p.away = awayTex.Load(uint3(place, 0)).x;
    p.far = asfloat(lensBuf.Load(56 + onLens));
    p.whole = float2(place);
    float2 uv = frameCb[27].xy * (0.5 + p.whole);
    float2 clip = mad(uv, float2(2.0, -2.0), float2(-1.0, 1.0));
    p.beam = float3(mad(lensX.x, clip.x, mad(clip.y, lensX.y, lensX.z)),
        mad(lensY.x, clip.x, mad(clip.y, lensY.y, lensY.z)), mad(lensZ.x, clip.x, mad(clip.y, lensZ.y, lensZ.z)));
    p.way = p.beam * rsqrt(mad(p.beam.z, p.beam.z, mad(p.beam.x, p.beam.x, p.beam.y * p.beam.y)));

    uint slot = local.x << 3 | local.y;
    veils[slot] = inside ? float4(veilHere, state.y) : 0.0;
    glows[slot] = inside ? float4(exposure * glowHere, moveHere.z) : 0.0;
    moves[slot] = inside ? float4(moveHere.xy, float2(local.xy * 2) + Corner(uint(state.x))) : float4(0.0, 0.0, OUTSIDE, OUTSIDE);
    GroupMemoryBarrierWithGroupSync();

    bool own = quarter == marched;
    uint2 at = 2 + (local.xy >> 1);
    float2 ownSpot = float2(at * 2) + ownCorner;
    uint from = at.x << 3 | at.y;
    uint odd = uint(frameCb[24].x) & 1;
    float slope = frameCb[79].z;
    Tally t = (Tally)0;
    [loop] for (uint n = 0; n < 17; ++n)
        Take(t, from + STEPS[odd * 17 + n], ownSpot, p.away, p.far, slope);
    [branch] if (and(and(p.far < p.away, !own), !(0.0 < t.weight)))
    {
        [loop] for (uint m = 0; m < 8; ++m)
            Take(t, from + STEPS[34 + odd * 8 + m], ownSpot, p.away, p.far, slope);
    }

    float3 veil = t.nearVeil;
    float3 glow = t.nearGlow;
    if (and(!own, 0.0 < t.weight))
    {
        float per = rcp(t.weight);
        veil = t.veil * per;
        glow = t.glow * per;
    }
    float kept = Blend(t, p, uv, own, veil, glow);

    float3 litVeil = veil;
    float3 litGlow = glow;
    [branch] if (and(any(0.0 < veil), p.far < p.away))
    {
        [branch] if (p.away == frameCb[145].w + frameCb[145].w)
            Sky(p, litVeil, litGlow);
        else
            Ground(p, litVeil, litGlow);
    }

    float scale = asfloat(scaleBuf.Load(4 + onScale));
    glow = scale * glow;
    litGlow = scale * litGlow;
    [branch] if ((asuint(frameCb[150].w) & 32) == 0)
    {
        glowOut[place] = float4(glow, 0.0);
        litGlowOut[place] = float4(litGlow, 0.0);
        spareOut[place] = 0.0;
    }
    else
    {
        glowPacked[place] = Packed(glow);
        litGlowPacked[place] = Packed(litGlow);
        sparePacked[place] = 0.0;
    }
    veilOut[place] = float4(veil, kept);
    litVeilOut[place] = float4(litVeil, kept);
    fullOut[place] = 1.0;
}
