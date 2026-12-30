// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "place.hlsli"

#define LEAST_BYTE 0x1000000
#define NONE 0xffffffff
#define WAVE 32
#define TURNS 4096
#define TINY 1e-07
#define NEAREST 1e-05
#define FARTHEST 3.40282347e+38
#define CASCADE 0x78

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer SightCb : register(b128, space1) { float4 sightCb[4096]; };
ByteAddressBuffer depthBuf : register(t128, space1);
ByteAddressBuffer strideBuf : register(t255, space1);
ByteAddressBuffer bigBuf : register(t5, space4);
ByteAddressBuffer batchBuf : register(t6, space4);
RWByteAddressBuffer pieceBuf : register(u0, space4);
RWByteAddressBuffer drawBuf : register(u1, space4);
RWByteAddressBuffer totalBuf : register(u2, space4);
RWByteAddressBuffer bucketBuf : register(u3, space4);
#if TREES
ByteAddressBuffer screenBuf : register(t129, space1);
ByteAddressBuffer typeBuf : register(t7, space4);
ByteAddressBuffer kindBuf : register(t8, space4);
RWByteAddressBuffer markBuf : register(u4, space4);
#endif

struct Batch
{
    uint view;
    uint walls;
    uint shape;
    uint4 lists;
    uint flatList;
    uint draws;
    uint slot;
    uint objects;
    uint bits;
    uint kind;
    uint first;
    uint count;
    uint set;
    uint base;
    uint meshes;
    uint split;
    uint counters;
};

struct Shape
{
    float2 nears;
    float4 ball;
    float3 low;
    float3 high;
    float3 widths;
    float2 flatWidths;
    bool snaps;
    float4 steps;
    float4 fades;
    uint first;
    uint4 ends;
    uint lastEnd;
    uint each;
    uint bucket;
};

struct Sight
{
    float flip;
    uint count;
    float4 planes[8];
    float3 eye;
    uint tests;
    float number;
    float push;
    float farther;
    float grown;
    uint beyond;
    uint more;
    uint2 pictures;
    float2 areas;
};

struct Walls
{
    float flip;
    uint count;
    float4 planes[8];
    float3 eye;
    uint tests;
    float number;
    float3 rows[3];
    float4 lens[4];
    uint2 pictures;
};

struct Thing
{
    Place place;
    float2 sizes;
    uint fading;
};

struct Round
{
    float3 middle;
    float3 extent;
    float3 at;
    float reach;
    float3 near;
    float3 seen;
    float box;
};

struct Square
{
    float2 corner;
    float2 size;
    float depth;
};

struct Picture
{
    uint slot;
    float2 texels;
    float last;
};

struct Sweep
{
    bool passes;
    bool asks;
    Square first;
    Square last;
};

uint BigShift() { return (ud[2].z >> 18) & 12; }

float4 Four(uint at) { return asfloat(bigBuf.Load4(at)); }

float2 Two(uint at) { return asfloat(bigBuf.Load2(at)); }

float Along(float3 a, float3 b) { return mad(a.z, b.z, mad(a.x, b.x, a.y * b.y)); }

float Gap(float4 plane, float flip, float3 at)
{
    float3 side = plane.xyz * flip;
    return mad(side.z, at.z, mad(plane.w, flip, mad(side.x, at.x, side.y * at.y)));
}

float Over(float4 plane, float3 at) { return mad(plane.x, at.x, mad(plane.y, at.y, mad(plane.z, at.z, plane.w))); }

Batch BatchAt(uint at)
{
    uint4 a = bigBuf.Load4(at);
    uint4 b = bigBuf.Load4(at + 16);
    uint4 c = bigBuf.Load4(at + 32);
    uint4 d = bigBuf.Load4(at + 48);
    uint4 e = bigBuf.Load4(at + 64);
    uint3 f = bigBuf.Load3(at + 80);
    Batch batch;
    batch.view = a.x;
    batch.walls = a.y;
    batch.shape = a.z;
    batch.lists = uint4(a.w, b.xyz);
    batch.flatList = b.w;
    batch.draws = c.y;
    batch.slot = c.z;
    batch.objects = c.w;
    batch.bits = d.y;
    batch.kind = d.z;
    batch.first = d.w;
    batch.count = e.x;
    batch.set = e.y;
    batch.base = e.z;
    batch.meshes = e.w;
    batch.split = f.x;
    batch.counters = f.z;
    return batch;
}

Shape ShapeAt(uint at)
{
    float4 a = Four(at);
    float4 b = Four(at + 16);
    float4 c = Four(at + 32);
    float4 d = Four(at + 48);
    float4 e = Four(at + 64);
    float4 f = Four(at + 80);
    float4 g = Four(at + 96);
    uint4 h = bigBuf.Load4(at + 112);
    uint3 i = bigBuf.Load3(at + 128);
    Shape shape;
    shape.nears = a.xy;
    shape.ball = float4(a.zw, b.xy);
    shape.low = float3(b.zw, c.x);
    shape.high = c.yzw;
    shape.widths = d.xyz;
    shape.flatWidths = float2(d.w, e.x);
    shape.snaps = asuint(e.y) & 1;
    shape.steps = float4(e.zw, f.xy);
    shape.fades = float4(f.zw, g.xy);
    shape.first = asuint(g.z);
    shape.ends = uint4(asuint(g.w), h.xyz);
    shape.lastEnd = h.w;
    shape.each = i.x;
    shape.bucket = i.z;
    return shape;
}

Sight SightAt(uint at)
{
    Sight sight;
    float2 head = Two(at);
    [unroll] for (uint i = 0; i < 8; ++i)
        sight.planes[i] = Four(at + 8 + 16 * i);
    float4 eye = Four(at + 0x108);
    float2 number = Two(at + 0x118);
    float4 scales = Four(at + 0x368);
    uint more = bigBuf.Load(at + 0x378);
    float4 rest = Four(at + 0x39c);
    sight.flip = head.x;
    sight.count = asuint(head.y);
    sight.eye = eye.xyz;
    sight.tests = asuint(eye.w);
    sight.number = number.x;
    sight.push = number.y;
    sight.farther = scales.x;
    sight.grown = scales.y;
    sight.beyond = asuint(scales.w);
    sight.more = more;
    sight.pictures = asuint(rest.xy);
    sight.areas = rest.zw;
    return sight;
}

Walls WallsAt(uint at)
{
    Walls walls;
    float2 head = Two(at);
    [unroll] for (uint i = 0; i < 8; ++i)
        walls.planes[i] = Four(at + 8 + 16 * i);
    float4 eye = Four(at + 0x108);
    float number = Two(at + 0x118).x;
    float4 a = Four(at + 0x120);
    float4 b = Four(at + 0x130);
    float4 c = Four(at + 0x140);
    float4 d = Four(at + 0x150);
    float4 e = Four(at + 0x160);
    float4 f = Four(at + 0x170);
    float g = Two(at + 0x180).x;
    walls.pictures = bigBuf.Load2(at + 0x39c);
    walls.flip = head.x;
    walls.count = asuint(head.y);
    walls.eye = eye.xyz;
    walls.tests = asuint(eye.w);
    walls.number = number;
    walls.rows[0] = a.xyz;
    walls.rows[1] = float3(a.w, b.xy);
    walls.rows[2] = float3(b.zw, c.x);
    walls.lens[0] = float4(c.yzw, d.x);
    walls.lens[1] = float4(d.yzw, e.x);
    walls.lens[2] = float4(e.yzw, f.x);
    walls.lens[3] = float4(f.yzw, g);
    return walls;
}

Thing ThingAt(Batch batch, uint index)
{
    float4 a = 0.0;
    float4 b = 0.0;
    float4 c = 0.0;
    float4 d = 0.0;
    if (batch.slot != 0)
    {
        uint slot = min(batch.slot & 0x7ffffff, LAST_SLOT);
        uint stride = strideBuf.Load(slot << 2);
        uint at = In(index * stride, shiftBuf.Load(slot << 2));
        ByteAddressBuffer things = ResourceDescriptorHeap[stride != 0 ? slot : LAST_SLOT];
        a = asfloat(things.Load4(at));
        b = asfloat(things.Load4(at + 16));
        c = asfloat(things.Load4(at + 32));
        d = asfloat(things.Load4(at + 48));
    }
    else if (batch.objects != NONE)
    {
        uint at = In((index << 6) + batch.objects, BigShift());
        a = Four(at);
        b = Four(at + 16);
        c = Four(at + 32);
        d = Four(at + 48);
    }
    Thing thing;
    thing.place.x = a.xyz;
    thing.place.y = b.xyz;
    thing.place.z = c.xyz;
    thing.place.at = float3(a.w, b.w, c.w);
    thing.sizes = d.xz;
    thing.fading = asuint(d.w);
    return thing;
}

float Faded(float4 range, float away, float scale, float lost, bool own, uint fading)
{
    float from = min(range.x, range.y - TINY);
    float per = rcp(range.y - from);
    float past = away - from;
    float faded = past >= 0.0 ? saturate(mad(-past, per, 1.0)) : 1.0;
    float part = f16tof32(fading & 0xffff);
    float begin = part * range.w;
    float end = max(mad(part, range.w, range.z), mad(part, range.w, TINY));
    faded = select(and(own, !(away > end)), saturate((away - begin) * rcp(end - begin)), faded);
#if TREES
    past = mad(away, rcp(max(1.0, scale)), -from);
    faded = lost > 0.0 ? saturate(mad(-past, per, 1.0)) : faded;
#endif
    return faded;
}

Round RoundOf(Thing thing, Shape shape, float scale)
{
    float3 middle = (shape.high + shape.low) * 0.5;
    float3 extent = (shape.high - shape.low) * 0.5;
    Round round;
    round.middle = Turned(thing.place, middle);
    round.extent = mad(extent.z, abs(thing.place.z), mad(extent.y, abs(thing.place.y), extent.x * abs(thing.place.x)));
    round.at = Turned(thing.place, shape.ball.xyz) + thing.place.at;
    round.reach = shape.ball.w * scale;
    round.near = FromCamera(round.at, sightCb[13]);
    round.seen = mad(round.near.z, sightCb[2].xyz, mad(round.near.y, sightCb[1].xyz, round.near.x * sightCb[0].xyz)) + sightCb[3].xyz;
    round.box = sqrt(Squared(round.extent + round.extent)) * 0.5;
    return round;
}

Square SeenAt(float4 lens[4], bool level, bool turned, float3 at, float box)
{
    Square square;
    float down = turned ? -1.0 - lens[2].z : lens[2].z;
    float2 over = mad(at.z, lens[2].xy, mad(at.y, lens[1].xy, at.x * lens[0].xy)) + lens[3].xy;
    over *= rcp(mad(at.z, lens[2].w, mad(at.y, lens[1].w, at.x * lens[0].w)) + lens[3].w);
    float2 from;
    float3 place;
    if (level)
    {
        square.size = float2(mad(lens[0].x, box, lens[0].w), mad(lens[1].y, box, lens[1].w));
        from = mad(square.size, -0.5, 0.5);
        place = float3(at.xy, at.z + box);
    }
    else
    {
        float tall = rcp(lens[1].y);
        float wide = lens[0].x * tall;
        place = mad(-(at * box), rsqrt(Squared(at)), at);
        square.size.y = box * rcp(at.z * -tall);
        square.size.x = square.size.y * wide;
        from = float2(mad(wide * -0.5, square.size.y, 0.5), mad(square.size.y, -0.5, 0.5));
    }
    square.depth = mad(place.x, lens[0].z, mad(place.y, lens[1].z, mad(place.z, down, turned ? -lens[3].z : lens[3].z)));
    square.corner = mad(over, float2(0.5, -0.5), from);
    return square;
}

Picture PictureOf(uint slot)
{
    Picture picture;
    picture.slot = min(slot & 0x7ffffff, LAST_SLOT);
    Texture2D<float4> far = ResourceDescriptorHeap[picture.slot];
    uint2 texels;
    uint levels;
    far.GetDimensions(0, texels.x, texels.y, levels);
    picture.texels = float2(texels);
    picture.last = float(levels) - 1.0;
    return picture;
}

float4 Texels(Picture picture, float2 low, float2 high, float2 size)
{
    Texture2D<float4> far = ResourceDescriptorHeap[picture.slot];
    float2 spread = picture.texels * size;
    uint level = uint(min(max(ceil(log2(max(spread.x, spread.y))), 0.0), picture.last));
    float2 texels = float2(max(uint2(picture.texels) >> level, 1));
    uint2 a = uint2(clamp(texels * low, 0.0, texels - 1.0));
    uint2 b = uint2(clamp(texels * high, 0.0, texels - 1.0));
    return float4(far.Load(int3(a, level)).x, far.Load(int3(b.x, a.y, level)).x, far.Load(int3(a.x, b.y, level)).x, far.Load(int3(b, level)).x);
}

bool Before(float4 texels, float depth, float number, float3 depths, bool second)
{
    float z = rcp(number * max(NEAREST, depth));
    float t = mad(depths.z, -z, depths.x);
    return (second ? t * rcp(t - depths.y) : z) >= min(min(texels.x, texels.y), min(texels.z, texels.w));
}

float Lit(float3 from, float3 axis, float4 soft)
{
    float along = Along(axis, from);
    float3 across = mad(-along, axis, from);
    float t = saturate(max(0.0, along - soft.y) * soft.x);
    float wide = mad(t * t * (soft.z - soft.w), mad(-2.0, t, 3.0), soft.w);
    float x = saturate(wide * sqrt(Squared(across.yxz)));
    return mad(-(x * x), mad(x, -2.0, 3.0), 1.0);
}

bool InLight(uint view, Thing thing, Round round, uint tests, uint more)
{
    float4 light = Four(view + 0x1e8);
    float4 a = Four(view + 0x3ac);
    float4 b = Four(view + 0x3bc);
    if (light.w <= 0.0)
        return true;
    float3 to = round.at - light.xyz;
    bool within = !(sqrt(Squared(to.yxz)) > light.w + round.reach);
    if (more & 0x8000)
    {
        float3 past = max(0.0, abs(light.xyz + (-thing.place.at - round.middle)) - round.extent);
        float square = Squared(past.yxz);
        within = and(within, square <= light.w * light.w);
        float least = light.w * b.w;
        if (!(b.w >= 1.0))
            within = and(within, tests & 0x200 ? square > least * least : !(square > least * least));
    }
    if (asuint(a.w) != 0)
    {
        float3 axis = a.xyz;
        float4 soft = float4(a.w, b.xyz);
        float3 from = thing.place.at - light.xyz;
        from = mad(-Along(axis, from), axis, from);
        float square = Squared(from.yxz);
        float3 at = mad(min(sqrt(square), round.reach), -(min(rsqrt(square), FARTHEST) * from), thing.place.at);
        bool3 lit = bool3(!(0.0 >= Lit(at - light.xyz, axis, soft)), !(0.0 >= Lit(mad(round.reach, axis, -light.xyz) + at, axis, soft)),
            0.0 < Lit((at - axis * round.reach) - light.xyz, axis, soft));
        within = and(within, any(lit));
    }
    return within;
}

bool Beside(float4 plane, float flip, Round round, float3 low, float3 high, bool boxed)
{
    bool held = -round.reach <= Gap(plane, flip, round.at);
    return and(held, or(!boxed, 0.0 <= Gap(plane, flip, select(0.0 > plane.xyz * flip, low, high))));
}

bool Inside(Sight sight, uint view, uint beyond, Thing thing, Round round, bool boxed)
{
    float3 high = (round.middle + thing.place.at) + round.extent;
    float3 low = (round.middle - round.extent) + thing.place.at;
    bool within = true;
    [unroll] for (uint i = 0; i < 8; i += 2)
    {
        if (i < sight.count)
        {
            within = and(within, Beside(sight.planes[i], sight.flip, round, low, high, boxed));
            within = and(within, or(i + 1 >= sight.count, Beside(sight.planes[i + 1], sight.flip, round, low, high, boxed)));
        }
    }
    [loop] for (uint k = 8; k < min(sight.count, TURNS); ++k)
        within = and(within, Beside(Four(view + 8 + 16 * k), sight.flip, round, low, high, boxed));
    [loop] for (uint n = 0; n < min(beyond, TURNS); ++n)
    {
        float4 plane = Four(view + 0x188 + (n / 6) * CASCADE + (n % 6) * 16);
        float3 at = select(plane.xyz > 0.0, low, high);
        within = and(within, Over(plane, round.at) <= round.reach);
        within = and(within, or(!boxed, 0.0 <= mad(-plane.x, at.x, -(plane.y * at.y)) + mad(-plane.z, at.z, -plane.w)));
    }
    return within;
}

Sweep Swept(Walls walls, uint at, Round round)
{
    float3 sun = sightCb[10].xyz;
    float3 way = sun * -rsqrt(Squared(sun.yxz));
    float begin = -FARTHEST;
    float spots[16];
    [unroll] for (uint i = 0; i < 16; i += 2)
    {
        spots[i] = spots[i + 1] = FARTHEST;
        if (i < walls.count)
        {
            float4 planes[2];
            [unroll] for (uint j = 0; j < 2; ++j)
                planes[j] = i < 8 ? walls.planes[min(i + j, 7)] : Four(at + 8 + 16 * (i + j));
            [unroll] for (uint k = 0; k < 2; ++k)
            {
                float gap = Gap(planes[k], walls.flip, round.at) + round.box;
                float turn = Along(planes[k].xyz * walls.flip, way);
                float spot = -gap * rcp(turn);
                bool counts = i + k < walls.count;
                spots[i + k] = select(and(counts, and(0.0 > turn, 0.0 < gap)), spot, FARTHEST);
                begin = select(and(counts, and(0.0 < turn, 0.0 > gap)), max(begin, spot), begin);
            }
        }
    }
    float end = FARTHEST;
    [unroll] for (uint n = 0; n < 16; n += 2)
    {
        if (n < walls.count)
        {
            end = select(spots[n] < begin, end, min(end, spots[n]));
            end = select(spots[n + 1] < begin, end, min(end, spots[n + 1]));
        }
    }

    float3 from = select(0.0 < begin, mad(begin, way, round.at), round.at);
    float3 near = from - walls.eye;
    float3 far = (round.at - walls.eye) + end * way;
    float3 nearAt = mad(near.z, walls.rows[2], mad(near.y, walls.rows[1], near.x * walls.rows[0]));
    float3 farAt = mad(far.z, walls.rows[2], mad(far.y, walls.rows[1], far.x * walls.rows[0]));
    float3 to = walls.eye - from;
    to = mad(-clamp(Along(way, to), 0.0, end), way, to);
    bool reached = and(and(FARTHEST > end, begin < end), 0.0 < end);
    bool close = or(or(0.0 < nearAt.z, 0.0 < farAt.z), !(Squared(to.yxz) > round.box * round.box));
    close = or(close, !and(sqrt(Squared(nearAt)) >= round.box, sqrt(Squared(farAt)) >= round.box));

    Sweep sweep;
    bool level = walls.number == 1.0;
    bool turned = walls.tests & 64;
    sweep.passes = and(reached, or(close, !any(walls.pictures)));
    sweep.asks = and(reached, !sweep.passes);
    sweep.first = SeenAt(walls.lens, level, turned, nearAt, round.box);
    sweep.last = SeenAt(walls.lens, level, turned, farAt, round.box);
    return sweep;
}

bool Reached(Walls walls, Picture picture, Sweep sweep, bool visible, float3 depths)
{
    bool level = walls.number == 1.0;
    bool turned = walls.tests & 64;
    bool second = walls.pictures.y != 0;
    float nearer = level ? sweep.first.depth : rcp(sweep.first.depth);
    float step = level ? sweep.last.depth - sweep.first.depth : rcp(sweep.last.depth) - nearer;
    float2 cornerStep = sweep.last.corner - sweep.first.corner;
    float2 sizeStep = sweep.last.size - sweep.first.size;
    float depth = level ? nearer : rcp(nearer);
    float2 low = sweep.first.corner;
    float2 high = sweep.first.size + low;
    bool reached = sweep.passes;
    [unroll] for (uint n = 0; n < 2; ++n)
    {
        if (WaveActiveAnyTrue(and(and(visible, sweep.asks), !reached)))
        {
            float4 texels[2];
            float farthest[2];
            [unroll] for (uint k = 0; k < 2; ++k)
            {
                float part = 0.25 * float(2 * n + k + 1);
                float nextDepth = level ? mad(part, step, nearer) : rcp(mad(step, part, nearer));
                float2 nextLow = mad(part, cornerStep, sweep.first.corner);
                float2 nextHigh = mad(part, sizeStep, sweep.first.size) + nextLow;
                float2 least = min(low, nextLow);
                float2 most = max(high, nextHigh);
                texels[k] = Texels(picture, least, most, most - least);
                farthest[k] = turned ? min(depth, nextDepth) : max(depth, nextDepth);
                depth = nextDepth;
                low = nextLow;
                high = nextHigh;
            }
            bool seen = or(Before(texels[0], farthest[0], walls.number, depths, second), Before(texels[1], farthest[1], walls.number, depths, second));
            reached = or(reached, and(sweep.asks, seen));
        }
    }
    return reached;
}

struct Cascades
{
    float4 a;
    float4 b;
    float c;
    uint count;
    float4 balls[4];
    float2 slabs[4];
};

Cascades CascadesAt(uint view)
{
    Cascades cascades;
    cascades.a = Four(view + 0x120);
    cascades.b = Four(view + 0x130);
    cascades.c = Two(view + 0x140).x;
    cascades.count = asuint(Two(view + 0x184).x);
    [unroll] for (uint i = 0; i < 4; ++i)
    {
        cascades.balls[i] = Four(view + 0x1e8 + i * CASCADE);
        cascades.slabs[i] = Two(view + 0x1f8 + i * CASCADE);
    }
    return cascades;
}

uint Touched(Cascades cascades, uint view, Sight sight, Thing thing, Round round, bool special, bool late, bool visible)
{
    float4 a = cascades.a;
    float4 b = cascades.b;
    float c = cascades.c;
    float3 middle = round.middle + thing.place.at;
    float3 extent = float3(mad(round.extent.z, abs(a.z), mad(round.extent.y, abs(a.y), round.extent.x * abs(a.x))),
        mad(round.extent.z, abs(b.y), mad(round.extent.y, abs(b.x), round.extent.x * abs(a.w))),
        mad(round.extent.z, abs(c), mad(round.extent.y, abs(b.w), round.extent.x * abs(b.z))));
    float3 at = float3(mad(a.z, middle.z, mad(a.y, middle.y, a.x * middle.x)), mad(b.y, middle.z, mad(b.x, middle.y, a.w * middle.x)),
        mad(c, middle.z, mad(b.w, middle.y, b.z * middle.x)));
    uint touched = 0;
    uint within = 0;
    [unroll] for (uint i = 0; i < 4; ++i)
    {
        float2 gap = abs(cascades.balls[i].xy - at.xy) - cascades.balls[i].w;
        bool deep = or(!(sight.more & 8), abs(cascades.slabs[i].y - at.z) - cascades.slabs[i].x <= -extent.z);
        bool open = i < cascades.count;
        touched |= and(open, all(extent.xy >= gap)) ? 1u << i : 0;
        within |= and(and(open, deep), all(-extent.xy >= gap)) ? 1u << i : 0;
    }
    if (sight.more & 4)
        touched &= ~((within << 1 | within << 2 | within << 3) & (special ? 7 : 15));
#if TREES
    if (special)
    {
        float near = Squared(round.near.zxy);
        touched &= or(!late, select(near == 0.0, round.reach >= 0.0, round.reach * rsqrt(near) >= WIDE)) ? 15 : 7;
    }
#endif
    if (sight.more & 2)
    {
        float area = extent.y * extent.x;
        touched &= 3 | (sight.areas.x < area ? 4 : 0) | (sight.areas.y < area ? 8 : 0);
    }
    touched = or(visible, late) ? touched : 0;
    uint wanted = sight.more & 16 ? WaveActiveBitOr(touched) : 0;
    uint sides = sight.more & 32 ? 4 : 6;
    float4 planes[4][6];
    [unroll] for (uint n = 0; n < 4; ++n)
    {
        [unroll] for (uint j = 0; j < 6; j += 2)
        {
            planes[n][j] = planes[n][j + 1] = 0.0;
            if (and((wanted >> n & 1) != 0, j < sides))
            {
                planes[n][j] = Four(view + 0x188 + n * CASCADE + j * 16);
                planes[n][j + 1] = Four(view + 0x198 + n * CASCADE + j * 16);
            }
        }
    }
    [unroll] for (uint k = 0; k < 4; ++k)
    {
        if (wanted >> k & 1)
        {
            float least = min(min(Over(planes[k][0], round.at), Over(planes[k][1], round.at)), min(Over(planes[k][2], round.at), Over(planes[k][3], round.at)));
            if (sides == 6)
                least = min(least, min(Over(planes[k][4], round.at), Over(planes[k][5], round.at)));
            touched &= -round.reach <= least ? 15 : ~(1u << k);
        }
    }
    return touched;
}

uint Kept(Batch batch, Sight sight, uint view, Thing thing, Round round, bool live)
{
    uint tests = sight.tests;
    uint more = sight.more;
    bool falls = tests & 2;
    bool asks = tests & 32;
    bool sweeps = and(falls, (tests & 0x80) != 0);
    float3 depths = asfloat(depthBuf.Load3(8 + ((ud[2].z & 3) << 2)));
    Walls walls = (Walls)0;
    Cascades cascades = (Cascades)0;
    Picture picture = (Picture)0;
    Picture other = (Picture)0;
    if (falls)
        cascades = CascadesAt(view);
    if (sweeps)
        walls = WallsAt(batch.walls + BigShift());
    if (asks)
        picture = PictureOf(sight.pictures.y != 0 ? sight.pictures.y : sight.pictures.x);
    sweeps = and(sweeps, int(walls.tests) > -1);
    if (and(sweeps, any(walls.pictures)))
        other = PictureOf(walls.pictures.y != 0 ? walls.pictures.y : walls.pictures.x);

    bool visible = live;
    bool lamp = tests & 4;
    if (lamp)
        visible = and(visible, InLight(view, thing, round, tests, more));
    visible = and(visible, Inside(sight, view, lamp ? sight.beyond : 0, thing, round, (more & (lamp ? 0x80 : 0x100)) != 0));
    bool special = false;
    bool late = false;
#if TREES
    special = (tests >> 8) & (more >> 16) & 1;
    late = and(and(falls, special), and(live, !visible));
#endif
    if (!WaveActiveAnyTrue(or(visible, late)))
        return 0;

    float4 texels = 0.0;
    float depth = 0.0;
    if (asks)
    {
        float4 lens[4] = {sightCb[4], sightCb[5], sightCb[6], sightCb[7]};
        bool level = sight.number == 1.0;
        Square square = SeenAt(lens, level, (tests & 64) != 0, round.seen, round.box);
        if (level)
        {
            if ((tests & 0x402) == 0x402)
            {
                float3 at = mad(sightCb[10].xyz, round.box, round.at);
                square.depth = mad(at.x, sightCb[22].z, mad(at.y, sightCb[23].z, mad(at.z, sightCb[24].z, sightCb[25].z)));
            }
            square.depth = mad(sight.push, tests & 64 ? -1.0 - lens[2].z : lens[2].z, square.depth);
        }
        texels = Texels(picture, square.corner, square.size + square.corner, square.size);
        depth = square.depth;
    }
    bool reached = true;
    if (sweeps)
        reached = Reached(walls, other, Swept(walls, batch.walls + BigShift(), round), visible, depths);
    bool seen = true;
    if (asks)
    {
        seen = or(!(sqrt(Squared(round.seen)) >= round.box), Before(texels, depth, sight.number, depths, sight.pictures.y != 0));
        seen = seen != ((more & 1) != 0);
        visible = and(visible, or((tests & 0x102) == 0x102, seen));
    }
    visible = and(visible, reached);
    if (!falls)
        return visible ? 1 : 0;

    uint touched = Touched(cascades, view, sight, thing, round, special, late, visible);
    return touched & ((and(visible, seen) ? 7 : 0) | (or(visible, (tests & 0x100) != 0) ? 8 : 0));
}

uint OfList(uint4 four, uint fifth, uint list) { return list == 0 ? four.x : list == 1 ? four.y : list == 2 ? four.z : list == 3 ? four.w : fifth; }

uint Added(uint at, uint shift, uint many)
{
    uint before = 0;
    if (at >= LEAST_BYTE)
        drawBuf.InterlockedAdd(In(at, shift), many, before);
    return before;
}

void Listed(Batch batch, Shape shape, uint jobs, uint3 words, uint level, uint index)
{
    uint4 begins = uint4(0, shape.ends.xyz);
    uint4 counts = shape.ends - begins;
    uint lastCount = shape.lastEnd - shape.ends.w;
    uint4 open = select(and(batch.lists != NONE, shape.ends > begins), uint4(0xf, 0xf0, 0xf00, 0xf000), 0);
    jobs &= open.x | open.y | open.z | open.w | (and(batch.flatList != NONE, shape.lastEnd > shape.ends.w) ? 0xf0000 : 0);
    uint every = WaveActiveBitOr(jobs);
    if (every == 0)
        return;

    uint lane = WaveGetLaneIndex();
    uint before = (1u << lane) - 1;
    uint shift = (ud[2].z >> 26) & 12;
    uint kinds = countbits(every);
    uint pairs = countbits(every & 0xf) * counts.x + countbits(every & 0xf0) * counts.y + countbits(every & 0xf00) * counts.z
        + countbits(every & 0xf000) * counts.w + countbits(every & 0xf0000) * lastCount;
    pairs = min(pairs, TURNS * WAVE);
    uint object = index & 0xffff;
    uint packed = int(batch.set) >= 0 ? ((object << 6) + batch.base) >> 4 : object;
    uint slot = 0;
    [loop] for (uint base = 0; base < pairs; base += WAVE)
    {
        uint pair = base + lane;
        uint job = NONE;
        uint draw = 0;
        uint many = 0;
        uint rank = 0;
        uint past = kinds;
        uint left;
        [loop] for (left = every; left != 0; left &= left - 1)
        {
            uint one = firstbitlow(left);
            uint further = OfList(counts, lastCount, one >> 2) - 1;
            uint count = countbits(WaveActiveBallot((jobs >> one & 1) != 0).x);
            bool first = pair == rank;
            bool mine = or(first, pair - past < further);
            job = mine ? one : job;
            draw = mine ? (first ? 0 : pair - past + 1) : draw;
            many = mine ? count : many;
            ++rank;
            past += further;
        }

        uint3 mesh = 0;
        uint bucket = 0;
        uint pieces = 0;
        if (job != NONE)
        {
            uint plain = shape.first + OfList(begins, shape.ends.w, job >> 2) + draw;
            uint number = plain + (job & 3) * shape.each;
            mesh = plain < batch.split ? bigBuf.Load3(In(batch.meshes + plain * 12, BigShift())) : 0;
            uint added = Added(batch.draws + 4 + number * 20, shift, many);
            slot = base == 0 ? added : slot;
            if (plain < batch.split)
            {
                bucket = number + shape.bucket;
                pieces = mesh.y & 0xffffff;
                if (mesh.x == 0)
                {
                    Added(batch.counters + (number << 4), shift, pieces * many);
                    pieces = 0;
                }
                else
                    bucketBuf.InterlockedAdd(In(bucket << 2, (ud[2].z >> 22) & 12), mesh.z * many);
            }
        }
        uint3 packs = uint3(mesh.x | (mesh.z & 0x80000000) | (mesh.y >> 24) << 21,
            (batch.set & 0x7fffffff) | ((batch.set >> 10) & 0x200000) | bucket << 22, (bucket << 14) & 0xff000000);
        uint all_ = WaveActiveSum(pieces * many);
        uint begin = WavePrefixSum(pieces * many);
        if (all_ != 0)
        {
            uint held = 0;
            if (WaveIsFirstLane())
                totalBuf.InterlockedAdd((ud[2].z >> 24) & 12, all_, held);
            begin += WaveReadLaneFirst(held);
        }

        rank = 0;
        past = kinds;
        [loop] for (left = every; left != 0; left &= left - 1)
        {
            uint one = firstbitlow(left);
            uint list = one >> 2;
            uint further = OfList(counts, lastCount, list) - 1;
            bool mine = jobs >> one & 1;
            uint order = countbits(WaveActiveBallot(mine).x & before);
            uint place = WaveReadLaneAt(slot, rank) + order;
            if (base == 0)
            {
                uint at = OfList(batch.lists, batch.flatList, list) + ((place + (one & 3) * batch.count) << 2);
                if (and(mine, at >= LEAST_BYTE))
                    drawBuf.Store(In(at, shift), list == 4 ? words.z : list == level ? words.x : words.y);
            }
            uint from = base == 0 ? rank : max(past, base);
            uint until = min(past + further, base + WAVE);
            [loop] while (or(from == rank, from < until))
            {
                uint source = from - base;
                uint n = WaveReadLaneAt(pieces, source);
                if (n != 0)
                {
                    uint3 pack = WaveReadLaneAt(packs, source);
                    uint at = WaveReadLaneAt(begin, source) + order * n;
                    if (mine)
                    {
                        [loop] for (uint k = 0; k < min(n, TURNS); ++k)
                            pieceBuf.Store4(In((at + k) << 4, (ud[2].z >> 28) & 12), uint4(pack.xy, pack.z | packed, place << 16 | k << 6));
                    }
                }
                from = from == rank ? past : from + 1;
            }
            ++rank;
            past += further;
        }
    }
}

[WaveSize(WAVE)]
[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    uint number = group.x + ud[2].y;
    Batch batch = BatchAt(In(batchBuf.Load(In(number << 2, (ud[2].z >> 16) & 12)), BigShift()));
    uint index = number * 64 + thread + ud[1].z - batch.first;
    bool live = index < batch.count;
    if (!WaveActiveAnyTrue(live))
        return;

    uint view = batch.view + BigShift();
    Sight sight = SightAt(view);
    Shape shape = ShapeAt(batch.shape + BigShift());
    uint bits = bigBuf.Load(batch.bits + BigShift() + ((index >> 3) & 0x1ffffffc));
    bool own = and(batch.bits != NONE, (bits >> (index & 31) & 1) != 0);
#if TREES
    uint type = 76 * (kindBuf.Load(In(batch.kind * 48 + 36, (ud[2].z >> 12) & 12)) & 0xffff);
#endif
    Thing thing = ThingAt(batch, index);
    float lost = -1.0;
#if TREES
    uint4 kind = typeBuf.Load4(In(type + 52, (ud[2].z >> 14) & 12));
    float tall = float(typeBuf.Load(In(type + 68, (ud[2].z >> 14) & 12)));
    float off = sight.tests & 16 ? -1.0 : asfloat(kind.y);
    lost = sight.tests & 16 ? -1.0 : asfloat(kind.x) * sight.farther;
#endif

    float scale = rcp(min(thing.sizes.x, thing.sizes.y));
    float away = sqrt(Squared(sight.eye - thing.place.at));
    float faded = sight.tests & 8 ? 1.0 : Faded(shape.fades, away, scale, lost, own, thing.fading);
    Round round = RoundOf(thing, shape, scale);
    live = and(live, and(0.0 < scale, 0.0 < faded));
    uint kept = 0;
    if (WaveActiveAnyTrue(live))
        kept = Kept(batch, sight, view, thing, round, live);

#if TREES
    uint mask = 0;
    uint least = 0xf00;
#endif
    if (WaveActiveAnyTrue(kept != 0))
    {
        float4 steps = shape.steps;
        uint last = steps.w >= 0.0 ? 3 : steps.z < 0.0 ? (steps.y >= 0.0 ? 1 : 0) : 2;
        bool3 near = and(and(steps.xyz >= 0.0, steps.xyz > away), and(uint3(0, 1, 2) < last, !(steps.y < 0.0)));
        uint level = near.x ? 0 : near.y ? 1 : near.z ? 2 : last;
        float gap = (near.x ? steps.x : near.y ? steps.y : steps.z) - away;
        float width = near.x ? shape.widths.x : near.y ? shape.widths.y : shape.widths.z;
        float cross_ = and(any(near), gap < width) ? gap * rcp(width) : -1.0;
        bool snaps = and(shape.snaps, -1.0 < cross_);
        bool finer = and(!shape.snaps, and(0.0 <= cross_, 0.00392156886 > cross_));
        level += and(or(and(snaps, 0.5 > cross_), finer), last > level) ? 1 : 0;
        cross_ = or(or(snaps, finer), !(0.996078432 >= cross_)) ? -1.0 : cross_;
        bool next = and(0.0 <= cross_, last > level);
        float shown = next ? cross_ : 1.0;
        uint word = (index & 0xffff) | uint(255.0 * faded) << 24;
        uint jobs = 0;
        float3 values = 0.0;
#if TREES
        bool grows = !(0.0 >= lost);
        float flatWidth = sight.tests & 2 ? shape.flatWidths.y : shape.flatWidths.x;
        float flatPer = rcp(flatWidth);
        float grown = max(1.0, sight.grown * scale);
        float past = max(0.0, away - shape.nears.x);
        float further = max(0.0, (-shape.nears.x - shape.nears.y) + away);
        float flat_ = saturate(mad(-((flatWidth + past) - off), flatPer, 1.0)) * saturate(mad(grown, -(lost - flatWidth), past) * flatPer);
        float other = saturate(mad(-((flatWidth + further) - off), flatPer, 1.0)) * saturate(mad(grown, -(lost - flatWidth), further) * flatPer);
        flat_ = grows ? flat_ : 0.0;
        bool plain = and(and(grows, batch.bits != NONE), !own);
        level = and(!plain, 1.0 <= flat_) ? 999 : level;
        flat_ = plain ? saturate(mad(-((flatWidth + away) - off), flatPer, 1.0)) : flat_;
        if (grows)
        {
            float size = (tall * rcp(asfloat(screenBuf.Load(8 + ((ud[2].z >> 2 & 3) << 2))))) * ((rcp(sightCb[5].y) * (further + further)) * rcp(round.reach + round.reach));
            uint finest = uint(256.0 * max(0.0, log2(size)));
            mask = WaveActiveBitOr(kept != 0 ? (0.0 < flat_ ? 19 : 3) | (or(0.0 < flat_, 0.0 < other) ? 4 : 0) : 0);
            least = WaveActiveMin(and(kept != 0, 0.0 < flat_) ? finest : 0xf00);
        }
        float shrinks = saturate(1.0 - flat_);
        values.x = (shrinks * saturate(shown + shown)) * saturate((0.0 < lost ? 1.0 : 2.0) * faded);
        values.y = (saturate((1.0 - shown) * 2.0) * faded) * shrinks;
        values.z = flat_ * faded;
        jobs |= and(level < 4, 0.03125 < values.x * faded) ? kept << (level << 2) : 0;
        jobs |= and(next, 0.03125 < values.y * faded) ? kept << ((level << 2) + 4) : 0;
        jobs |= 0.0 < flat_ ? kept << 16 : 0;
#else
        values.x = saturate(faded + faded) * saturate(shown + shown);
        values.y = saturate((1.0 - shown) * 2.0) * faded;
        jobs = (kept << (level << 2)) | (next ? kept << ((level << 2) + 4) : 0);
#endif
        Listed(batch, shape, jobs, word | uint3(255.0 * values) << 16, level, index);
    }

#if TREES
    if (and(0.0 < lost, WaveIsFirstLane()))
    {
        uint at = asuint(kind.w) << 3;
        markBuf.InterlockedOr(In(at, (ud[2].z >> 20) & 12), mask);
        markBuf.InterlockedMin(In(at + 4, (ud[2].z >> 20) & 12), least);
    }
#endif
}
