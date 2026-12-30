// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

static const uint CLOCK = 0u;
static const uint WATER_SEEN = 4u;
static const uint WATER_BIAS = 8u;
static const uint WATER_TRACED = 12u;
static const uint GLASS_SEEN = 16u;
static const uint TRACE_SEEN = 32u;
static const uint TRACE_JITTER = 36u;
static const uint TRACE_RIGHT = 48u;
static const uint TRACE_UP = 64u;
static const uint TRACE_BACK = 80u;
static const uint TRACE_BIAS = 96u;
static const uint TRACE_GRID = 100u;
static const uint COUNTS = 112u;
static const uint BLACK = 112u;
static const uint WITHOUT_WORD = 116u;
static const uint RESOLVED = 120u;
static const uint STALE = 124u;
static const uint AVERAGED = 128u;
static const uint AVERAGED_AGAIN = 132u;
static const uint COUNTS_END = 136u;
static const uint TOLD_JITTER = 136u;

RWByteAddressBuffer notes : register(u5);

uint this_time()
{
    return notes.Load(CLOCK) + 1u;
}
