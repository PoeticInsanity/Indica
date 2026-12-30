// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define LAST_SLOT 606782
#define LAST_BYTE 0x7fffffc0
#define TILE 32.0

ByteAddressBuffer shiftBuf : register(t253, space1);

struct Place
{
    float3 x;
    float3 y;
    float3 z;
    float3 at;
};

struct Block
{
    ByteAddressBuffer bytes;
    uint shift;
};

Block Opened(uint slot)
{
    Block block;
    slot = min(slot, LAST_SLOT);
    block.bytes = ResourceDescriptorHeap[slot];
    block.shift = shiftBuf.Load(slot << 2);
    return block;
}

uint In(uint at, uint shift) { return min(max(at, at + shift), LAST_BYTE); }

float3 Turned(Place place, float3 v) { return mad(v.z, place.z, mad(v.y, place.y, v.x * place.x)); }

float2 Tile(uint packed) { return float2(int(packed << 16) >> 16, int(packed) >> 16); }

float3 FromCamera(float3 at, float4 camera)
{
    float2 tile = trunc(at.xy / TILE);
    return float3(mad(TILE, tile - Tile(asuint(camera.w)), mad(-TILE, tile, at.xy - camera.xy)), at.z - camera.z);
}

float Squared(float3 v) { return mad(v.z, v.z, mad(v.y, v.y, v.x * v.x)); }
