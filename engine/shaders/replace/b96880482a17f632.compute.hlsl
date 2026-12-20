// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);

static const uint NULL_SLOT = 999999u;
static const uint TITLE_SLOTS_END = 606782u;
static const uint HEAP_VIEW_SLOT = 606783u;
static const uint MAX_BYTE = 2147483584u;

uint table_entry(uint table, uint b) { return table_lists.Load(((table + b) >> 5u) << 2u); }
uint table_slot(uint table, uint b) { return min(table_entry(table, b), NULL_SLOT); }
uint heap_slot(uint b) { return min(b >> 5u, TITLE_SLOTS_END); }

struct View { uint slot; uint shift; };
View view_of(uint slot) { View v; v.slot = slot; v.shift = view_shifts.Load(slot * 4u); return v; }
uint shifted(View v, uint off) { uint b = off + v.shift; return b < v.shift ? off : b; }
uint at(View v, uint off) { return min(shifted(v, off), MAX_BYTE); }

ByteAddressBuffer srv(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
ByteAddressBuffer srv_nu(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[NonUniformResourceIndex(i)]; return r; }
RWByteAddressBuffer uav(uint i) { RWByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
Buffer<float4> typed_nu(uint i) { Buffer<float4> r = ResourceDescriptorHeap[NonUniformResourceIndex(i)]; return r; }
Texture2D<float4> tex(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }

uint4 table_cbv(uint e, uint row)
{
    bool placed = (e >> 31u) != 0u;
    ByteAddressBuffer b = ResourceDescriptorHeap[min(placed ? HEAP_VIEW_SLOT : e, NULL_SLOT)];
    return b.Load4((placed ? (e << 4u) : 0u) + (row << 4u));
}

float mul_legacy(float a, float b) { precise float p = a * b; return (a == 0.0f || b == 0.0f) ? 0.0f : p; }

struct Bindings
{
    View objects;
    View instances;
    View key_views;
    View views;
    View decals;
    uint decal_boxes;
    uint4 c1;
};

uint3 triangle_indices(uint w0, uint tri)
{
    uint s = heap_slot(w0 << 5u);
    if (int(w0) >= 0) {
        Buffer<float4> ib = typed_nu(s);
        uint i = 3u * tri;
        return uint3(asuint(ib.Load(i).x), asuint(ib.Load(i + 1u).x),
                     asuint(ib.Load(i + 2u).x));
    }
    ByteAddressBuffer b = srv_nu(s);
    View sv = view_of(s);
    uint2 h0 = b.Load2(at(sv, 0u));
    uint records = ((h0.x << 4u) & 0x1ffff0u) | 12u;
    uint e = b.Load(at(sv, records + (tri << 2u)));
    uint2 h1 = b.Load2(at(sv, ((e >> 17u) & 0x7ff0u) + 12u));
    uint base = records + (h0.y << 2u) + ((((h1.x << 2u) & 0x10000u) | (h1.y & 0xffffu)) << 1u);
    uint3 off = base + uint3((e << 1u) & 0xfeu, (e >> 6u) & 0xfeu, (e >> 13u) & 0xfeu);
    uint3 idx;
    [unroll] for (uint k = 0u; k < 3u; k++) {
        uint w = b.Load(at(sv, off[k] & 0x7ffffffcu));
        idx[k] = ((off[k] >> 1u) & 1u) == 1u ? (w >> 16u) : (w & 0xffffu);
    }
    return idx;
}

struct Vertices
{
    View view;
    uint pos_word, nrm_word;
    float3 qbase; uint qorder; float3 qscale;
};

float3 vertex_position(Vertices v, uint i)
{
    uint fmt = v.pos_word & 31u;
    uint off = ((v.pos_word >> 3u) & 60u) * i + ((v.pos_word >> 7u) & 0x1fffffcu);
    ByteAddressBuffer b = srv_nu(v.view.slot);
    if (fmt == 3u) return asfloat(b.Load3(at(v.view, off)));
    if (fmt != 2u) return float3(0.0f, 0.0f, 0.0f);
    uint2 r = b.Load2(at(v.view, off));
    precise float x = mad(float(r.x >> 8u), v.qscale.x, v.qbase.x);
    precise float y = mad(float((r.x & 0xffu) | ((r.y & 0xffffu) << 8u)), v.qscale.y, v.qbase.y);
    precise float z = mad(float(r.y >> 16u), v.qscale.z, v.qbase.z);
    precise float3 p = float3(x, y, z);
    if (v.qorder == 1u) p = float3(x, z, y);
    else if (v.qorder != 0u) p = float3(z, y, x);
    return p.zyx;
}

float3 octahedral(precise float x, precise float y)
{
    precise float z = (1.0f - abs(x)) - abs(y);
    precise float t = saturate(-z);
    precise float y2 = ((0.0f <= y) ? -t : t) + y;
    precise float x2 = ((0.0f <= x) ? -t : t) + x;
    precise float l = mad(z, z, mad(x2, x2, mul_legacy(y2, y2)));
    precise float r = rsqrt(l);
    return float3(mul_legacy(x2, r), mul_legacy(y2, r), mul_legacy(r, z));
}

float3 vertex_normal(Vertices v, uint i)
{
    uint fmt = v.nrm_word & 31u;
    if (fmt != 1u && fmt != 7u) return float3(0.0f, 0.0f, 0.0f);
    uint off = ((v.nrm_word >> 3u) & 60u) * i + ((v.nrm_word >> 7u) & 0x1fffffcu);
    uint n = srv_nu(v.view.slot).Load(at(v.view, off));
    const float k10 = asfloat(0x3b002008u);
    const float k8 = asfloat(0x3c008081u);
    if (fmt == 7u)
        return float3(mad(k10, float(n & 0x3ffu), -1.0f), mad(k10, float((n >> 10u) & 0x3ffu), -1.0f),
                      mad(k10, float((n >> 20u) & 0x3ffu), -1.0f));
    if (int(n) < 0)
        return octahedral(mad(k10, float(n & 0x3ffu), -1.0f), mad(k10, float((n >> 10u) & 0x3ffu), -1.0f));
    return octahedral(mad(k8, float(n & 0xffu), -1.0f), mad(k8, float((n >> 8u) & 0xffu), -1.0f));
}

bool pixel_hit(Bindings g, uint px, uint py, uint tile_texture)
{
    uint4 vis = asuint(tex(tile_texture).Load(int3(px, py, 0)));
    bool has_obj = (vis.y & 0xffffu) != 0u;
    if (!has_obj) return false;

    uint obj = (vis.y & 0xffffu) - 1u;
    uint key = srv(g.instances.slot).Load(g.instances.shift + (vis.y >> 16u) * 48u + 32u) & 0xffffu;
    uint objectAddr = g.objects.shift + obj * 12u;
    uint fields = uav(g.objects.slot).Load(objectAddr + 8u);
    uint view = srv(g.key_views.slot).Load(g.key_views.shift + key * 8u);
    uint mask_set = (fields & g.c1.x) >> (firstbitlow(g.c1.x) & 31u);
    if (!(key != 0u && view != 0xffffffffu && mask_set < 64u)) return false;

    uint vr = view * 1472u;
    ByteAddressBuffer views = srv(g.views.slot);
    uint4 mask = views.Load4(at(g.views, vr + (mask_set << 4u) + 448u));
    if (!any(mask)) return false;

    uint2 descriptors = uav(g.objects.slot).Load2(objectAddr);
    const float k24 = asfloat(0x33800001u);
    precise float bz = float(vis.z & 0xffffffu);
    precise float bw = float(vis.w & 0xffffffu);
    precise float b1 = saturate(mul_legacy(k24, bw));
    precise float b0 = saturate(mul_legacy(k24, bz));
    precise float b2 = saturate(mul_legacy(-bz, k24) + 1.0f) - b1;
    uint decal_part = (fields & g.c1.y) >> (firstbitlow(g.c1.y) & 31u);

    uint3 idx = triangle_indices(descriptors.x, vis.x & 0x7ffffu);

    Vertices v;
    v.view = view_of(heap_slot(descriptors.y << 5u));
    ByteAddressBuffer vb = srv_nu(v.view.slot);
    uint3 layout = vb.Load3(at(v.view, 0u));
    v.pos_word = layout.x;
    v.nrm_word = layout.z;
    v.qbase = 0.0f; v.qorder = 0u; v.qscale = 0.0f;
    if ((v.pos_word & 31u) == 2u) {
        uint4 q = vb.Load4(at(v.view, 96u));
        v.qbase = asfloat(q.xyz); v.qorder = q.w;
        v.qscale = asfloat(vb.Load3(at(v.view, 112u)));
    }

    float3 p0 = vertex_position(v, idx.x), p1 = vertex_position(v, idx.y), p2 = vertex_position(v, idx.z);
    precise float3 pos, nrm;
    [unroll] for (uint c = 0u; c < 3u; c++)
        pos[c] = mad(p2[c], b2, mad(p1[c], b1, mul_legacy(p0[c], b0)));

    float3 n0 = vertex_normal(v, idx.x), n1 = vertex_normal(v, idx.y), n2 = vertex_normal(v, idx.z);
    [unroll] for (uint j = 0u; j < 3u; j++)
        nrm[j] = mad(n2[j], b2, mad(n1[j], b1, mul_legacy(n0[j], b0)));

    float3 origin = asfloat(views.Load3(at(g.views, vr + 128u)));
    float3 extent = asfloat(views.Load3(at(g.views, vr + 144u)));
    uint first_decal = views.Load(at(g.views, vr + 160u));
    precise float3 rel = pos - origin;
    precise float3 cell = float3(mul_legacy(extent.x, asfloat(0x3a001002u)),
                                 mul_legacy(extent.y, asfloat(0x3a802008u)),
                                 mul_legacy(extent.z, asfloat(0x3a001002u)));
    uint part = 0xc0u + 0x5cu * decal_part;

    ByteAddressBuffer decals = srv(g.decals.slot);
    Texture2D<float4> boxes = tex(g.decal_boxes);
    [loop] for (uint word = 0u; word < 4u; word++) {
        uint bits = word == 3u ? mask.w : word == 2u ? mask.z : word == 1u ? mask.y : mask.x;
        [loop] while (bits != 0u) {
            uint bit = firstbitlow(bits);
            bits &= bits - 1u;
            uint r = (bit + first_decal + (word << 5u)) * 420u;
            int bx = int(asfloat(decals.Load(at(g.decals, r))));
            uint half_word = decals.Load(at(g.decals, r + part));
            precise float scale = asfloat(decals.Load(at(g.decals, r + 12u)));
            precise float inv = 1.0f / mad(f16tof32(half_word), scale, 0.0f);
            uint box = asuint(boxes.Load(int3(bx, view, 0)).x);
            precise float dy = mul_legacy(mad(float((box >> 11u) & 0x3ffu) + 0.5f, -cell.y, rel.y), inv);
            precise float dx = mul_legacy(mad(float(box >> 21u) + 0.5f, -cell.x, rel.x), inv);
            precise float dz = mul_legacy(mad(float(box & 0x7ffu) + 0.5f, -cell.z, rel.z), inv);
            precise float d2 = mad(dz, dz, mad(dx, dx, mul_legacy(dy, dy)));
            if (1.0f > d2) {
                float3 dir = asfloat(decals.Load3(at(g.decals, r + 16u)));
                precise float facing = mad(dir.z, nrm.z, mad(dir.x, nrm.x, mul_legacy(dir.y, nrm.y)));
                precise bool faces = !(0.0f >= facing);
                if (faces) return true;
            }
        }
    }
    return false;
}

groupshared uint pixel_hit_of[64];

[numthreads(64, 1, 1)]
void main(uint3 group_id : SV_GroupID, uint t : SV_GroupIndex)
{
    uint table0 = ud[1].x, table1 = ud[1].y;

    uint4 c0 = table_cbv(table_entry(table1, 128u), 0u);
    View tiles = view_of(table_slot(table1, 96u));
    uint tile = c0.w * c0.z + ~(group_id.x + ud[1].w);
    uint word = uav(tiles.slot).Load(at(tiles, tile * 4u));
    if (word == 0xffffffffu) return;

    uint x0 = (word << 3u) & 0x7fff8u, y0 = ((word >> 16u) & 0xffffu) << 3u;
    if (c0.y <= y0 || c0.x <= x0) return;
    uint px = (t & 7u) | x0, py = y0 + (t >> 3u);
    bool inside = !(c0.y <= py || c0.x <= px);

    bool hit = false;
    if (inside) {
        Bindings g;
        g.objects = view_of(table_slot(table0, 3456u));
        g.instances = view_of(table_slot(table0, 1376u));
        g.key_views = view_of(table_slot(table0, 960u));
        g.views = view_of(table_slot(table0, 1280u));
        g.decals = view_of(table_slot(table0, 544u));
        g.decal_boxes = table_slot(table0, 1888u);
        g.c1 = table_cbv(table_entry(table1, 128u), 1u);
        hit = pixel_hit(g, px, py, table_slot(table1, 32u));

        if (t < 4u) {
            View masks = view_of(table_slot(table1, 64u));
            uav(masks.slot).Store(at(masks, tile * 16u + (t << 2u)), 0xffffffffu);
        }
    }

    pixel_hit_of[t] = hit ? 1u : 0u;
    GroupMemoryBarrierWithGroupSync();
    if (t == 0u) {
        uint any_hit = 0u;
        [unroll] for (uint i = 0u; i < 64u; i++) any_hit |= pixel_hit_of[i];
        if (any_hit == 0u) uav(tiles.slot).Store(at(tiles, tile * 4u), 0xffffffffu);
    }
}
