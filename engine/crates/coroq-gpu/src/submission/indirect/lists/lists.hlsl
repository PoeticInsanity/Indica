// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef OF_A_SERIES
#define OF_A_SERIES 256
#endif

static const uint DRAWS = OF_A_SERIES;
static const uint ROOM = 384;
static const uint THREADS = 128;
static const uint UNLISTED = 1u << 23;
static const uint MOST_AT_ONCE = 65535;
static const uint FIRSTS = 4;
static const uint OF_DRAWS = FIRSTS + DRAWS;
static const uint OF_A_DRAW = 12;
static const uint NAMED = 1u << 28;
static const uint BOUNDED = 1u << 27;
static const uint NO_NAMES = 0x7fff;
static const uint LIST_AT = 0x7f8;

static const uint NAMES_AS_NUMBERS = 1;
static const uint NAMES_AS_FLOATS = 2;
static const uint NAMES_IN_THE_HEAP = 4;
static const uint BELOW_ZERO_TOO = 8;
static const uint WRAPS = 16;
static const uint LIST_IN_CONSTANTS = 32;
static const uint HAS_NAMES = 64;
static const uint HAS_A_LIMIT = 128;
static const uint TOLD = 256;

cbuffer Card : register(b0) {
    uint rooms;
    uint ours;
    uint last;
    uint anew;
    uint of_the_log;
};

StructuredBuffer<uint> records : register(t0);
StructuredBuffer<uint4> asked : register(t1);
ByteAddressBuffer shifts : register(t2);
RWStructuredBuffer<uint> draws : register(u0);
RWStructuredBuffer<uint> work : register(u1);
RWByteAddressBuffer list : register(u2);
RWStructuredBuffer<uint> held : register(u3);
RWStructuredBuffer<uint> told : register(u4);

struct View {
    uint slot;
    uint shift;
};

struct Constants {
    uint4 rows[128];
};

View held_at(uint word) {
    bool here = (word >> 31) != 0;
    uint slot = word & 0x0fffffff;
    View view;
    view.slot = min(here ? ours : slot, last);
    view.shift = here ? word << 4 : shifts.Load(min(slot, 0x1fffff) << 2);
    return view;
}

View view_in(uint lists, uint entry) {
    ByteAddressBuffer table = ResourceDescriptorHeap[NonUniformResourceIndex(min(lists, last))];
    return held_at(table.Load(entry << 2));
}

uint placed(View view, uint at) {
    return min(max(at, at + view.shift), 0x7fffffc0);
}

uint word_at(View view, uint at) {
    ByteAddressBuffer memory = ResourceDescriptorHeap[NonUniformResourceIndex(view.slot)];
    return memory.Load(placed(view, at));
}

uint constant_at(View view, uint at) {
    ConstantBuffer<Constants> memory = ResourceDescriptorHeap[NonUniformResourceIndex(view.slot)];
    return memory.rows[at >> 4][at >> 2 & 3];
}

groupshared uint many[DRAWS];
groupshared uint listed_in_all;
groupshared uint draws_alone;
groupshared uint groups_alone;
groupshared uint of_another_kind;

[numthreads(OF_A_SERIES, 1, 1)]
void place(uint n : SV_GroupIndex) {
    uint4 a = asked[1 + 2 * n];
    uint4 b = asked[2 + 2 * n];
    bool there = n < asked[0].x;
    uint groups = 0;
    bool strange = false;
    if (there) {
        uint3 given = uint3(a.x, 1, 1);
        [branch] if ((b.w & TOLD) == 0) {
            given = uint3(records[a.x], records[a.x + 1], records[a.x + 2]);
        }
        groups = given.y == 0 || given.z == 0 ? 0 : given.x;
        strange = groups > MOST_AT_ONCE || (groups != 0 && (given.y != 1 || given.z != 1));
        groups = groups > MOST_AT_ONCE ? 0 : groups;
    }
    bool listed = groups != 0 && !strange;
    uint to = OF_DRAWS + OF_A_DRAW * n;
    if (listed) {
        uint kind = b.w & (NAMES_AS_NUMBERS | NAMES_AS_FLOATS | BELOW_ZERO_TOO | WRAPS);
        uint power = a.y >> 29;
        bool named = (a.y & NAMED) != 0;
        bool bounded = (a.y & BOUNDED) != 0;
        View mesh = view_in(a.z, a.w);
        uint pieces = word_at(mesh, 0) & 0x1ffff;
        uint first = power == 0 ? 0 : word_at(mesh, 12);
        uint counted = 0;
        if (bounded && (named || power != 0)) {
            counted = word_at(view_in(a.z, b.y), a.y << 2 & 0x1ffffffc);
        }
        uint names = a.y & 0x3ff;
        uint from = a.y >> 6 & 0x1ffff0;
        if (named && bounded) {
            named = (counted & NO_NAMES) != NO_NAMES;
            if (named) {
                View memory = view_in(a.z, b.z);
                names = (b.w & LIST_IN_CONSTANTS) != 0 ? constant_at(memory, LIST_AT) : word_at(memory, LIST_AT);
                from = (counted & NO_NAMES) << 4;
            }
        }
        View of_names = (View)0;
        if (named) {
            kind |= HAS_NAMES;
            if ((b.w & NAMES_IN_THE_HEAP) != 0) {
                of_names.slot = min(names, last);
                of_names.shift = shifts.Load(min(names, 0x1fffff) << 2);
            } else {
                of_names = view_in(a.z, b.x + names);
            }
        }
        if (bounded && power != 0) {
            kind |= HAS_A_LIMIT;
        }
        groups = pieces == 0 ? 0 : groups;
        listed = pieces != 0;
        work[to] = mesh.slot;
        work[to + 1] = mesh.shift;
        work[to + 2] = pieces;
        work[to + 3] = kind | power << 8;
        work[to + 4] = first & 0x3fff;
        work[to + 5] = of_names.slot;
        work[to + 6] = of_names.shift;
        work[to + 7] = from;
        work[to + 8] = counted >> 15;
    }
    if (n == 0) {
        listed_in_all = 0;
        draws_alone = 0;
        groups_alone = 0;
        of_another_kind = 0;
    }
    uint own = listed ? groups : 0;
    many[n] = own;
    [unroll] for (uint bit = 1; bit < DRAWS; bit <<= 1) {
        GroupMemoryBarrierWithGroupSync();
        if ((n & bit) != 0) {
            many[n] += many[(n & ~(bit - 1)) - 1];
        }
    }
    GroupMemoryBarrierWithGroupSync();
    uint start = anew != 0 ? 0 : held[0];
    uint last_group = many[n];
    listed = listed && last_group <= MOST_AT_ONCE && start + last_group <= rooms;
    bool alone = groups != 0 && !listed;
    InterlockedMax(listed_in_all, listed ? last_group : 0);
    InterlockedAdd(draws_alone, alone ? 1 : 0);
    InterlockedAdd(groups_alone, alone ? groups : 0);
    InterlockedAdd(of_another_kind, strange ? 1 : 0);
    AllMemoryBarrierWithGroupSync();
    if (n == 0) {
        uint used = start + listed_in_all;
        held[0] = used;
        held[1] = max(held[1], used);
        held[2] += draws_alone;
        held[3] += of_another_kind;
        held[4] += groups_alone;
        work[0] = listed_in_all;
        work[1] = 1;
        work[2] = 1;
        told[0] = held[1];
        told[1] = held[2];
        told[2] = held[3];
        told[3] = held[4];
        uint of_line = 6 + (of_the_log & 1);
        if (of_the_log > held[5]) {
            held[5] = of_the_log;
            held[of_line] = 0;
        }
        held[of_line] = max(held[of_line], used);
        told[4 + (of_the_log & 3)] = held[of_line];
    }
    uint first_group = last_group - own;
    uint from_index = listed ? (1 + start + first_group) * ROOM : 0;
    work[FIRSTS + n] = first_group;
#if OF_A_SERIES < 384
    list.Store(4 * n, UNLISTED + n);
    if (n < ROOM - DRAWS) {
        list.Store(4 * (DRAWS + n), UNLISTED + DRAWS + n);
    }
#else
    if (n < ROOM) {
        list.Store(4 * n, UNLISTED + n);
    }
#endif
    if (there) {
        work[to + 9] = from_index;
        work[to + 10] = own;
        draws[5 * n] = alone ? ROOM : 0;
        draws[5 * n + 1] = alone ? groups : 1;
        draws[5 * n + 2] = from_index;
        draws[5 * n + 3] = 0;
        draws[5 * n + 4] = 0;
    }
}

struct Draw {
    View mesh;
    uint pieces;
    uint kind;
    uint counts;
    View names;
    uint from;
    uint limit;
    uint to;
    uint groups;
};

Draw draw_at(uint n) {
    uint of = OF_DRAWS + OF_A_DRAW * n;
    Draw d;
    d.mesh.slot = work[of];
    d.mesh.shift = work[of + 1];
    d.pieces = work[of + 2];
    d.kind = work[of + 3];
    d.counts = work[of + 4];
    d.names.slot = work[of + 5];
    d.names.shift = work[of + 6];
    d.from = work[of + 7];
    d.limit = work[of + 8];
    d.to = work[of + 9];
    d.groups = work[of + 10];
    return d;
}

uint power_of(Draw d) {
    return d.kind >> 8;
}

uint copies_in(Draw d, uint group) {
    uint copies = 1u << power_of(d);
    uint first = group << power_of(d);
    return (d.kind & HAS_A_LIMIT) != 0 ? min(first + copies, d.limit) - first : copies;
}

uint piece_of(Draw d, uint nth) {
    if ((d.kind & HAS_NAMES) != 0) {
        uint at = d.from + ((d.kind & HAS_A_LIMIT) != 0 ? min(nth, d.limit - 1) : nth);
        int name;
        if ((d.kind & NAMES_AS_FLOATS) != 0) {
            Buffer<float4> names = ResourceDescriptorHeap[NonUniformResourceIndex(d.names.slot)];
            name = asint(names.Load(at).x);
        } else if ((d.kind & NAMES_AS_NUMBERS) != 0) {
            Buffer<uint> names = ResourceDescriptorHeap[NonUniformResourceIndex(d.names.slot)];
            name = int(names.Load(at));
        } else {
            name = int(word_at(d.names, at << 2));
        }
        if (name >= 0 || (d.kind & BELOW_ZERO_TOO) != 0) {
            return uint(name) & 0xffff;
        }
    }
    return (d.kind & WRAPS) != 0 ? nth % d.pieces : (nth < d.pieces ? nth : 0);
}

uint2 row_of(Draw d, uint nth) {
    ByteAddressBuffer memory = ResourceDescriptorHeap[NonUniformResourceIndex(d.mesh.slot)];
    return memory.Load2(placed(d.mesh, 12 + 16 * piece_of(d, nth)));
}

uint triangles_in(uint2 row, uint copies) {
    uint vertices = (row.x & 127) + 1;
    uint triangles = (row.x >> 7 & 127) + 1;
    bool drawn = copies - 1 < THREADS && copies * vertices <= THREADS && copies * triangles <= THREADS;
    return drawn ? copies * triangles : 0;
}

groupshared uint before;

[numthreads(128, 1, 1)]
void write(uint g : SV_GroupID, uint t : SV_GroupIndex) {
    uint n = 0;
    [unroll] for (uint part = DRAWS / 2; part != 0; part >>= 1) {
        n += work[FIRSTS + n + part] <= g ? part : 0;
    }
    Draw d = draw_at(n);
    uint group = g - work[FIRSTS + n];
    if (t == 0) {
        before = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    if (t < group) {
        uint sum = 0;
        for (uint other = t; other < group; other += THREADS) {
            sum += triangles_in(row_of(d, other << power_of(d)), copies_in(d, other));
        }
        InterlockedAdd(before, sum);
    }
    GroupMemoryBarrierWithGroupSync();
    uint copy = 0;
    uint own = t;
    uint piece = 0;
    if (power_of(d) != 0) {
        uint each = (d.counts >> 7) + 1;
        copy = t / each;
        own = t % each;
        piece = t / ((d.counts & 127) + 1);
    }
    uint nth = group << power_of(d);
    uint2 row = row_of(d, nth + piece);
    uint2 of_the_group = row;
    if (piece != 0) {
        of_the_group = row_of(d, nth);
    }
    uint triangles = triangles_in(of_the_group, copies_in(d, group));
    if (t == 0 && group + 1 == d.groups) {
        draws[5 * n] = 3 * (before + triangles);
    }
    if (t < triangles) {
        ByteAddressBuffer memory = ResourceDescriptorHeap[NonUniformResourceIndex(d.mesh.slot)];
        uint vertices = (row.x & 127) + 1;
        uint first = (row.x << 1 & 0x10000) + (row.y >> 16);
        uint corners = memory.Load(placed(d.mesh, 12 + 16 * d.pieces + 4 * (first + own)));
        uint3 three = uint3(corners & 127, corners >> 7 & 127, corners >> 14 & 127);
        three = any(three >= vertices) ? 0 : three;
        list.Store3(4 * (d.to + 3 * (before + t)), three + copy * vertices + (group << 7));
    }
}
