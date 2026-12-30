// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "place.hlsli"

#define LAST_ENTRY 134217727
#define NONE 0xffffffff
#define PART 164
#define EMITTER 1420
#define VOLUME 40
#define MOST_VOLUMES 16
#define ENDLESS 0x7f800000
#define NEAR 32768.0
#define COMPACT 8
#define SMALL 2
#define NAMES_JOINT 24
#define STANDS_STILL 16
#define DRAWS 16777216.0
#define MOST_ROUNDS 4096
#define SEED 0x00c083c5
#define SALT 0x3c6ef35f

#ifdef OF_A_RUN
ByteAddressBuffer runBuf : register(t245, space1);
static uint2 launch;
#define OWNER (launch.x & 0xffff)
#define PART_NUMBER (launch.x >> 16)
#define GROUP launch.y
#else
#define OWNER ud[1].z
#define PART_NUMBER (ud[1].w + group.z)
#define GROUP group.x
#endif

struct Emitter
{
    uint flags;
    uint volumes;
    float rate;
    uint seed;
};

struct Part
{
    uint at;
    uint4 mesh;
    uint2 joint;
    uint4 bones;
    uint flags;
};

struct Rows
{
    float4 x;
    float4 y;
    float4 z;
};

struct Corners
{
    float3 a;
    float3 b;
    float3 c;
};

struct Triangle
{
    Corners at;
    float3 across;
    float area;
};

struct Sphere
{
    float3 middle;
    float reach;
};

struct Draw
{
    uint triangleHash;
    uint seedHash;
};

struct Emission
{
    uint whole;
    uint rest;
};

float Times(float a, float b, bool ruled) { return ruled ? select(min(abs(a), abs(b)) == 0.0, 0.0, a * b) : a * b; }

float Dot(float3 a, float3 b, bool ruled) { return mad(a.z, b.z, mad(a.x, b.x, Times(a.y, b.y, ruled))); }

float Own(float3 a) { return mad(a.z, a.z, mad(a.x, a.x, a.y * a.y)); }

bool Endless(float v) { return (asuint(v) & ENDLESS) == ENDLESS; }

Emitter ReadEmitter(ByteAddressBuffer bytes, uint number, uint shift)
{
    uint at = number * EMITTER;
    Emitter emitter;
    emitter.flags = bytes.Load(In(at + 12, shift));
    emitter.volumes = bytes.Load(In(at + 544, shift));
    emitter.rate = asfloat(bytes.Load(In(at + 564, shift)));
    emitter.seed = bytes.Load(In(at + 608, shift));
    return emitter;
}

Part ReadPart(ByteAddressBuffer bytes, uint number, uint shift)
{
    Part part;
    part.at = number * PART;
    part.mesh = bytes.Load4(In(part.at, shift));
    part.joint = bytes.Load2(In(part.at + 24, shift));
    part.bones = bytes.Load4(In(part.at + 48, shift));
    part.flags = bytes.Load(In(part.at + 64, shift));
    return part;
}

Rows ReadRows(ByteAddressBuffer bytes, uint at, uint shift)
{
    Rows rows;
    rows.x = asfloat(bytes.Load4(In(at, shift)));
    rows.y = asfloat(bytes.Load4(In(at + 16, shift)));
    rows.z = asfloat(bytes.Load4(In(at + 32, shift)));
    return rows;
}

uint Half(Block block, uint at)
{
    uint word = block.bytes.Load(In(at & 0x7ffffffc, block.shift));
    return at & 2 ? word >> 16 : word & 0xffff;
}

uint3 Indices(Block block, uint slot, uint2 head, uint number, bool compact)
{
    uint3 indices;
    if (compact)
    {
        uint first = ((head.x << 4) & 0x1ffff0) | 12;
        uint word = block.bytes.Load(In((number << 2) + first, block.shift));
        uint2 group = block.bytes.Load2(In(((word >> 17) & 0x7ff0) + 12, block.shift));
        uint base = ((((group.x << 2) & 0x10000) | (group.y & 0xffff)) << 1) + first + (head.y << 2);
        indices.x = Half(block, base + ((word << 1) & 0xfe));
        indices.y = Half(block, base + ((word >> 6) & 0xfe));
        indices.z = Half(block, base + ((word >> 13) & 0xfe));
    }
    else
    {
        Buffer<float4> list = ResourceDescriptorHeap[min(slot, LAST_SLOT)];
        uint at = number * 3;
        indices.x = asuint(list.Load(min(at, LAST_ENTRY)).x);
        indices.y = asuint(list.Load(min(at + 1, LAST_ENTRY)).x);
        indices.z = asuint(list.Load(min(at + 2, LAST_ENTRY)).x);
    }
    return indices;
}

float3 Decoded(uint2 word, uint order, float3 low, float3 scale)
{
    float3 v = float3(word.y >> 16, (word.x & 0xff) | ((word.y & 0xffff) << 8), word.x >> 8);
    v = mad(v, scale.zyx, low.zyx);
    return select(order == 0, v, select(order == 1, v.yxz, v.zyx));
}

Corners ReadCorners(Block block, Part part, uint3 indices)
{
    uint3 at = indices * part.mesh.z + part.mesh.w;
    Corners corners;
    if (part.flags & SMALL)
    {
        uint4 low = block.bytes.Load4(In(96, block.shift));
        float3 scale = asfloat(block.bytes.Load3(In(112, block.shift)));
        corners.a = Decoded(block.bytes.Load2(In(at.x, block.shift)), low.w, asfloat(low.xyz), scale);
        corners.b = Decoded(block.bytes.Load2(In(at.y, block.shift)), low.w, asfloat(low.xyz), scale);
        corners.c = Decoded(block.bytes.Load2(In(at.z, block.shift)), low.w, asfloat(low.xyz), scale);
    }
    else
    {
        corners.a = asfloat(block.bytes.Load3(In(at.x, block.shift)));
        corners.b = asfloat(block.bytes.Load3(In(at.y, block.shift)));
        corners.c = asfloat(block.bytes.Load3(In(at.z, block.shift)));
    }
    return corners;
}

uint Renamed(ByteAddressBuffer bytes, uint shift, Part part, uint joint)
{
    if (part.bones.z != NONE)
    {
        joint += part.bones.w;
        uint word = bytes.Load(In(part.bones.z + ((joint >> 2) & 0x3fc), shift));
        uint bit = 1u << (joint & 15);
        uint before = countbits(word & 0xffff & (bit - 1));
        joint = (joint & 0xfffff000) | (word & 0xffff & bit ? (word >> 16) + before + 1 : 0);
    }
    return joint;
}

uint Remapped(ByteAddressBuffer bytes, uint shift, Part part, uint joint)
{
    return ((uint(float(Renamed(bytes, shift, part, joint))) & 0xfff) + part.bones.y) * 48;
}

uint JointOf(Block block, Part part, uint head, uint index)
{
    bool named = head & 0x40000000;
    uint kind = (head >> 17) & 0xfff;
    uint at = part.joint.y + (named ? index << (kind & 31) : index * part.joint.x);
    uint word = block.bytes.Load(In(named ? at & 0xfffffffc : at, block.shift));
    uint wide = named ? (kind ? 0xffff : 0xff) : part.joint.x == 4 ? 0xff : part.joint.x == 8 ? 0xffff : NONE;
    return (named ? word >> ((at << 3) & 24) : word) & wide;
}

float3 Moved(Rows rows, float3 v, bool ruled)
{
    float3 moved;
    moved.x = mad(rows.x.z, v.z, mad(rows.x.y, v.y, Times(rows.x.x, v.x, ruled))) + rows.x.w;
    moved.y = mad(rows.y.z, v.z, mad(rows.y.y, v.y, Times(rows.y.x, v.x, ruled))) + rows.y.w;
    moved.z = mad(rows.z.z, v.z, mad(rows.z.y, v.y, Times(rows.z.x, v.x, ruled))) + rows.z.w;
    return moved;
}

Triangle Spanned(Corners at, bool ruled)
{
    float3 ab = at.b - at.a;
    float3 ac = at.c - at.a;
    Triangle found;
    found.at = at;
    found.across.x = mad(ac.z, ab.y, -Times(ac.y, ab.z, ruled));
    found.across.y = mad(ac.x, ab.z, -Times(ac.z, ab.x, ruled));
    found.across.z = mad(ac.y, ab.x, -Times(ac.x, ab.y, ruled));
    float3 squared = found.across * found.across;
    found.area = sqrt(squared.y + squared.z + squared.x) * 0.5;
    return found;
}

Triangle TriangleOf(uint number, Part part, Emitter emitter, ByteAddressBuffer boneBuf, uint boneShift,
    ByteAddressBuffer remapBuf, uint remapShift, bool ruled)
{
    Block list = Opened(part.mesh.x & 0x7ffffff);
    Block points = Opened(part.mesh.y & 0x7ffffff);
    bool compact = part.flags & COMPACT;
    uint2 head = compact ? list.bytes.Load2(In(0, list.shift)) : 0;
    uint3 indices = Indices(list, part.mesh.x & 0x7ffffff, head, number, compact);
    Corners at = ReadCorners(points, part, indices);
    if (part.bones.y != NONE && !(emitter.flags & STANDS_STILL))
    {
        uint named = (part.flags & NAMES_JOINT) == NAMES_JOINT ? head.x : 0;
        bool none = int(part.joint.y) < 0;
        if (none || (named & 0x60000000) == 0x60000000)
        {
            uint joint = none ? 0 : (named >> 17) & 0xfff;
            Rows rows = ReadRows(boneBuf, Remapped(remapBuf, remapShift, part, joint), boneShift);
            at.a = Moved(rows, at.a, ruled);
            at.b = Moved(rows, at.b, ruled);
            at.c = Moved(rows, at.c, ruled);
        }
        else
        {
            uint3 joints = uint3(JointOf(points, part, named, indices.x), JointOf(points, part, named, indices.y),
                JointOf(points, part, named, indices.z));
            at.a = Moved(ReadRows(boneBuf, Remapped(remapBuf, remapShift, part, joints.x), boneShift), at.a, ruled);
            at.b = Moved(ReadRows(boneBuf, Remapped(remapBuf, remapShift, part, joints.y), boneShift), at.b, ruled);
            at.c = Moved(ReadRows(boneBuf, Remapped(remapBuf, remapShift, part, joints.z), boneShift), at.c, ruled);
        }
    }
    return Spanned(at, ruled);
}

Sphere ReadSphere(ByteAddressBuffer bytes, uint number, uint shift, Rows rows)
{
    float4 v = asfloat(bytes.Load4(In(number * VOLUME, shift)));
    Sphere sphere;
    sphere.middle.x = mad(v.x, rows.x.x, mad(v.y, rows.x.y, mad(v.z, rows.x.z, rows.x.w)));
    sphere.middle.y = mad(v.x, rows.y.x, mad(v.y, rows.y.y, mad(v.z, rows.y.z, rows.y.w)));
    sphere.middle.z = mad(v.x, rows.z.x, mad(v.y, rows.z.y, mad(v.z, rows.z.z, rows.z.w)));
    sphere.reach = v.w * v.w;
    return sphere;
}

bool PastEdge(float3 from, float3 other, float3 edge, float own, float past, float reach, bool ruled)
{
    float3 way = float3(mad(own, from.x, -Times(past, edge.x, ruled)), mad(own, from.y, -Times(past, edge.y, ruled)),
        mad(own, from.z, -Times(past, edge.z, ruled)));
    float3 beyond = mad(own, other, -way);
    return Own(way) > Times(own * own, reach, ruled) && 0.0 < Dot(way, beyond, ruled);
}

bool Meets(Triangle found, Sphere sphere, bool ruled)
{
    float3 a = found.at.a - sphere.middle;
    float3 b = found.at.b - sphere.middle;
    float3 c = found.at.c - sphere.middle;
    float3 ab = found.at.b - found.at.a;
    float3 ca = found.at.a - found.at.c;
    float3 bc = found.at.c - found.at.b;
    float aa = Own(a);
    float bb = Own(b);
    float cc = Own(c);
    float byAb = Dot(a, b, ruled);
    float byBc = Dot(b, c, ruled);
    float byAc = Dot(a, c, ruled);
    float along = Dot(a, found.across, ruled);
    bool apart = along * along > Times(Own(found.across), sphere.reach, ruled);
    apart = or(apart, and(aa > sphere.reach, and(byAb > aa, byAc > aa)));
    apart = or(apart, and(bb > sphere.reach, and(byAb > bb, byBc > bb)));
    apart = or(apart, and(cc > sphere.reach, and(byAc > cc, byBc > cc)));
    apart = or(apart, PastEdge(a, c, ab, Own(ab), byAb - aa, sphere.reach, ruled));
    apart = or(apart, PastEdge(b, a, bc, Own(bc), byBc - bb, sphere.reach, ruled));
    apart = or(apart, PastEdge(c, b, ca, Own(ca), byAc - cc, sphere.reach, ruled));
    return !apart;
}

float Size(float3 v) { return abs(v.x) + abs(v.y) + abs(v.z); }

bool Met(Triangle found, Sphere sphere)
{
    float size = Size(found.at.a - sphere.middle) + Size(found.at.b - sphere.middle) + Size(found.at.c - sphere.middle);
    return size + sphere.reach < NEAR ? Meets(found, sphere, false) : Meets(found, sphere, true);
}

uint Stirred(uint a, uint b, uint c) { return (a & 0xffffff) * (b & 0xffffff) + c; }

uint Folded(uint v) { return v ^ (v >> 12); }

Draw DrawFor(uint number, uint seed)
{
    Draw draw;
    draw.triangleHash = Stirred(SEED, number, SALT);
    draw.seedHash = Stirred(SEED, number + seed, SALT);
    return draw;
}

uint Drawn(Draw draw, uint volume)
{
    uint hash = Stirred(SEED, volume, SALT);
    uint x = Stirred(draw.triangleHash, hash, draw.seedHash);
    uint y = Stirred(x, hash, draw.triangleHash);
    uint z = Stirred(x, y, hash);
    return Stirred(Folded(y), Folded(z), Folded(x)) & 0xffffff;
}

Emission EmissionOf(float area, float rate)
{
    float amount = Times(area, rate, true);
    Emission emission;
    emission.whole = uint(floor(amount));
    emission.rest = uint(ceil(frac(amount) * DRAWS));
    return emission;
}

uint Given(Emission emission, Draw draw, uint volume) { return emission.whole + uint(Drawn(draw, volume) < emission.rest); }

uint GivenBy(uint number, Part part, Emitter emitter, uint owner, ByteAddressBuffer partBuf, uint partShift,
    ByteAddressBuffer volumeBuf, uint volumeShift, ByteAddressBuffer boneBuf, uint boneShift, ByteAddressBuffer remapBuf,
    uint remapShift)
{
    Triangle found = TriangleOf(number, part, emitter, boneBuf, boneShift, remapBuf, remapShift, false);
    [branch]
    if (Endless(found.area))
        found = TriangleOf(number, part, emitter, boneBuf, boneShift, remapBuf, remapShift, true);
    Emission emission = EmissionOf(Endless(found.area) ? 0.0 : found.area, emitter.rate);
    Draw draw = DrawFor(number, emitter.seed);
    bool inOrder = emission.whole || emitter.volumes > 32;
    uint may = 0;
    if (!inOrder && emission.rest)
        for (uint v = 0; v < emitter.volumes; v++)
            may |= uint(Drawn(draw, v) < emission.rest) << v;
    if (!inOrder && !may)
        return 0;

    Rows rows = ReadRows(partBuf, part.at + 116, partShift);
    uint first = (number + emitter.seed) % emitter.volumes;
    uint volume = first;
    uint round = 0;
    while (true)
    {
        if (!inOrder)
        {
            if (!may)
                return 0;
            volume = firstbitlow(may);
            may &= may - 1;
        }
        bool met = Met(found, ReadSphere(volumeBuf, (owner << 4) + volume, volumeShift, rows));
        if (met && inOrder)
            break;
        if (inOrder)
        {
            if (++round >= min(emitter.volumes, MOST_ROUNDS))
                return 0;
            volume = volume + 1 == emitter.volumes ? 0 : volume + 1;
        }
        else if (met)
        {
            inOrder = true;
            volume = first;
        }
    }
    return Given(emission, draw, volume);
}
