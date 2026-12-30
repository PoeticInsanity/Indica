// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define BINS 256
#define BLOCK 16

groupshared uint bins[BINS];
groupshared uint blocks[BINS / BLOCK];

void SumBlock(uint block)
{
    if (block >= BINS / BLOCK)
        return;
    uint sum = 0;
    for (uint i = block * BLOCK; i < block * BLOCK + BLOCK; i += 4)
        sum += bins[i] + bins[i + 1] + bins[i + 2] + bins[i + 3];
    blocks[block] = sum;
}

uint BeforeBin(uint bin)
{
    uint sum = 0;
    for (uint first = 0; first < BLOCK; first += 4)
    {
        [unroll] for (uint i = first; i < first + 4; ++i)
        {
            sum += select(i < bin / BLOCK, blocks[i], 0);
            sum += select(i < bin % BLOCK, bins[bin / BLOCK * BLOCK + i], 0);
        }
    }
    return sum;
}
