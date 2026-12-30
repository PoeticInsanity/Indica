// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

float3 weights = Weights(Rolled(mixed, 0xa85303ff, 0xb43f8a20), emitter.flags & MIDDLE_OF_ALL);

Block list = Opened(part.mesh.x & 0x7ffffff);
Block points = Opened(part.mesh.y & 0x7ffffff);
bool compact = part.flags & COMPACT;
uint2 head = compact ? list.bytes.Load2(In(0, list.shift)) : 0;
uint3 indices = Indices(list, part.mesh.x & 0x7ffffff, head, birth.source, compact);
Corners still = ReadCorners(points, part, indices);
uint named = (part.flags & NAMES_JOINT) == NAMES_JOINT ? head.x : 0;
uint3 joints = 0;
if (int(part.joint.y) >= 0)
{
    if ((named & 0x60000000) == 0x60000000)
        joints = (named >> 17) & 0xfff;
    else
        joints = uint3(JointOf(points, part, named, indices.x), JointOf(points, part, named, indices.y),
            JointOf(points, part, named, indices.z));
}
joints = uint3(Renamed(remapBuf, remapShift, part, joints.x), Renamed(remapBuf, remapShift, part, joints.y),
    Renamed(remapBuf, remapShift, part, joints.z));
joints = ((joints & 0xfff) + part.bones.y) * 48;
Rows first = ReadRows(boneBuf, joints.x, boneShift);
Rows second = ReadRows(boneBuf, joints.y, boneShift);
Rows third = ReadRows(boneBuf, joints.z, boneShift);
Corners moved;
moved.a = Moved(first, still.a, true);
moved.b = Moved(second, still.b, true);
moved.c = Moved(third, still.c, true);

float3 at = Between(moved, weights);
float3 tested = part.bones.y == NONE || emitter.flags & STANDS_STILL ? Between(still, weights) : at;
float3 across = Spanned(moved, true).across;
precise float shorten = rsqrt(mad(across.z, across.z, mad(across.x, across.x, across.y * across.y)));
precise float3 normal = Scaled(across, shorten);
Rows place = ReadRows(partBuf, part.at + 68, partShift);
float3 world;
world.x = mad(at.x, place.x.x, mad(at.y, place.x.y, mad(at.z, place.x.z, place.x.w)));
world.y = mad(at.x, place.y.x, mad(at.y, place.y.y, mad(at.z, place.y.z, place.y.w)));
world.z = mad(at.x, place.z.x, mad(at.y, place.z.y, mad(at.z, place.z.z, place.z.w)));
float3 facing;
facing.x = mad(normal.z, place.x.z, mad(normal.x, place.x.x, Times(normal.y, place.x.y, true)));
facing.y = mad(normal.z, place.y.z, mad(normal.x, place.y.x, Times(normal.y, place.y.y, true)));
facing.z = mad(normal.z, place.z.z, mad(normal.x, place.z.x, Times(normal.y, place.z.y, true)));
float2 off = EmitterFloat2(408);
world = mad(mad(UNIT * (off.y - off.x), Chance(mixed, 15), off.x), facing, world);
bool inside = Turns(first) && Turns(second) && Turns(third) && Inside(tested, part, emitter.volumes, partShift);
