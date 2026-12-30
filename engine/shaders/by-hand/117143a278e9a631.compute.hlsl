// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define TURN 6.28318548
#define PER_TURN 0.159154937
#define QUARTER 1.57079637
#define THIRD 0.333333343
#define PER_BYTE 0.00392156886
#define NOTHING 1e-30

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer FrameCb : register(b128, space1) { float4 frameCb[4096]; };
cbuffer ViewCb : register(b129, space1) { float4 viewCb[4096]; };
cbuffer PassCb : register(b130, space1) { float4 passCb[4096]; };
ByteAddressBuffer eyeBuf : register(t128, space1);
Texture2D<float4> depthTex : register(t0, space4);
Texture2D<uint4> tileTex : register(t1, space4);
Buffer<float4> noiseBuf : register(t2, space4);
Texture2D<float4> facingTex : register(t3, space4);
Texture2D<float4> halfTex : register(t4, space4);
Texture2D<float4> motionTex : register(t5, space4);
Texture2D<float4> beforeTex : register(t6, space4);
Texture2D<uint4> kindTex : register(t7, space4);
RWTexture2D<float4> openTex : register(u0, space4);
RWTexture2D<float4> trustTex : register(u1, space4);
SamplerState nearSamp : register(s0, space0);
SamplerState softSamp : register(s1, space0);

struct Eye
{
    float2 lens;
    float2 span;
    float3 way;
    float2 at;
    float away;
    float fade;
};

struct Cut
{
    float2 bend;
    float open;
    float weight;
};

struct Blend
{
    float3 sum;
    float lengths;
    float weight;
    float least;
    float most;
};

groupshared float4 cells[64];
groupshared float3 measures[64];
groupshared uint trusts[2];

float Away(float2 lens, float depth) { return lens.x * rcp(lens.y + 1.0 - depth); }

float PerLength(float square) { return asfloat(0x5f3759df - (asint(square) >> 1)); }

float Within(float angle) { return angle * PER_TURN * TURN; }

float Folded(float angle)
{
    float turns = angle * PER_TURN;
    return (turns - round(turns)) * TURN;
}

float FoldedTwice(float angle)
{
    float turns = mad(angle, PER_TURN, -trunc(PER_TURN * angle));
    return (turns - round(turns)) * TURN;
}

float3 Facing(float3 bytes)
{
    float high = floor(0.0625 * bytes.y);
    float2 part = float2(mad(256.0, mad(-16.0, high, bytes.y), bytes.x), mad(16.0, bytes.z, high));
    float2 aside = mad(0.000488400517, part, -1.0);
    float up = 1.0 - abs(aside.x) - abs(aside.y);
    aside -= asfloat(asuint(saturate(-up)) | (asuint(aside) & 0x80000000));
    return float3(aside, up) * rsqrt(mad(up, up, mad(aside.x, aside.x, aside.y * aside.y)));
}

float Rise(Eye eye, float2 uv, float depth, float flat)
{
    float part = rcp(eye.lens.y + 1.0 - depth);
    float2 aside = mad(mad(eye.span + eye.span, uv, -eye.span), eye.lens.x * part, -eye.at);
    float deep = mad(eye.lens.x, part, -eye.away);
    float along = mad(deep, eye.way.z, mad(aside.x, eye.way.x, aside.y * eye.way.y));
    float per = PerLength(mad(deep, deep, mad(aside.x, aside.x, aside.y * aside.y)));
    float gone = abs(deep) * eye.fade;
    return mad(mad(along, -per, flat), saturate(gone * gone), per * along);
}

float Bend(float rise) { return mad(-0.698131025, rise * rise, -0.872663975); }

Cut Slice(Eye eye, float3 facing, float2 to, float2 uv[4], float4 depths)
{
    float3 way = eye.way;
    float3 across = float3(to.y * way.z, way.z * to.x, mad(to.x, way.y, -(to.y * way.x)));
    float off = mad(facing.z, across.z, mad(facing.x, across.x, facing.y * across.y));
    float per = PerLength(mad(across.z, across.z, mad(across.x, across.x, across.y * across.y)));
    float3 flat = float3(mad(per, -(off * across.x), facing.x), mad(off * across.y, per, -facing.y),
        mad(-(across.z * off), per, facing.z));

    float along = mad(to.x, way.x, to.y * way.y);
    float side = mad(-(way.z * along), flat.z,
        mad(mad(way.x, -along, to.x), flat.x, mad(way.y, -along, to.y) * flat.y));
    float square = mad(flat.z, flat.z, mad(flat.x, flat.x, flat.y * flat.y));
    float size = sqrt(square);
    float level = saturate(mad(flat.z, way.z, mad(flat.x, way.x, flat.y * way.y)) * rsqrt(square));
    float curve = mad(level, mad(level, mad(-0.0187292993, level, 0.0742610022), -0.212114394), 1.57072878);
    float tilt = sqrt(1.0 - level) * curve;
    float turn = side != 0.0 ? asfloat(asuint(tilt) | (asuint(side) & 0x80000000)) : 0.0;

    float more = turn + QUARTER;
    float less = turn - QUARTER;
    float2 low = float2(cos(Within(less)), cos(Within(more)));
    float back = max(max(Rise(eye, uv[0], depths.x, low.x), -1.0), Rise(eye, uv[1], depths.y, low.x));
    float ahead = max(max(Rise(eye, uv[2], depths.z, low.y), -1.0), Rise(eye, uv[3], depths.w, low.y));
    float2 edge = float2(max(-QUARTER, mad(-Bend(back), back, -more)), min(QUARTER, mad(Bend(ahead), ahead, -less)));
    float2 open = turn + edge;

    float2 once = turn + open;
    float2 twice = mad(open, 2.0, -turn);
    float2 thrice = mad(3.0, open, -turn);
    float2 single = float2(Folded(once.x), Folded(once.y));
    float2 triple = float2(FoldedTwice(thrice.x), FoldedTwice(thrice.y));
    float leaning = sin(Within(turn));

    Cut cut;
    float2 bend;
    bend.x = mad(6.0, sin(Within(edge.y)) + sin(Within(edge.x)),
        mad(-3.0, sin(single.y) + sin(single.x), mad(16.0, leaning, -sin(triple.x)) - sin(triple.y)));
    bend.y = mad(-3.0, cos(single.y) + cos(single.x), mad(8.0, level, -cos(triple.x)) - cos(triple.y));
    cut.bend = float2(0.0833333358, -0.0833333358) * bend;
    cut.open = mad((open.y + open.x) * 2.0, leaning,
        mad(2.0, level, -cos(Folded(twice.x)) - cos(Folded(twice.y))));
    cut.weight = mad(0.150000006, 1.0 - size, size);
    return cut;
}

float3 Open(Eye eye, float3 facing, float2 to[2], float2 uv[8], float depths[8])
{
    Cut first;
    Cut second;
    {
        float2 places[4] = { uv[0], uv[1], uv[2], uv[3] };
        first = Slice(eye, facing, to[0], places, float4(depths[0], depths[1], depths[2], depths[3]));
    }
    {
        float2 places[4] = { uv[4], uv[5], uv[6], uv[7] };
        second = Slice(eye, facing, to[1], places, float4(depths[4], depths[5], depths[6], depths[7]));
    }

    float level = max(eye.way.z, -1.0);
    float rest = level + 1.0;
    float square = mad(eye.way.y, eye.way.y, eye.way.x * eye.way.x);
    float per = rsqrt(max(square, NOTHING));
    float size = eye.way.z > -1.0 ? sqrt(square) : 0.0;
    float2 side = float2(eye.way.y, -eye.way.x) * per;
    float2 scale = mad(side * side, rest, -level);
    float both = side.x * rest * side.y;
    float2 lean = size * side;

    float2 a = first.bend.x * to[0];
    float2 b = second.bend.x * to[1];
    float3 one = float3(mad(first.bend.y, lean.y, mad(a.y, both, a.x * scale.x)),
        mad(first.bend.y, -lean.x, mad(a.y, scale.y, a.x * both)),
        mad(first.bend.y, -level, mad(a.y, lean.x, a.x * -lean.y)));
    float3 two = float3(mad(second.bend.y, lean.y, mad(b.y, both, b.x * scale.x)),
        mad(second.bend.y, -lean.x, mad(b.y, scale.y, b.x * both)),
        mad(second.bend.y, -level, mad(b.y, lean.x, b.x * -lean.y)));

    float3 sum = float3(mad(two.x, second.weight, one.x * first.weight),
        mad(one.y, first.weight, two.y * second.weight), mad(one.z, first.weight, two.z * second.weight));
    float open = max(0.01, 0.125 * mad(second.open, second.weight, first.open * first.weight));
    float3 world = float3(mad(-viewCb[0].z, sum.z, mad(viewCb[0].x, sum.x, -(viewCb[0].y * sum.y))),
        mad(-viewCb[1].z, sum.z, mad(viewCb[1].x, sum.x, -(viewCb[1].y * sum.y))),
        mad(-viewCb[2].z, sum.z, mad(viewCb[2].x, sum.x, -(viewCb[2].y * sum.y))));
    return world * open * rsqrt(max(mad(world.z, world.z, mad(world.x, world.x, world.y * world.y)), NOTHING));
}

float Reach(float away, bool marked)
{
    float scale = passCb[12].y;
    float kind = marked ? passCb[12].w : passCb[12].z;
    float whole = scale * kind;
    float least = max(min(whole, 1.0), min(max(whole, 1.0), passCb[13].x));
    float power = 1.44269502 * min(10.0, 0.02 * away);
    float up = exp2(power);
    float down = exp2(-power);
    float share = saturate((up - down) * rcp(up + down));
    return mad(share * share, mad(scale, kind, -least), least);
}

float Fit(float away, float per, float other) { return saturate(6.66666651 * -(abs(away - other) * per) + 1.0); }

void Add(inout Blend blend, uint cell, float other, float limit)
{
    float4 there = cells[cell];
    float3 measure = measures[cell];
    [flatten] if (limit > there.w)
    {
        float fit = Fit(there.w, measure.z, other);
        blend.sum = mad(fit * there.xyz, measure.y, blend.sum);
        blend.lengths = mad(measure.x, fit, blend.lengths);
        blend.weight = fit + blend.weight;
        blend.least = min(blend.least, measure.x);
        blend.most = max(blend.most, measure.x);
    }
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 inGroup : SV_GroupThreadID, uint cell : SV_GroupIndex)
{
    uint y = id.y;
    uint x = id.x << 1 | (y & 1);
    uint onEye = (ud[1].z & 3) << 2;
    float2 lens = asfloat(eyeBuf.Load2(8 + onEye));
    float limit = asfloat(eyeBuf.Load(56 + onEye));
    float4 sizes = asfloat(eyeBuf.Load4(68 + onEye));
    float4 grid = passCb[1];

    uint2 from = uint2(sizes.xy * (grid.zw * float2(x, y)));
    uint2 fromOther = uint2(uint(sizes.x * (grid.z * float(x ^ 1))), from.y);
    float depth = abs(depthTex.Load(uint3(from, 0)).x);
    float other = Away(lens, abs(depthTex.Load(uint3(fromOther, 0)).x));
    uint tile = tileTex.Load(uint3(from >> 4, 0)).x;
    uint word = asuint(noiseBuf.Load((x & 127) | (y & 127) << 7 | (asuint(passCb[2].z) & 7) << 14).x);
    float4 bytes = 255.0 * facingTex.Load(uint3(x, y, 0));
    float2 moved = motionTex.Load(uint3(x, y, 0)).xy;

    bool corner = and((inGroup.x & 3) == 0, inGroup.y == 0);
    if (corner)
        trusts[inGroup.x >> 2] = 0;

    float away = Away(lens, depth);
    float perAway = rcp(max(1e-5, away));
    bool tiled = and(asuint(frameCb[157].z) != 0, asuint(frameCb[157].w) != 0);
    bool empty = or(depth == 0.0, and(tiled, tile != 0));
    float3 open = 0.0;
    float kind = -1.0;
    if (!empty)
    {
        float2 mid = float2(x, y) + 0.5;
        Eye eye;
        eye.lens = lens;
        eye.away = away;
        eye.fade = passCb[15].w * rcp(away);
        eye.span = rcp(float2(viewCb[4].x, viewCb[5].y));
        eye.at = mad(grid.zw * mid, eye.span + eye.span, -eye.span) * away;
        float per = rsqrt(mad(-away, -away, mad(eye.at.y, eye.at.y, eye.at.x * eye.at.x)));
        eye.way = float3(per * -eye.at.x, per * -eye.at.y, -away * per);

        float first = 0.5 + float(word & 255);
        float part = 0.001953125 * (0.5 + float((word >> 8) & 255));
        float reach = Reach(away, bytes.w >= 128.0);
        float2 radius = mad(float2(part * part, (part + 0.5) * (part + 0.5)), reach, 1.3);
        float angle = 0.00613592332 * first;
        float turned = Within(mad(0.00613592332, first, QUARTER));
        float2 to[2] = { float2(cos(angle), sin(angle)), float2(cos(turned), sin(turned)) };

        float2 uv[8];
        float depths[8];
        [unroll] for (uint n = 0; n < 8; ++n)
        {
            float2 aside = round(radius[n & 1] * to[n >> 2]);
            uv[n] = grid.zw * ((n & 2) != 0 ? aside + mid : mid - aside);
            depths[n] = halfTex.SampleLevel(nearSamp, uv[n], 0.0).x;
        }

        float2 place = mid + moved;
        int2 texel = int2(place);
        float4 old = abs(beforeTex.GatherRed(softSamp, sizes.zw * place));
        uint named = kindTex.Load(int3(texel, 0)).x;
        bool inside = and(and((texel.x | texel.y) > -1, asuint(passCb[2].x) != 0),
            and(grid.x > float(texel.x), grid.y > float(texel.y)));
        float4 change = old - away;
        float4 pushed = abs(passCb[16].w + change);
        change = abs(change);
        float still = max(max(max(change.x, change.y), change.z), change.w);
        float driven = max(max(max(pushed.x, pushed.y), pushed.z), pushed.w);
        bool same = and(0.125 > min(still, driven) * perAway, all(limit > old));
        kind = and(inside, same) ? float((named >> 4) & 3) : -1.0;

        float3 facing = Facing(bytes.xyz);
        float3 turnedFacing = float3(
            mad(viewCb[8].z, facing.z, mad(viewCb[8].y, facing.y, viewCb[8].x * facing.x)),
            mad(viewCb[9].z, facing.z, mad(viewCb[9].y, facing.y, viewCb[9].x * facing.x)),
            -mad(viewCb[10].z, facing.z, mad(viewCb[10].y, facing.y, viewCb[10].x * facing.x)));
        open = Open(eye, turnedFacing, to, uv, depths);
    }

    float square = mad(open.z, open.z, mad(open.y, open.y, open.x * open.x));
    float3 measure = float3(sqrt(square), rsqrt(square), perAway);
    cells[cell] = float4(open, away);
    measures[cell] = measure;
    GroupMemoryBarrierWithGroupSync();

    float3 mixed = 0.0;
    if (!empty)
    {
        float fit = limit > away ? Fit(away, perAway, other) : 0.0;
        Blend blend;
        blend.sum = fit * open * min(measure.y, 1e30);
        blend.lengths = measure.x * fit;
        blend.weight = fit;
        blend.least = measure.x;
        blend.most = measure.x;
        uint row = cell & 56;
        uint column = cell & 7;
        Add(blend, row | ((y & 1) != 0 ? max(column, 1) - 1 : min(column + 1, 7)), other, limit);
        Add(blend, min(row + 8, 56) | column, other, limit);
        Add(blend, (max(row, 8) - 8) | column, other, limit);

        mixed = open;
        if (blend.weight > 0.0)
        {
            float part = rcp(blend.weight);
            float3 sum = blend.sum * part;
            float lengths = blend.lengths * part;
            float per = rsqrt(max(mad(sum.z, sum.z, mad(sum.x, sum.x, sum.y * sum.y)), NOTHING));
            mixed = lengths != 0.0 ? lengths * sum * per : 0.0;
        }

        float trust = 1.0;
        if (kind >= 0.0)
        {
            float2 limits = passCb[11].zw;
            float past = abs(mad(THIRD, kind, -clamp(THIRD * kind, blend.least, blend.most))) - limits.y;
            trust = saturate(rcp(limits.x - limits.y) * past);
        }
        InterlockedAdd(trusts[inGroup.x >> 2], 0x00ff0000 | uint(255.0 * trust));
    }
    openTex[uint2(x, y)] = float4(mad(open, 0.5, 0.5), 0.0);
    openTex[uint2(x ^ 1, y)] = float4(mad(mixed, 0.5, 0.5), 0.0);
    GroupMemoryBarrierWithGroupSync();

    if (corner)
    {
        float trust = 1.0;
        if (!empty)
        {
            uint total = trusts[inGroup.x >> 2];
            trust = saturate(PER_BYTE * float(total & 0xffff) * rcp(PER_BYTE * float(total >> 16)));
        }
        trustTex[uint2(id.x >> 2, y >> 3)] = float4(trust, away, 0.0, 0.0);
    }
}
