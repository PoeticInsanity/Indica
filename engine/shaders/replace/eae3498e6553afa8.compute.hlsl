// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);

static const uint NULL_SLOT = 999999u;
static const uint HEAP_VIEW_SLOT = 606783u;
static const uint MAX_BYTE = 2147483584u;
static const uint MAX_ELEMENT = 134217727u;
static const uint MAX_SHIFT_SLOT = 2097151u;
static const uint CLASSES = 25u;

groupshared uint class_counts[CLASSES];

uint table_entry(uint t, uint b) { return table_lists.Load(((t + b) >> 5u) << 2u); }

ByteAddressBuffer entry_view(uint e) { return ResourceDescriptorHeap[min((e >> 31u) != 0u ? HEAP_VIEW_SLOT : e, NULL_SLOT)]; }
uint entry_shift(uint e) { return (e >> 31u) != 0u ? e << 4u : view_shifts.Load(min(e, MAX_SHIFT_SLOT) << 2u); }

uint shifted(uint shift, uint off) { return min(max(off, off + shift), MAX_BYTE); }

uint mul_high(uint a, uint b)
{
    uint al = a & 0xffffu, ah = a >> 16u, bl = b & 0xffffu, bh = b >> 16u;
    uint lo = al * bl, mid1 = al * bh, mid2 = ah * bl;
    uint carry = ((lo >> 16u) + (mid1 & 0xffffu) + (mid2 & 0xffffu)) >> 16u;
    return ah * bh + (mid1 >> 16u) + (mid2 >> 16u) + carry;
}

uint estimate(uint d)
{
    precise float r = 1.0f / float(d);
    precise float s = asfloat(0x4f7ffffeu) * r;
    precise bool zero = r == 0.0f;
    uint z = uint(zero ? 0.0f : s);
    return z + mul_high(z, (0u - d) * z);
}

void place(uint n, uint d, uint z, out uint x, out uint y)
{
    uint q = mul_high(n, z);
    uint r = n - q * d;
    bool once = d <= r;
    r = once ? r - d : r;
    bool twice = d <= r;
    r = twice ? r - d : r;
    q = once ? q + 1u : q;
    q = twice ? q + 1u : q;
    x = r;
    y = q;
}

bool taken(uint n, uint count, uint d, uint z, float w, float h)
{
    uint x, y;
    place(n, d, z, x, y);
    precise bool inside = w > float(x << 4u) && h > float(y << 4u);
    return inside && n < count;
}

uint classes_of(uint v, uint f)
{
    if ((v & 1u) == 0u)
        return 0u;
    bool b10 = ((v >> 10u) & 1u) != 0u;
    bool b11 = ((v >> 11u) & 1u) != 0u;
    bool s = (v & 0x200u) == 0u && ((v & 0x10u) | ((f >> 8u) & 1u)) != 0u;
    uint a;
    if ((v & 2u) == 0u)
        a = b11 ? (b10 ? 15u : (s ? 12u : 10u)) : (b10 ? 6u : (s ? 3u : 1u));
    else
        a = b11 ? (s ? (b10 ? 14u : 11u) : (b10 ? 13u : 9u)) : (s ? (b10 ? 5u : 2u) : (b10 ? 4u : 0u));
    uint mask = 1u << a;
    if ((v & 0x2004u) != 0u)
        mask |= 1u << ((((v >> 13u) & 1u) != 0u ? 20u : 18u) + ((v >> 6u) & 1u));
    return mask;
}

[numthreads(1024, 1, 1)]
void main(uint3 group : SV_GroupID, uint tid : SV_GroupIndex)
{
    uint g = group.x + ud[1].z;

    uint ce = table_entry(ud[1].y, 0x60u);
    ByteAddressBuffer constants = entry_view(ce);
    uint3 k = constants.Load4(min((ce >> 31u) != 0u ? ce << 4u : 0u, MAX_BYTE)).xyz;
    uint f = k.x, count = k.y, d = k.z;

    uint se = table_entry(ud[1].y, 0x0u);
    ByteAddressBuffer size_view = entry_view(se);
    uint size_shift = entry_shift(se);
    float w = asfloat(size_view.Load(shifted(size_shift, 0x44u)));
    float h = asfloat(size_view.Load(shifted(size_shift, 0x48u)));

    uint z = estimate(d);
    uint first = g << 10u;
    if (!taken(first, count, d, z, w, h))
        return;

    if (tid < CLASSES)
        class_counts[tid] = 0u;
    GroupMemoryBarrierWithGroupSync();

    uint n = first + tid;
    uint mask = 0u;
    if (taken(n, count, d, z, w, h))
    {
        RWBuffer<float4> words = ResourceDescriptorHeap[min(table_entry(ud[1].x, 0x780u), NULL_SLOT)];
        uint v = asuint(words[min((count << 1u) + n, MAX_ELEMENT)].x);
        mask = classes_of(v, f);
    }

    uint left = WaveActiveBitOr(mask);
    while (left != 0u)
    {
        uint c = firstbitlow(left);
        left &= left - 1u;
        uint lanes = WaveActiveCountBits(((mask >> c) & 1u) != 0u);
        if (WaveIsFirstLane())
            InterlockedAdd(class_counts[c], lanes);
    }
    GroupMemoryBarrierWithGroupSync();

    if (tid < CLASSES)
    {
        uint oe = table_entry(ud[1].y, 0x40u);
        RWByteAddressBuffer counts = ResourceDescriptorHeap[min(oe, NULL_SLOT)];
        counts.Store(shifted(entry_shift(oe), g * 100u + (tid << 2u)), class_counts[tid]);
    }
}
