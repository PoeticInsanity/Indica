// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef KELVAROQ_HOST_WAVE_HLSLI
#define KELVAROQ_HOST_WAVE_HLSLI

#ifndef KELVAROQ_HOST_WAVE
#define KELVAROQ_HOST_WAVE 32
#endif

#if KELVAROQ_HOST_WAVE == 32

#define KELVAROQ_WAVE_ENTER(i)
static uint kelvaroq_thread64;
#define KELVAROQ_GROUP64_ENTER(i) kelvaroq_thread64 = (i)
#define KELVAROQ_THREAD_INDEX kelvaroq_thread64
#define KELVAROQ_WAVE_BASE(v) (v)
#define KELVAROQ_STORE_OR(slot, v) slot = (v)
#define KELVAROQ_STORE_ADD(slot, v) slot = (v)
#ifdef KELVAROQ_LDS_FENCES
#define KELVAROQ_GROUP32_SYNC() GroupMemoryBarrierWithGroupSync()
#else
#define KELVAROQ_GROUP32_SYNC()
#endif
#define kelvaroq_group32_min(v) WaveActiveMin(v)
#define kelvaroq_group32_min_u(v) WaveActiveMin(v)
#define kelvaroq_group32_sum(v) WaveActiveSum(v)
#define kelvaroq_group32_ballot(c) WaveActiveBallot(c)
#define kelvaroq_group32_first(v) WaveReadLaneFirst(v)
#define KELVAROQ_HALF_REGION(n) 0u
#define kelvaroq_group32_any(d) WaveActiveAnyTrue(d)
#define kelvaroq_group32_differs(v) (countbits(WaveActiveBallot(!(WaveReadLaneAt((v), firstbitlow(WaveActiveBallot(true).x)) == (v))).x) != 0u)
#define kelvaroq_group32_differs_f(v) (countbits(WaveActiveBallot(!(asfloat(WaveReadLaneAt(asuint(v), firstbitlow(WaveActiveBallot(true).x))) == (v))).x) != 0u)

#else

static uint kelvaroq_thread;

uint kelvaroq_wave_start() { return (kelvaroq_thread - WaveGetLaneIndex()) & 31u; }
uint kelvaroq_console_lane() { return kelvaroq_thread & 31u; }
uint4 kelvaroq_console_ballot(uint4 host) { return uint4(host.x << kelvaroq_wave_start(), 0u, 0u, 0u); }
uint kelvaroq_host_lane(uint console) { return (console - kelvaroq_wave_start()) & (KELVAROQ_HOST_WAVE - 1u); }

#define KELVAROQ_WAVE_ENTER(i) kelvaroq_thread = (i)
#define KELVAROQ_THREAD_INDEX kelvaroq_thread
#define KELVAROQ_GROUP64_ENTER(i)
#define KELVAROQ_WAVE_BASE(v) (kelvaroq_thread & 4294967264u)
#define KELVAROQ_STORE_OR(slot, v) { if (kelvaroq_console_lane() == 0u) { slot = 0u; } GroupMemoryBarrierWithGroupSync(); InterlockedOr(slot, (v)); }
#define KELVAROQ_STORE_ADD(slot, v) { if (kelvaroq_console_lane() == 0u) { slot = 0u; } GroupMemoryBarrierWithGroupSync(); if (WaveIsFirstLane()) { InterlockedAdd(slot, (v)); } }

groupshared uint kelvaroq_group32_slots[4];
#define KELVAROQ_GROUP32_SYNC() GroupMemoryBarrierWithGroupSync()
uint kelvaroq_group32_half() { return (kelvaroq_thread >> 4u) & 1u; }
#define KELVAROQ_HALF_REGION(n) (kelvaroq_group32_half() * (n))
uint2 kelvaroq_group32_pair(uint v)
{
    if (WaveIsFirstLane()) { kelvaroq_group32_slots[kelvaroq_group32_half()] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint2 r = uint2(kelvaroq_group32_slots[0], kelvaroq_group32_slots[1]);
    GroupMemoryBarrierWithGroupSync();
    return r;
}
float kelvaroq_group32_min(float v) { uint2 p = kelvaroq_group32_pair(asuint(WaveActiveMin(v))); return min(asfloat(p.x), asfloat(p.y)); }
uint kelvaroq_group32_min_u(uint v) { uint2 p = kelvaroq_group32_pair(WaveActiveMin(v)); return min(p.x, p.y); }
float kelvaroq_group32_sum(float v) { uint2 p = kelvaroq_group32_pair(asuint(WaveActiveSum(v))); return asfloat(p.x) + asfloat(p.y); }
uint4 kelvaroq_group32_ballot(bool c) { uint2 p = kelvaroq_group32_pair(kelvaroq_console_ballot(WaveActiveBallot(c)).x); return uint4(p.x | p.y, 0u, 0u, 0u); }
uint kelvaroq_group32_first(uint v)
{
    if (kelvaroq_thread == 0u) { kelvaroq_group32_slots[2] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint r = kelvaroq_group32_slots[2];
    GroupMemoryBarrierWithGroupSync();
    return r;
}
bool kelvaroq_group32_any(bool d) { uint2 p = kelvaroq_group32_pair(WaveActiveAnyTrue(d) ? 1u : 0u); return (p.x | p.y) != 0u; }
bool kelvaroq_group32_differs(uint v) { return kelvaroq_group32_any(kelvaroq_group32_first(v) != v); }
bool kelvaroq_group32_differs_f(float v) { return kelvaroq_group32_any(!(asfloat(kelvaroq_group32_first(asuint(v))) == v)); }

#define WaveGetLaneIndex() kelvaroq_console_lane()
#define WaveActiveBallot(c) kelvaroq_console_ballot(WaveActiveBallot(c))
#define WaveReadLaneAt(v, lane) WaveReadLaneAt(v, kelvaroq_host_lane(lane))

#endif

#define KELVAROQ_GROUP64_WAVES (64u / KELVAROQ_HOST_WAVE)
groupshared uint kelvaroq_group64_slots[4];
uint4 kelvaroq_group64_gather(uint v)
{
    if (WaveIsFirstLane()) { kelvaroq_group64_slots[KELVAROQ_THREAD_INDEX / KELVAROQ_HOST_WAVE] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint4 r = uint4(kelvaroq_group64_slots[0], kelvaroq_group64_slots[1], kelvaroq_group64_slots[0], kelvaroq_group64_slots[0]);
    if (KELVAROQ_GROUP64_WAVES > 2u) { r.z = kelvaroq_group64_slots[2]; r.w = kelvaroq_group64_slots[3]; }
    GroupMemoryBarrierWithGroupSync();
    return r;
}
float kelvaroq_group64_min(float v) { uint4 p = kelvaroq_group64_gather(asuint(WaveActiveMin(v))); return min(min(asfloat(p.x), asfloat(p.y)), min(asfloat(p.z), asfloat(p.w))); }
uint kelvaroq_group64_min_u(uint v) { uint4 p = kelvaroq_group64_gather(WaveActiveMin(v)); return min(min(p.x, p.y), min(p.z, p.w)); }
float kelvaroq_group64_sum(float v)
{
    uint4 p = kelvaroq_group64_gather(asuint(WaveActiveSum(v)));
    return asfloat(p.x) + asfloat(p.y) + ((KELVAROQ_GROUP64_WAVES > 2u) ? (asfloat(p.z) + asfloat(p.w)) : 0.0f);
}
bool kelvaroq_group64_any(bool d) { uint4 p = kelvaroq_group64_gather(WaveActiveAnyTrue(d) ? 1u : 0u); return (p.x | p.y | p.z | p.w) != 0u; }
uint kelvaroq_group64_first(uint v)
{
    if (KELVAROQ_THREAD_INDEX == 0u) { kelvaroq_group64_slots[0] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint r = kelvaroq_group64_slots[0];
    GroupMemoryBarrierWithGroupSync();
    return r;
}

#endif
