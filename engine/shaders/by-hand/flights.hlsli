// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "births.hlsli"

#define IN_THE_WORLD 1
#define MOSTLY_ROUND 0x38d1b717
#define ADDED_FORCE 2
#define SETTLED 4
#define BLOWN 0x200000
#define TURNED 0x400000
#define TURNED_AWAY 0x1000000
#define TOWARDS_A_PLACE 0x2000000
#define CARRIED_ALONG 0x4000000
#define MOST_TRIES 20
#define IN_BOXES 0
#define IN_A_BALL 1
#define ON_A_RING 2

cbuffer CurvesCb : register(b129, space1) { uint4 curvesCb[4096]; };
Texture2D<float4> curveTex : register(t1, space4);
Texture2D<float4> layerTex : register(t9, space4);
Buffer<float4> guideBuf : register(t10, space4);
Buffer<float4> shareBuf : register(t11, space4);
SamplerState tableSamp : register(s0, space0);

struct Speed
{
    float3 way;
    float size;
};

struct Start
{
    float3 at;
    float3 facing;
    float along;
    bool inside;
};

struct Shade
{
    float4 base;
    float4 times;
};

float3 Thrown(Start start, float3 way, float pull);

uint EmitterWord(uint offset) { return EmitterWords(offset).x; }

float3 EmitterFloat3(uint offset) { return asfloat(EmitterWords(offset)); }

Rows EmitterRows(uint offset) { return ReadRows(emitterBuf, OWNER * EMITTER + offset, (ud[2].z >> 24) & 12); }

float3 Each(float3 a, float3 b) { return float3(Times(a.x, b.x, true), Times(a.y, b.y, true), Times(a.z, b.z, true)); }

float4 Each(float4 a, float4 b) { return float4(Each(a.xyz, b.xyz), Times(a.w, b.w, true)); }

float InOrder(float3 a, float3 b) { return mad(a.z, b.z, mad(a.y, b.y, Times(a.x, b.x, true))); }

float FromTheMiddle(float3 a, float3 b) { return mad(a.z, b.z, mad(a.x, b.x, Times(a.y, b.y, true))); }

float3 InOrder(Rows rows, float3 v) { return float3(InOrder(rows.x.xyz, v), InOrder(rows.y.xyz, v), InOrder(rows.z.xyz, v)); }

float3 FromTheMiddle(Rows rows, float3 v)
{
    return float3(FromTheMiddle(rows.x.xyz, v), FromTheMiddle(rows.y.xyz, v), FromTheMiddle(rows.z.xyz, v));
}

float3 Placed(Rows rows, float3 v)
{
    float3 at;
    at.x = mad(v.x, rows.x.x, mad(v.y, rows.x.y, mad(v.z, rows.x.z, rows.x.w)));
    at.y = mad(v.x, rows.y.x, mad(v.y, rows.y.y, mad(v.z, rows.y.z, rows.y.w)));
    at.z = mad(v.x, rows.z.x, mad(v.y, rows.z.y, mad(v.z, rows.z.z, rows.z.w)));
    return at;
}

float Angle(float turns) { return (turns - round(turns)) * 6.28318548202514648; }

Speed SpeedOf(float3 v, float3 otherwise)
{
    float squared = mad(v.z, v.z, mad(v.x, v.x, v.y * v.y));
    Speed speed;
    speed.way = otherwise;
    speed.size = 0.0;
    if (asfloat(MOSTLY_ROUND) <= squared)
    {
        speed.way = Scaled(v, rsqrt(squared));
        speed.size = sqrt(squared);
    }
    return speed;
}

uint Seeded(uint mixed)
{
    uint a = Spread(mixed * 0x915f77f5 + 0xd081c5e3, 0xf9bd69f4);
    return a ^ (a >> 16);
}

uint3 Three(uint key, uint hash, uint which)
{
    uint a = Stirred(SEED, which, SALT);
    uint x = Stirred(a, key, hash);
    uint y = Stirred(x, key, a);
    uint z = Folded(Stirred(x, y, key));
    x = Folded(x);
    y = Folded(y);
    uint3 three;
    three.x = Stirred(y, z, x);
    three.y = Stirred(three.x, z, y);
    three.z = Stirred(three.x, three.y, z);
    return three & 0xffffff;
}

float2 Two(uint hash, uint which)
{
    uint a = Stirred(SEED, which, SALT);
    uint x = Stirred(SEED, a, hash);
    uint y = Folded(Stirred(SEED, x, a));
    uint first = Stirred(SEED, y, Folded(x));
    uint second = Stirred(SEED, first, y);
    return UNIT * float2((first & 0xffffff) ^ (first >> 12), (second & 0xffffff) ^ (second >> 12));
}

float3 OnARing(uint roll, uint key, uint hash, float3 inner, float3 outer)
{
    float3 drawn = float3(Three(key, hash, 16));
    float angle = Angle(mad(UNIT, drawn.x, -trunc(UNIT * drawn.x)));
    float along = UNIT * drawn.y;
    float high = mad(outer.y + outer.y, along, -outer.y);
    float2 far = float2(Times(outer.x, cos(angle), true), Times(outer.z, sin(angle), true));
    float2 near = float2(Times(inner.x, cos(angle), true), Times(inner.z, sin(angle), true));
    float squared = mad(far.y, far.y, far.x * far.x);
    float hole = Times(select(abs(high) <= inner.y, 1.0, 0.0), sqrt(mad(near.y, near.y, near.x * near.x)), true);
    if (!(inner.x < outer.x) && !(inner.z < outer.z))
    {
        hole = 0.0;
        high = mad(along, outer.y - inner.y, inner.y);
        high = select(0.5 > UNIT * Chance(roll, 17), high, -high);
    }
    float by = rsqrt(squared);
    float reach = mad(sqrt(UNIT * drawn.z), sqrt(squared) - hole, hole);
    bool open = asfloat(MOSTLY_ROUND) < squared;
    float2 way = float2(select(open, Times(by, far.x, true), 0.0), select(open, Times(by, far.y, true), 0.0));
    return float3(Times(way.x, reach, true), high, Times(way.y, reach, true));
}

float3 InBoxes(uint roll, uint key, uint hash, float3 inner, float3 outer)
{
    uint boxes = EmitterWord(200);
    if (!boxes)
        return 0.0;
    float3 box = EmitterFloat3(216 + (roll % boxes << 4));
    float3 sides = UNIT * float3(Three(key, hash, 18));
    float3 within = UNIT * float3(Three(key, hash, 19));
    uint3 rolled = uint3(Mixed(asuint(sides.x) ^ roll), Mixed(asuint(sides.y) ^ roll), Mixed(asuint(sides.z) ^ roll));
    return Each(mad(within, mad(-box, inner, outer), Each(inner, box)), mad(float3(rolled & 1), 2.0, -1.0));
}

float3 InABall(uint key, uint hash, float inner, float outer)
{
    float3 drawn = float3(Three(key, hash, 20));
    float high = mad(asfloat(0x34000000), drawn.y, -1.0);
    float flat = abs(high);
    float bent = mad(flat, asfloat(0xbc996e30), asfloat(0x3d981627));
    bent = mad(flat, mad(flat, bent, asfloat(0xbe593484)), asfloat(0x3fc90da4));
    float edge = sqrt(1.0 - flat);
    float down = select(0.0 <= high, edge * bent, mad(-edge, bent, asfloat(0x40490fdb)));
    float around = Angle(mad(UNIT, drawn.x, -trunc(UNIT * drawn.x)));
    down = Angle(mad(down, asfloat(0x3e22f983), -trunc(asfloat(0x3e22f983) * down)));
    float3 way = float3(Times(sin(down), cos(around), true), Times(sin(down), sin(around), true), cos(down));
    way = Scaled(way, rsqrt(mad(way.z, way.z, mad(way.x, way.x, way.y * way.y))));
    return Scaled(way, mad(exp2(asfloat(0x3eaaaaab) * log2(UNIT * drawn.z)), outer - inner, inner));
}

uint ByShare(float chance)
{
    uint at = uint(int(Times(float(EmitterWord(440)), chance, true)));
    at = asuint(guideBuf.Load(min(at, LAST_ENTRY)).x);
    uint shares = EmitterWord(444);
    for (uint tries = 0; tries < MOST_TRIES && at < shares; tries++, at++)
        if (!(shareBuf.Load(min(at, LAST_ENTRY)).x < chance))
            break;
    at--;
    return at < shares && at < EmitterWord(448) ? at : 0;
}

float3 OnAMesh(uint roll, uint hash, uint number, Emitter emitter, float3 inner, float3 outer)
{
    Part part = ReadPart(partBuf, 0, (ud[2].z >> 20) & 12);
    float2 chances = Two(hash, 21);
    uint which = number + EmitterWord(560) + EmitterWord(580);
    if (!(emitter.flags & ADDED_FORCE))
        which = ByShare(chances.x);
    else if (part.bones.x)
        which %= part.bones.x;
    float3 weights = Weights(Rolled(roll, 0x220130b0, 0xbaa3426d), emitter.flags & MIDDLE_OF_ALL);
    Block list = Opened(part.mesh.x & 0x7ffffff);
    bool compact = part.flags & COMPACT;
    uint2 head = compact ? list.bytes.Load2(In(0, list.shift)) : 0;
    uint3 indices = Indices(list, part.mesh.x & 0x7ffffff, head, which, compact);
    Corners at = ReadCorners(Opened(part.mesh.y & 0x7ffffff), part, indices);
    return Each(mad(outer - inner, chances.y, inner) * 2.0, Between(at, weights));
}

float3 From(uint mixed, uint number, Emitter emitter)
{
    uint roll = Seeded(mixed);
    uint hash = Stirred(SEED, roll, SALT);
    uint key = Stirred(SEED, Stirred(SEED, roll, 0x4cdf5a75), SALT);
    float3 inner = EmitterFloat3(188);
    float3 outer = EmitterFloat3(204);
    uint kind = EmitterWord(4);
    if (kind == ON_A_RING)
        return OnARing(roll, key, hash, inner, outer);
    if (kind == IN_BOXES)
        return InBoxes(roll, key, hash, inner, outer);
    if (kind == IN_A_BALL)
        return InABall(key, hash, inner.x, outer.x);
    return OnAMesh(roll, hash, number, emitter, inner, outer);
}

Shade Curve(uint number, float along)
{
    Shade shade;
    shade.base = curveTex.Load(int3(number & 15, number >> 4, 0));
    shade.times = 1.0;
    if (isnan(shade.base.x))
    {
        float row = isnan(shade.base.z) ? 0.0 : asfloat(0x3a83126f) * shade.base.z;
        shade.base = curveTex.SampleLevel(tableSamp, float2(along, row + shade.base.w), 0.0);
    }
    return shade;
}

void Lay(inout Shade shade, float4 under, uint layer, uint number, float along, uint3 last)
{
    uint bit = 1u << (number & 31);
    if (!(EmitterWord(1256 + layer * 4) & bit))
        return;
    float share = layerTex.Load(int3(((number << 2) & 12) + (layer >> 2), number >> 2, 0))[layer & 3];
    if (share == 0.0)
        return;
    float4 value = layerTex.SampleLevel(tableSamp, float2(along, share), 0.0);
    uint place = layer + 1;
    uint word = place >> 2 == 1 ? last.y : place >> 2 == 2 ? last.z : last.x;
    float by = saturate(asfloat(0x3b808081) * float((word >> ((place & 3) << 3)) & 0xff));
    bool scales = EmitterWord(1352 + layer * 4) & bit;
    shade.base = mad(value - under, select(scales, 0.0, by), shade.base);
    shade.times = Each(mad(value - 1.0, select(scales, by, 0.0), 1.0), shade.times);
}

Shade Layered(uint number, float along, uint3 last)
{
    Shade shade = Curve(number, along);
    float4 under = shade.base;
    uint layers = EmitterWord(1252);
    uint own = EmitterWord(1400);
    for (uint layer = 0; layer < min(layers, MOST_ROUNDS); layer++)
        if (layer != own)
            Lay(shade, under, layer, number, along, last);
    if (own < layers)
        Lay(shade, shade.base, own, number, along, last);
    return shade;
}

float3 Forced(uint mixed, float along, uint rules, uint3 last)
{
    Shade first = Layered(curvesCb[0].x, along, last);
    Shade second = Layered(curvesCb[0].y, along, last);
    float3 force = Each(first.times.xyz, first.base.xyz);
    force = mad(mad(second.times.xyz, second.base.xyz, -force), UNIT * Chance(mixed, 0), force);
    uint space = EmitterWord(916);
    if (space == 1 || space == 2)
        force = InOrder(EmitterRows(space == 1 ? 264 : 16), force);
    force = Each(EmitterFloat3(904), force);
    return rules & ADDED_FORCE ? Scaled(force, EmitterFloat(612)) : force;
}

void Blow(inout float3 at, inout float3 from, inout float3 push, inout Speed speed, uint mixed, float along, float late,
    uint rules, uint3 last)
{
    Shade shade = Layered(curvesCb[2].x, along, last);
    float chance = UNIT * Chance(mixed, 46);
    float power = EmitterFloat(1084);
    float2 blown = float2(Times(shade.times.x, shade.base.x, true), Times(shade.times.z, shade.base.z, true));
    blown = mad(mad(shade.times.yw, shade.base.yw, -blown), chance, blown);
    float drag = Times(power, blown.x, true);
    float3 gust = Scaled(EmitterFloat3(1088), Times(power, blown.y, true));
    float3 way = EmitterFloat3(1072);
    Rows around = EmitterRows(1008);
    if (rules & TOWARDS_A_PLACE)
    {
        way = (-at - way) + Placed(around, at);
        push = FromTheMiddle(around, push);
    }
    float3 moved = Scaled(mad(way - gust, drag, gust), late);
    float3 flat = EmitterFloat2(1104).xxy;
    at = mad(flat, moved, at);
    from = mad(flat, moved, from);
    if (rules & CARRIED_ALONG)
    {
        float3 velocity = Scaled(speed.way, speed.size);
        float3 turned = mad(-speed.size, speed.way, FromTheMiddle(around, velocity));
        speed = SpeedOf(mad(flat, Scaled(turned, Times(drag, late, true)), velocity), speed.way);
    }
}

float3 TurnedWay(float3 way, uint mixed, uint rules)
{
    Rows rows = EmitterRows(452);
    float2 most = EmitterFloat2(532);
    float degrees = mad(UNIT * (most.y - most.x), Chance(mixed, 9), most.x);
    float angle = Angle(mad(asfloat(0x3b360b60), degrees, -trunc(asfloat(0x3b360b60) * degrees)));
    float s = sin(angle);
    float c = cos(angle);
    float3 own;
    own.x = InOrder(float3(rows.x.x, rows.y.x, rows.z.x), way);
    own.y = InOrder(float3(rows.x.y, rows.y.y, rows.z.y), way);
    own.z = InOrder(float3(rows.x.z, rows.y.z, rows.z.z), way);
    uint axis = EmitterWord(540);
    Rows spin = (Rows)0;
    spin.x.x = 1.0;
    spin.y.y = 1.0;
    spin.z.z = 1.0;
    if (axis == 0)
    {
        spin.y.yz = float2(c, 0.0 - s);
        spin.z.yz = float2(s, c);
    }
    else if (axis == 1)
    {
        spin.x.xz = float2(c, 0.0 - s);
        spin.z.xz = float2(s, c);
    }
    else
    {
        spin.x.xy = float2(c, 0.0 - s);
        spin.y.xy = float2(s, c);
    }
    own = InOrder(spin, own);
    if (rules & TURNED_AWAY)
    {
        float3 pole = EmitterFloat3(516);
        float size = sqrt(mad(own.z, own.z, mad(own.y, own.y, own.x * own.x)));
        float3 side;
        side.x = mad(own.y, pole.z, -Times(pole.y, own.z, true));
        side.y = mad(own.z, pole.x, -Times(pole.z, own.x, true));
        side.z = mad(own.x, pole.y, -Times(pole.x, own.y, true));
        float3 away;
        away.x = mad(side.z, pole.y, -Times(pole.z, side.y, true));
        away.y = mad(side.x, pole.z, -Times(pole.x, side.z, true));
        away.z = mad(side.y, pole.x, -Times(pole.y, side.x, true));
        own = Scaled(Scaled(away, size), rsqrt(mad(away.z, away.z, mad(away.x, away.x, away.y * away.y))));
    }
    return InOrder(rows, own);
}

void Fly(Birth birth, uint mixed, Emitter emitter, Start start)
{
    float2 times = EmitterFloat2(392);
    float moment = mad(times.y, Times(float(birth.rank), 1.0 / float(birth.born), true), times.x);
    float3 old = EmitterFloat3(360);
    float3 now = EmitterFloat3(376);
    float3 travel = mad(old - now, moment, now - old);
    float3 offset = Placed(EmitterRows(140), From(mixed, birth.number, emitter));
    if (emitter.flags & IN_THE_WORLD)
        offset = ((start.at - travel) + offset) - float3(EmitterFloat(28), EmitterFloat(44), EmitterFloat(60));
    Speed speed = SpeedOf((travel - start.at) + offset, float3(0.0, 0.0, 1.0));

    float2 pulls = EmitterFloat2(320);
    float2 speeds = EmitterFloat2(328);
    float chance = UNIT * Chance(mixed, 23);
    float pull = Times(mad(chance, pulls.y - pulls.x, pulls.x), speed.size, true);
    speed = SpeedOf(mad(EmitterFloat3(344), mad(speeds.y - speeds.x, chance, speeds.x), Thrown(start, speed.way, pull)), speed.way);
    float3 velocity = Scaled(speed.way, speed.size);

    uint rules = EmitterWord(600);
    float2 lives = EmitterFloat2(312);
    float span = EmitterFloat(552);
    float life = mad(UNIT * Chance(mixed, 24), lives.y - lives.x, lives.x);
    float spent = rules & SPENT_BY_DRAW ? Times(UNIT * life, Chance(mixed, 25), true) : Times(span, moment, true);
    float2 frames = EmitterFloat2(400);
    uint frame = uint(floor(mad(UNIT * Chance(mixed, 26), frames.y - frames.x, frames.x + 0.5)));
    float3 push = rules & PUSHED_BY_SPEED ? velocity : start.facing;
    uint3 last = EmitterWords(1240);

    float late = 1.0 - moment;
    float rest = Times(span, late, true);
    float strength = EmitterFloat(616);
    float pace = Times(strength, rest, true);
    float force = Times(last.x & SETTLED ? 0.0 : 1.0, pace, true);
    speed = SpeedOf(mad(force, Forced(mixed, rest, rules, last), velocity), speed.way);
    float3 at = mad(Scaled(speed.way, pace), speed.size, start.at);
    float3 from = start.at;
    if (rules & BLOWN && !(last.x & SETTLED && EmitterWord(604) & 1))
        Blow(at, from, push, speed, mixed, rest, late, rules, last);
    float3 way = rules & TURNED ? TurnedWay(speed.way, mixed, rules) : speed.way;

    uint to = birth.slot * PARTICLE;
    uint shift = (ud[2].z >> 28) & 12;
    particleBuf.Store3(In(to, shift), asuint(at));
    particleBuf.Store3(In(to + 12, shift), asuint(from));
    particleBuf.Store3(In(to + 24, shift), asuint(push));
    particleBuf.Store4(In(to + 36, shift), asuint(float4(way, speed.size)));
    particleBuf.Store4(In(to + 52, shift), uint4(FULL, mixed, 0, asuint(life)));
    particleBuf.Store2(In(to + 68, shift), uint2(asuint(spent + rest), (frame << 8) | frame));
    particleBuf.Store3(In(to + 76, shift), uint3(last.x | (start.inside ? INSIDE : OUTSIDE), last.yz));
    particleBuf.Store2(In(to + 88, shift), uint2(Look(), asuint(strength)));
}
