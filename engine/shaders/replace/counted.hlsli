// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef COROQ_COUNTED_HLSLI
#define COROQ_COUNTED_HLSLI

static const uint MOST_ROUNDS = 4096u;
static const uint NO_COUNT_OF_THE_TITLE = 1048576u;

uint counted(uint count, uint each_round)
{
#ifdef COROQ_CUT_LOOP_ENDS
    return count;
#else
    return select(count > NO_COUNT_OF_THE_TITLE * each_round, 0u, min(count, MOST_ROUNDS * each_round));
#endif
}

uint counted_last(uint first, uint last, uint each_round)
{
#ifdef COROQ_CUT_LOOP_ENDS
    return last;
#else
    return select(last < first, last, first + counted(last - first, each_round));
#endif
}

#endif
