// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define RT_COUNTS_AT 34000u

#ifdef KELVAROQ_RT_COUNTS
RWByteAddressBuffer rt_counts : register(u252, space1);

void rt_count(uint i, bool lanes)
{
    uint n = WaveActiveCountBits(lanes);
    if (WaveIsFirstLane() && n != 0u)
    {
        uint was;
        rt_counts.InterlockedAdd(RT_COUNTS_AT + 4u * i, n, was);
    }
}

#define RT_COUNT(i, lanes) rt_count((i), (lanes))
#else
#define RT_COUNT(i, lanes)
#endif
