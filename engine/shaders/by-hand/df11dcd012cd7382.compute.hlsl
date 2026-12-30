// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define SIDE 10
#define CELLS (SIDE * SIDE)
#define SEATS 32
#define FARTHEST -3.40282347e+38
#define NOWHERE 0xffff
#define NINTH (1.0 / 9.0)
#define FOOT (16.0 / 116.0)
#define HALF_PI 1.5707964
#define PI 3.1415927
#define TAU 6.2831855
#define DEGREES 57.295776
#define SCREEN float2(2560.0, 1440.0)
#define LEAST 1e-6
#define BRIGHTEST 65408.0
#define NUDGE(i) (((ud[1].z >> ((i) << 1)) & 3) << 2)

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer ViewCb : register(b128, space1) { float4 viewCb[4096]; };
cbuffer BlendCb : register(b129, space1) { float4 blendCb[4096]; };
ByteAddressBuffer eyeBuf : register(t128, space1);
ByteAddressBuffer exposureBuf : register(t129, space1);
ByteAddressBuffer changeBuf : register(t130, space1);
Texture2D<float4> colourTex : register(t0, space4);
Texture2D<float4> depthTex : register(t1, space4);
Texture2D<float4> lightTex : register(t2, space4);
Texture2D<float4> maskTex : register(t3, space4);
Texture2D<float4> motionTex : register(t4, space4);
Texture2D<float4> shareTex : register(t5, space4);
Texture2D<float4> oldTex : register(t6, space4);
Texture2D<uint4> kindTex : register(t7, space4);
Texture2D<float4> busyTex : register(t8, space4);
Texture2D<float4> oldLockTex : register(t9, space4);
Texture2D<uint4> fixedTex : register(t10, space4);
Texture2D<uint4> oldLayerTex : register(t11, space4);
Texture2D<float4> layerTex : register(t12, space4);
Texture2D<uint4> oldPairTex : register(t13, space4);
Texture2D<float4> pairTex : register(t14, space4);
RWTexture2D<float4> shownTex : register(u0, space4);
RWTexture2D<float4> lockTex : register(u1, space4);
RWTexture2D<float4> nextTex : register(u2, space4);
RWTexture2D<float4> packedTex : register(u3, space4);
RWTexture2D<float4> nextLayerTex : register(u4, space4);
RWTexture2D<float4> nextPairTex : register(u5, space4);
SamplerState smoothSamp : register(s0, space0);
SamplerState layerSamp : register(s1, space0);

groupshared float4 colours[CELLS];
groupshared float depths[CELLS];
groupshared float tints[CELLS];

float Length(float2 v)
{
    return sqrt(mad(v.x, v.x, v.y * v.y));
}

float2 Moving(float2 motion)
{
    return select(or(0.01 < abs(motion.y), 0.01 < abs(motion.x)), motion, 0.0);
}

float4 Toned(float4 lit, float white)
{
    float3 tone = float3(
        mad(0.25, lit.b + lit.r, 0.5 * lit.g),
        (lit.r - lit.b) * 0.5,
        mad(-0.25, lit.b, mad(lit.g, 0.5, -(0.25 * lit.r))));
    float lower = 1.0 / mad(tone.x, white, 1.0);
    return float4(select(lower == 0.0, 0.0, lower * tone), lit.a);
}

float Root(float t, float straight)
{
    return select(0.008856 < t, exp2(1.0 / 3.0 * log2(abs(t))), straight);
}

float Tint(float3 lit)
{
    float x = mad(0.1804375, lit.b, mad(0.3575761, lit.g, 0.4124564 * lit.r));
    float y = mad(0.072175, lit.b, mad(0.7151522, lit.g, 0.2126729 * lit.r));
    float z = mad(0.9503041, lit.b, mad(0.119192, lit.g, 0.0193339 * lit.r));
    float light = Root(y, mad(7.787, y, FOOT));
    float a = 500.0 * (Root(1.0521885 * x, mad(8.193392, x, FOOT)) - light);
    float b = 200.0 * (light - Root(0.91844237 * z, mad(7.1519108, z, FOOT)));

    float slope = b * (1.0 / a);
    bool steep = !(abs(slope) <= 1.0);
    float m = select(steep, 1.0 / abs(slope), abs(slope));
    float m2 = m * m;
    float fit = mad(mad(mad(mad(m2, 0.0208351, -0.085133), m2, 0.180141), m2, -0.3302995), m2, 0.999866);
    float angle = select(steep, mad(-m, fit, HALF_PI), m * fit);
    angle = select(slope >= 0.0, angle, -angle);
    angle = select(a < 0.0, select(b < 0.0, -PI, PI) + angle, angle);
    angle = select(a == 0.0, select(b < 0.0, -HALF_PI, HALF_PI), angle);

    float turn = 0.0013888888 * (-90.0 + select(0.0 <= angle, DEGREES * angle, mad(angle, DEGREES, 360.0)));
    float strength = max(0.0, mad(light, -2.9, 2.9)) * sqrt(mad(b, b, a * a));
    return 0.01 * mad(strength, mad(abs(sin(turn * TAU)), 0.116, 0.085), mad(light, 116.0, -16.0));
}

float4 Unpacked(uint word, bool four)
{
    float4 parts = saturate(1.0 / 15.0 * float4(uint4(word, word >> 4, word >> 8, word >> 12) & 15));
    return select(four, parts, saturate(1.0 / 255.0 * float(word & 255)));
}

float4 Steadied(Texture2D<float4> source, float4 old, float2 uv, float part)
{
    uint2 size;
    source.GetDimensions(size.x, size.y);
    float2 slip = 0.001953125 / float2(max(size, 1));
    float2 texel = blendCb[0].zw, at = uv + slip, less = (uv - texel) + slip, more = (texel + uv) + slip;
    float4 middle = source.SampleLevel(layerSamp, at, 0);
    float4 up = source.SampleLevel(layerSamp, float2(at.x, less.y), 0);
    float4 left = source.SampleLevel(layerSamp, float2(less.x, at.y), 0);
    float4 right = source.SampleLevel(layerSamp, float2(more.x, at.y), 0);
    float4 down = source.SampleLevel(layerSamp, float2(at.x, more.y), 0);
    float4 low = min(min(min(min(middle, up), left), right), down);
    float4 high = max(max(max(max(middle, up), left), right), down);
    return mad(part, min(max(old, low), high) - middle, middle);
}

[WaveSize(32)]
[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint seat = lane & (SEATS - 1), lower_ = lane >> 3 & 4;
    uint2 cell = uint2((seat >> 1 & 6) | (seat & 1), (seat >> 3 & 2) | (seat >> 1 & 1) | lower_);
    uint2 rim = select(
        seat < 20,
        uint2(select(seat < 10, seat, seat - 10), select(seat < 10, 0, 5)),
        uint2(select(seat < 24, 0, 9), 1 + (seat & 3)));
    rim.y += lower_;

    uint2 pixel = (group.xy << 3) + cell;
    float2 half_ = 0.5 + float2(pixel);
    float2 uv = blendCb[2].zw * half_;
    int2 at = int2(floor(blendCb[0].xy * uv));
    float2 exposure = asfloat(exposureBuf.Load2(NUDGE(1)));
    float light = lightTex.Load(int3(0, 0, 0)).x;
    float white = mad(blendCb[11].y, light, blendCb[11].z);

    int2 beyond = int2(group.xy << 3) - 1 + int2(rim);
    float4 lit = max(0.0, exposure.x * colourTex.Load(int3(pixel, 0)));
    float4 rimLit = max(0.0, exposure.x * colourTex.Load(int3(beyond, 0)));
    float depth = depthTex.Load(int3(pixel, 0)).x;
    float4 mine = Toned(lit, white);
    uint first = cell.y * SIDE + cell.x, rimCell = rim.y * SIDE + rim.x;
    colours[first + SIDE + 1] = mine;
    colours[rimCell] = Toned(rimLit, white);
    depths[first + SIDE + 1] = depth;
    depths[rimCell] = depthTex.Load(int3(beyond, 0)).x;

    float2 slide = Moving(motionTex.Load(int3(at, 0)).xy);
    float speed = saturate(max(LEAST, Length(blendCb[0].zw * (SCREEN * slide))));
    bool locks = asuint(blendCb[10].y) != 0;
    bool calm = WaveActiveAnyTrue(!(1.0 <= speed)), solid = WaveActiveAnyTrue(!(depth == 0.0));
    calm = and(and(calm, solid), locks);
    if (calm)
    {
        [loop]
        for (uint i = 0; i < 2; i++)
            tints[select(i == 0, first + SIDE + 1, rimCell)] = Tint(select(i == 0, lit.rgb, rimLit.rgb) * white);
    }
    GroupMemoryBarrierWithGroupSync();

    float4 around = colours[first];
    float4 soft = blendCb[6].w * around;
    soft.w = select(blendCb[6].w == 0.0, 0.0, soft.w);
    float3 low = around.xyz, high = around.xyz, sum = around.xyz, squares = around.xyz * around.xyz;
    float weight = blendCb[6].w, nearest = max(FARTHEST, depths[first]);
    uint place = select(FARTHEST < depths[first], 0, NOWHERE);
    [unroll]
    for (uint k = 1; k < 9; k++)
    {
        uint spot = first + k / 3 + k % 3 * SIDE;
        around = k == 4 ? mine : colours[spot];
        float far = k == 4 ? depth : depths[spot];
        float part = k < 5 ? blendCb[7][k - 1] : blendCb[8][k - 5];
        soft = mad(part, around, soft);
        weight = part + weight;
        low = min(low, around.xyz);
        high = max(high, around.xyz);
        sum += around.xyz;
        squares = mad(around.xyz, around.xyz, squares);
        place = select(far > nearest, k / 3 | k % 3 << 8, place);
        nearest = max(far, nearest);
    }
    soft *= 1.0 / max(1.0, weight);
    float3 now = min(max(soft.xyz, low), high);
    float3 mean = NINTH * sum;
    float3 spread = sqrt(abs(mad(NINTH, squares, -(mean * mean))));

    int2 picked = clamp(at + int2(place & 0xff, place >> 8) - 1, 0, int2(blendCb[0].xy - 1.0));
    picked = select(place == NOWHERE, int2(0, 0), picked);
    float4 mask = maskTex.SampleLevel(smoothSamp, uv, 0);
    bool marked = 0.0 < mask.w;
    float mark = select(marked, 1.0, 0.0);
    float2 lead = Moving(motionTex.Load(int3(picked, 0)).xy);
    bool itself = or(Length(blendCb[0].zw * lead) > abs(blendCb[10].x), marked);
    float2 motion = select(itself, slide, lead);
    float2 past = mad(blendCb[0].zw, motion, uv);
    float share = shareTex.SampleLevel(smoothSamp, blendCb[0].zw * float2(select(itself, at, picked)), 0).x;

    float2 size = blendCb[2].xy, texel = 1.0 / size;
    float2 whole = floor(mad(size, past, -0.5)), middle = 0.5 + whole;
    float2 f = mad(size, past, -middle), f2 = f * f, bend = mad(f, f, -f), halved = 0.5 * f;
    float2 before = mad(f, f, -(mad(f, f2, f) * 0.5)), after = halved * bend;
    float2 inner = mad(-halved, bend, 1.0) - before;
    float2 centre = mad(inner - (1.0 + mad(1.5, f2 * f, -(2.5 * f2))), 1.0 / inner, middle) * texel;
    float2 less = (-0.5 + whole) * texel, more = (2.5 + whole) * texel;
    float leftPart = inner.y * before.x;
    float upPart = inner.x * before.y;
    float4 old = select(upPart == 0.0, 0.0, upPart * oldTex.SampleLevel(smoothSamp, float2(centre.x, less.y), 0));
    old = mad(oldTex.SampleLevel(smoothSamp, float2(less.x, centre.y), 0), leftPart, old);
    old = mad(oldTex.SampleLevel(smoothSamp, centre, 0), inner.y * inner.x, old);
    old = mad(oldTex.SampleLevel(smoothSamp, float2(more.x, centre.y), 0), inner.y * after.x, old);
    old = mad(oldTex.SampleLevel(smoothSamp, float2(centre.x, more.y), 0), inner.x * after.y, old);
    old *= 1.0 / mad(inner.y, after.x, mad(inner.y, inner.x, mad(inner.x, mad(halved.y, bend.y, before.y), leftPart)));
    old = max(0.0, old);

    float change = asfloat(changeBuf.Load(NUDGE(2)));
    float green = change * old.g;
    float3 tone = float3(
        mad(0.25, change * (old.b + old.r), 0.5 * green),
        change * ((old.r - old.b) * 0.5),
        mad(-0.25, change * old.b, mad(green, 0.5, -(0.25 * (change * old.r)))));
    float lower = 1.0 / mad(tone.x, white, 1.0);
    float3 was = select(lower == 0.0, 0.0, tone * lower);
    float3 gap = abs(mad(tone, lower, -now)) * light;
    float trust = mad(-(0.5 * mask.x), saturate(sqrt(mad(gap.z, gap.z, mad(gap.y, gap.y, gap.x * gap.x))) * 4.0), 1.0);
    float held = trust * share;
    held = mad(mad(-trust, share, min(blendCb[9].x, held)), mark, held);

    uint eyeAt = NUDGE(0);
    float4 a = asfloat(eyeBuf.Load4(eyeAt + 8)), b = asfloat(eyeBuf.Load4(eyeAt + 24));
    float3 c = asfloat(eyeBuf.Load3(eyeAt + 40));
    float chosen = select(itself, depth, nearest);
    float away = a.x * (1.0 / ((a.y + 1.0) - chosen));
    float2 ray = mad(uv, float2(2.0, -2.0), float2(-1.0, 1.0));
    float3 way = float3(
        mad(a.z, ray.x, mad(a.w, ray.y, b.x)),
        mad(b.y, ray.x, mad(b.z, ray.y, b.w)),
        mad(c.x, ray.x, mad(ray.y, c.y, c.z)));
    float3 spotNow = way * away, spotThen = mad(way, away, blendCb[3].xyz);
    float3 seen = viewCb[29].xyw
        + mad(viewCb[28].xyw, spotNow.z, mad(viewCb[27].xyw, spotNow.y, viewCb[26].xyw * spotNow.x));
    float3 turned = viewCb[25].xyw
        + mad(viewCb[24].xyw, spotThen.z, mad(viewCb[23].xyw, spotThen.y, viewCb[22].xyw * spotThen.x));
    float2 drift = past - mad(seen.xy * (1.0 / seen.z), float2(0.5, -0.5), 0.5);
    float own = max(LEAST, Length(blendCb[0].zw * (SCREEN * (blendCb[0].xy * drift))));
    float2 swing = mad(float2(-0.5, 0.5), turned.xy * (1.0 / turned.z), mad(blendCb[2].zw, half_, -0.5));
    swing = blendCb[0].xy * swing;
    float swung = max(LEAST, Length(blendCb[0].zw * (SCREEN * swing)));
    float travel = max(LEAST, Length(blendCb[0].zw * (SCREEN * motion)));

    bool quick = (kindTex.Load(int3(at, 0)).y & 23) == 16;
    float pace = max(saturate(own * select(quick, 10.0, 0.2)), saturate(0.05 * swung));
    float loose = select(marked, 1.0, select((asuint(blendCb[5].w) & 4) != 0, 2.5, 2.0));
    float width = mad(pace, select(marked, 0.5, 1.0) - loose, loose);
    float4 four = busyTex.GatherRed(smoothSamp, uv);
    float busy = saturate(10.0 * max(max(max(four.x, four.y), four.z), four.w));
    width = mad(busy, 0.5 - width, width);
    width = mad(min(blendCb[11].x, width) - width, mask.z, width);
    width = mad(0.25 - width, saturate(Length(swing) * mark), width);
    width = mad(saturate(0.01 * travel) * (0.25 - width), saturate(1.0 / 15.0 * -away + 1.0), width);

    float3 off = mad(tone, lower, -mean);
    float3 reach = abs(off) * abs(1.0 / mad(blendCb[9].z * spread, width, 1e-8));
    float most = max(max(reach.x, reach.y), reach.z);
    float3 clipped = select(1.0 < most, mad(off, 1.0 / most, mean), was);

    float lock = 0.0, lasting = 0.0, sharp = 0.0;
    if (calm)
    {
        float3 t0 = float3(tints[first], tints[first + SIDE], tints[first + 2 * SIDE]);
        float3 t1 = float3(tints[first + 1], tints[first + SIDE + 1], tints[first + 2 * SIDE + 1]);
        float3 t2 = float3(tints[first + 2], tints[first + SIDE + 2], tints[first + 2 * SIDE + 2]);
        float tintLow = min(min(min(min(min(min(min(min(t0.x, t0.y), t0.z), t1.x), t1.y), t1.z), t2.x), t2.y), t2.z);
        float tintHigh = max(max(max(max(max(max(max(max(t0.x, t0.y), t0.z), t1.x), t1.y), t1.z), t2.x), t2.y), t2.z);
        float tintSum = t0.x + t0.y + t0.z + t1.x + t1.y + t1.z + t2.x + t2.y + t2.z;
        float tintSquares = mad(t1.x, t1.x, mad(t0.z, t0.z, mad(t0.y, t0.y, t0.x * t0.x)));
        tintSquares = mad(t2.x, t2.x, mad(t1.z, t1.z, mad(t1.y, t1.y, tintSquares)));
        tintSquares = mad(t2.z, t2.z, mad(t2.y, t2.y, tintSquares));
        float scale = 1.0 / (tintHigh - tintLow);
        uint3 left = select(0.75 < abs(t0 - t1.y) * scale, 0, uint3(1, 2, 4));
        uint2 between = select(0.75 < abs(t1.xz - t1.y) * scale, 0, uint2(8, 32));
        uint3 right = select(0.75 < abs(t2 - t1.y) * scale, 0, uint3(64, 128, 256));
        uint alike = 16 | left.x | left.y | left.z | between.x | between.y | right.x | right.y | right.z;
        bool thin = and(and((alike & 495) != 495, (alike & 432) != 432), and((alike & 216) != 216, (alike & 27) != 27));
        thin = and(and(thin, (alike & 54) != 54), and(alike != 16, !marked));
        float fresh = select(thin, 1.0, 0.0);
        float tintMean = NINTH * tintSum;
        float tintSpread = sqrt(abs(mad(NINTH, tintSquares, -(tintMean * tintMean))));
        float born = saturate(saturate(3.0 * tintSpread) * fresh);
        float fading = max(speed, select(and(depth == 0.0, any(abs(blendCb[3]) > 0.0)), 1.0, 0.0));
        fading = max(fading, select(0.0 < mask.x, 1.0, 0.0));
        fading = max(max(max(0.1 * fresh, saturate(10.0 * mask.z)), select(0.0 < busy, 1.0, 0.0)), fading);
        lasting = select(fading == 1.0, 0.0, (1.0 - fading) * (1.0 / 3.0 + old.a));
        float kept = oldLockTex.SampleLevel(smoothSamp, mad(blendCb[0].zw, slide, uv), 0).x;
        lock = saturate(lasting) * mad(min(max(held, 0.0), 0.95), kept - born, born);
        sharp = select(0.1 < lock, 1.0, 0.0);
    }

    float strength = blendCb[9].w * held;
    float keep = max(max(0.0, float(asuint(blendCb[6].x))), sharp) * held * saturate(own * -2.0 + 1.0);
    float top = saturate(10.0 * -travel + 1.0) * saturate(499.99997 * -chosen + 1.0);
    top = mad(top, blendCb[9].y - blendCb[9].x, blendCb[9].x);
    top = mad(mad(0.98, strength, -top), sharp, top);
    float blend = max(min(strength, 0.0), min(max(strength, 0.0), top));
    float3 current = mad(strength, now - mean, mean);
    float3 mixed = mad(blend, mad(keep, was - clipped, clipped) - current, current);
    float3 final = select(and(all(past <= 1.0), all(0.0 <= past)), mixed, mean);
    float raised = 1.0 / mad(-final.x, white, 1.0);
    float3 colour = float3((final.y + final.x) - final.z, final.z + final.x, (final.x - final.y) - final.z);
    colour = exposure.y * select(or(raised == 0.0, colour == 0.0), 0.0, raised * colour);

    float4 layer = 0.0, pair = 0.0;
    if (asuint(blendCb[4].z) != 0)
    {
        bool still = (fixedTex.Load(int3(at, 0)).y & 128) != 0;
        int3 then = int3(int2(blendCb[0].xy * select(still, uv, past)), 0);
        bool anew = asuint(blendCb[6].x) != 0;
        layer = Unpacked(oldLayerTex.Load(then).x, asint(blendCb[4].w) < 0);
        pair = Unpacked(oldPairTex.Load(then).x, asint(blendCb[5].x) < 0);
        [branch]
        if (!anew)
        {
            layer = Steadied(layerTex, layer, uv, blendCb[5].y);
            pair = Steadied(pairTex, pair, uv, blendCb[5].z);
        }
    }

    shownTex[pixel] = float4(colour, soft.w);
    if (locks)
        lockTex[pixel] = lock;
    [branch]
    if (asuint(blendCb[6].z) != 0)
    {
        float3 bounded = min(max(colour, 0.0), BRIGHTEST);
        uint power = 0x7f800000 & (0x07804000 + asuint(max(max(max(1.52587890625e-05, bounded.r), bounded.g), bounded.b)));
        uint3 parts = asuint(asfloat(power) + bounded);
        packedTex[pixel] = asfloat((parts.b << 18 | (power << 4) + 0x10000000) | parts.g << 9 | (511 & parts.r));
    }
    else
        nextTex[pixel] = float4(colour, lasting);
    nextLayerTex[pixel] = layer;
    nextPairTex[pixel] = pair.xyxx;
}
