// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COROQ_HOST_WAVE_HLSLI
#define COROQ_HOST_WAVE_HLSLI

#ifndef COROQ_HOST_WAVE
#define COROQ_HOST_WAVE 32
#endif

#if COROQ_HOST_WAVE == 32

#define COROQ_WAVE_ENTER(i)
static uint coroq_thread64;
#define COROQ_GROUP64_ENTER(i) coroq_thread64 = (i)
#define COROQ_THREAD_INDEX coroq_thread64
#define COROQ_WAVE_BASE(v) (v)
#define COROQ_STORE_OR(slot, v) slot = (v)
#define COROQ_STORE_ADD(slot, v) slot = (v)
#ifdef COROQ_LDS_FENCES
#define COROQ_GROUP32_SYNC() GroupMemoryBarrierWithGroupSync()
#else
#define COROQ_GROUP32_SYNC()
#endif
#define COROQ_GROUP32_TURN()
#define COROQ_GROUP32_ALL(c) (c)
#define coroq_group32_min(v) WaveActiveMin(v)
#define coroq_group32_min_u(v) WaveActiveMin(v)
#define coroq_group32_sum(v) WaveActiveSum(v)
#define coroq_group32_ballot(c) WaveActiveBallot(c)
#define coroq_group32_first(v) WaveReadLaneFirst(v)
#define COROQ_HALF_REGION(n) 0u
#define coroq_group32_any(d) WaveActiveAnyTrue(d)
#define coroq_group32_differs(v) (countbits(WaveActiveBallot(!(WaveReadLaneAt((v), firstbitlow(WaveActiveBallot(true).x)) == (v))).x) != 0u)
#define coroq_group32_differs_f(v) (countbits(WaveActiveBallot(!(asfloat(WaveReadLaneAt(asuint(v), firstbitlow(WaveActiveBallot(true).x))) == (v))).x) != 0u)

#else

static uint coroq_thread;

uint coroq_wave_start() { return (coroq_thread - WaveGetLaneIndex()) & 31u; }
uint coroq_console_lane() { return coroq_thread & 31u; }
uint4 coroq_console_ballot(uint4 host) { return uint4(host.x << coroq_wave_start(), 0u, 0u, 0u); }
uint coroq_host_lane(uint console) { return (console - coroq_wave_start()) & (COROQ_HOST_WAVE - 1u); }

#define COROQ_WAVE_ENTER(i) coroq_thread = (i)
#define COROQ_THREAD_INDEX coroq_thread
#define COROQ_GROUP64_ENTER(i)
#define COROQ_WAVE_BASE(v) (coroq_thread & 4294967264u)
#define COROQ_STORE_OR(slot, v) { if (coroq_console_lane() == 0u) { slot = 0u; } GroupMemoryBarrierWithGroupSync(); InterlockedOr(slot, (v)); }
#define COROQ_STORE_ADD(slot, v) { if (coroq_console_lane() == 0u) { slot = 0u; } GroupMemoryBarrierWithGroupSync(); if (WaveIsFirstLane()) { InterlockedAdd(slot, (v)); } }

groupshared uint coroq_group32_slots[4];
#define COROQ_GROUP32_SYNC() GroupMemoryBarrierWithGroupSync()
#define COROQ_GROUP32_TURN() AllMemoryBarrierWithGroupSync()
#define COROQ_GROUP32_ALL(c) (true)
uint coroq_group32_half() { return (coroq_thread >> 4u) & 1u; }
#define COROQ_HALF_REGION(n) (coroq_group32_half() * (n))
uint2 coroq_group32_pair(uint v)
{
    if (WaveIsFirstLane()) { coroq_group32_slots[coroq_group32_half()] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint2 r = uint2(coroq_group32_slots[0], coroq_group32_slots[1]);
    GroupMemoryBarrierWithGroupSync();
    return r;
}
float coroq_group32_min(float v) { uint2 p = coroq_group32_pair(asuint(WaveActiveMin(v))); return min(asfloat(p.x), asfloat(p.y)); }
uint coroq_group32_min_u(uint v) { uint2 p = coroq_group32_pair(WaveActiveMin(v)); return min(p.x, p.y); }
float coroq_group32_sum(float v) { uint2 p = coroq_group32_pair(asuint(WaveActiveSum(v))); return asfloat(p.x) + asfloat(p.y); }
uint4 coroq_group32_ballot(bool c) { uint2 p = coroq_group32_pair(coroq_console_ballot(WaveActiveBallot(c)).x); return uint4(p.x | p.y, 0u, 0u, 0u); }
uint coroq_group32_first(uint v)
{
    if (coroq_thread == 0u) { coroq_group32_slots[2] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint r = coroq_group32_slots[2];
    GroupMemoryBarrierWithGroupSync();
    return r;
}
bool coroq_group32_any(bool d) { uint2 p = coroq_group32_pair(WaveActiveAnyTrue(d) ? 1u : 0u); return (p.x | p.y) != 0u; }
bool coroq_group32_differs(uint v) { return coroq_group32_any(coroq_group32_first(v) != v); }
bool coroq_group32_differs_f(float v) { return coroq_group32_any(!(asfloat(coroq_group32_first(asuint(v))) == v)); }
bool coroq_group32_differs_among(bool here, float v)
{
    uint held = 0u;
    if (here) { held = WaveReadLaneFirst(asuint(v)); }
    uint2 some = coroq_group32_pair(WaveActiveAnyTrue(here) ? 1u : 0u);
    uint2 firsts = coroq_group32_pair(WaveActiveBitOr(held));
    float first = asfloat((some.x != 0u) ? firsts.x : firsts.y);
    return coroq_group32_any(here && !(first == v));
}

#define WaveGetLaneIndex() coroq_console_lane()
#define WaveActiveBallot(c) coroq_console_ballot(WaveActiveBallot(c))
#define WaveReadLaneAt(v, lane) WaveReadLaneAt(v, coroq_host_lane(lane))

#endif

#define COROQ_GROUP64_WAVES (64u / COROQ_HOST_WAVE)
groupshared uint coroq_group64_slots[4];
uint4 coroq_group64_gather(uint v)
{
    if (WaveIsFirstLane()) { coroq_group64_slots[COROQ_THREAD_INDEX / COROQ_HOST_WAVE] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint4 r = uint4(coroq_group64_slots[0], coroq_group64_slots[1], coroq_group64_slots[0], coroq_group64_slots[0]);
    if (COROQ_GROUP64_WAVES > 2u) { r.z = coroq_group64_slots[2]; r.w = coroq_group64_slots[3]; }
    GroupMemoryBarrierWithGroupSync();
    return r;
}
float coroq_group64_min(float v) { uint4 p = coroq_group64_gather(asuint(WaveActiveMin(v))); return min(min(asfloat(p.x), asfloat(p.y)), min(asfloat(p.z), asfloat(p.w))); }
uint coroq_group64_min_u(uint v) { uint4 p = coroq_group64_gather(WaveActiveMin(v)); return min(min(p.x, p.y), min(p.z, p.w)); }
float coroq_group64_sum(float v)
{
    uint4 p = coroq_group64_gather(asuint(WaveActiveSum(v)));
    return asfloat(p.x) + asfloat(p.y) + ((COROQ_GROUP64_WAVES > 2u) ? (asfloat(p.z) + asfloat(p.w)) : 0.0f);
}
bool coroq_group64_any(bool d) { uint4 p = coroq_group64_gather(WaveActiveAnyTrue(d) ? 1u : 0u); return (p.x | p.y | p.z | p.w) != 0u; }
uint coroq_group64_first(uint v)
{
    if (COROQ_THREAD_INDEX == 0u) { coroq_group64_slots[0] = v; }
    GroupMemoryBarrierWithGroupSync();
    uint r = coroq_group64_slots[0];
    GroupMemoryBarrierWithGroupSync();
    return r;
}

#endif
