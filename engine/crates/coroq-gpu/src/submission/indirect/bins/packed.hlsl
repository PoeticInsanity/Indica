cbuffer Asked : register(b0) {
    uint cases;
    uint programs;
    uint points;
    uint how;
    uint margin;
    uint most_pieces;
    uint header_at;
    uint details_at;
    uint4 known[4];
};
RWByteAddressBuffer launches : register(u0);
RWByteAddressBuffer firsts : register(u1);
RWByteAddressBuffer lists : register(u2);
RWByteAddressBuffer counts : register(u3);
RWByteAddressBuffer told : register(u4);

#define THREADS 1024u
#define ROUNDS 8u
#define ROWS (THREADS * ROUNDS)
#define PROGRAMS 512u
#define WORDS 520u
#define LEVELS 18u
#define LONG 2048u
#define RECORD 32u
#define WRITES 1u
#define WRONG_NUMBERS 1u
#define TOO_MANY_ROWS 2u
#define WRONG_CASE 4u
#define TOO_MANY_POINTS 8u
#define NO_LEVEL 16u
#define MOST_GROUPS 200000u

groupshared uint g_begun;
groupshared uint g_rows;
groupshared uint g_wrong;
groupshared uint g_useful;
groupshared uint g_opened;
groupshared uint g_placed;
groupshared uint g_before;
groupshared uint g_after;
groupshared uint g_cut;
groupshared uint g_begin[PROGRAMS];
groupshared uint g_shape[PROGRAMS];
groupshared uint g_more[PROGRAMS];
groupshared uint g_rank[PROGRAMS];
groupshared uint g_used[PROGRAMS];
groupshared uint g_taken[WORDS];
groupshared uint g_open[WORDS];
groupshared uint g_sizes[LEVELS];
groupshared uint g_piece_at[LONG];
groupshared uint g_piece_of[LONG];

uint free_in(uint word) {
    uint past = (word + 1u) * 32u;
    uint there = past <= cases ? 0xffffffffu : (past - cases >= 32u ? 0u : 0xffffffffu >> (past - cases));
    return ~g_taken[word] & there;
}

uint place_of_bit(uint bits, uint rank) {
    uint at = 0;
    [unroll]
    for (uint half = 16u; half != 0; half >>= 1) {
        uint below = countbits((bits >> at) & ((1u << half) - 1u));
        if (rank >= below) {
            rank -= below;
            at += half;
        }
    }
    return at;
}

uint case_listed(uint at) {
    return (lists.Load((at >> 1) * 4u) >> ((at & 1u) * 16u)) & 0xffffu;
}

void list_case(uint at, uint listed) {
    uint shift = (at & 1u) * 16u;
    uint was;
    lists.InterlockedAnd((at >> 1) * 4u, ~(0xffffu << shift), was);
    lists.InterlockedOr((at >> 1) * 4u, listed << shift, was);
}

[numthreads(1024, 1, 1)]
void main(uint me : SV_GroupIndex) {
    uint was;
    uint n;
    if (me < PROGRAMS) {
        g_more[me] = 0;
        g_rank[me] = 0;
        g_used[me] = 0;
    }
    if (me < WORDS) {
        g_taken[me] = 0;
    }
    if (me < LEVELS) {
        g_sizes[me] = 0;
    }
    if (me == 0) {
        g_begun = 0;
        g_rows = 0;
        g_wrong = 0;
        g_useful = 0;
        g_opened = 0;
        g_placed = 0;
        g_before = 0;
        g_after = 0;
        g_cut = 0;
    }
    GroupMemoryBarrierWithGroupSync();

    if (me < programs) {
        uint3 asked = launches.Load3(me * RECORD);
        if (asked.x != 0 && asked.y != 0) {
            if (asked.x > 0xffffu || asked.y > ROWS || asked.z != 1u) {
                InterlockedOr(g_wrong, WRONG_NUMBERS);
            } else {
                InterlockedAdd(g_rows, asked.y);
                InterlockedAdd(g_begun, 0x10000u | asked.y, was);
                bool cut = asked.x > 1u && ((known[me >> 7][(me >> 5) & 3u] >> (me & 31u)) & 1u) != 0;
                uint slot = min(was >> 16, PROGRAMS - 1u);
                g_begin[slot] = me << 16 | (was & 0xffffu);
                g_shape[slot] = asked.x | asked.y << 16 | (cut ? 0x80000000u : 0u);
            }
        }
    }
    GroupMemoryBarrierWithGroupSync();

    uint rows = g_rows;
    uint begun = g_begun >> 16;
    bool stands = g_wrong == 0;
    if (rows > ROWS) {
        stands = false;
        if (me == 0) {
            InterlockedOr(g_wrong, TOO_MANY_ROWS);
        }
    }
    uint mine = stands && me < rows ? (rows - me + THREADS - 1u) / THREADS : 0;
    uint3 kept[ROUNDS];
    for (n = 0; n < ROUNDS; n++) {
        kept[n] = 0;
    }
    uint astray = 0;
    [loop]
    for (n = 0; n < mine; n++) {
        uint row = me + n * THREADS;
        uint slot = 0;
        for (uint step = PROGRAMS / 2u; step != 0; step >>= 1) {
            uint next = slot + step;
            if (next < begun && (g_begin[next] & 0xffffu) <= row) {
                slot = next;
            }
        }
        uint begin = g_begin[slot];
        uint shape = g_shape[slot];
        uint listed = case_listed((begin >> 16) * cases + row - (begin & 0xffffu));
        if (listed < cases) {
            InterlockedOr(g_taken[listed >> 5], 1u << (listed & 31u));
            uint have = min(counts.Load(listed * 4u), (shape & 0xffffu) * points);
            uint wanted = (have + points - 1u) / points;
            InterlockedAdd(g_useful, wanted);
            InterlockedAdd(g_used[slot], wanted);
            kept[n] = uint3(slot, listed, wanted);
            if (wanted > 1u && shape >= 0x80000000u) {
                InterlockedAdd(g_sizes[firstbithigh(wanted - 1u)], (wanted - 1u) << 14 | 1u);
            }
        } else {
            astray = WRONG_CASE;
        }
    }
    if (astray != 0) {
        InterlockedOr(g_wrong, astray);
    }
    GroupMemoryBarrierWithGroupSync();

    stands = stands && g_wrong == 0;
    if (stands && g_useful > MOST_GROUPS) {
        stands = false;
        if (me == 0) {
            InterlockedOr(g_wrong, TOO_MANY_POINTS);
        }
    }
    if (stands && me < WORDS) {
        uint open = countbits(free_in(me));
        if (open != 0) {
            InterlockedAdd(g_opened, 0x10000u | open, was);
            g_open[was >> 16] = me << 16 | (was & 0xffffu);
        }
    }
    GroupMemoryBarrierWithGroupSync();

    uint room = min(g_opened & 0xffffu, most_pieces);
    uint level = LEVELS;
    uint many = 0;
    uint longer = 0;
    for (n = LEVELS; n != 0; n--) {
        uint size = g_sizes[n - 1u];
        many += size >> 14;
        longer += size & 0x3fffu;
        if ((many >> (n - 1u)) <= room && longer <= LONG && level == n) {
            level = n - 1u;
        }
    }
    if (stands && level == LEVELS) {
        stands = false;
        if (me == 0) {
            InterlockedOr(g_wrong, NO_LEVEL);
        }
    }
    [loop]
    for (n = 0; n < mine; n++) {
        if (stands && kept[n].z > 1u && g_shape[kept[n].x] >= 0x80000000u) {
            uint more = (kept[n].z - 1u) >> level;
            if (more != 0) {
                InterlockedAdd(g_more[kept[n].x], more);
            }
        }
    }
    GroupMemoryBarrierWithGroupSync();

    if (me < begun && me < PROGRAMS && rows <= ROWS) {
        uint shape = g_shape[me];
        uint across = shape & 0xffffu;
        uint down = (shape >> 16) & 0x7fffu;
        uint before = across * down;
        uint least = min(across, 1u << level);
        uint deeper = down + g_more[me];
        bool cut = stands && shape >= 0x80000000u && deeper + 1u < cases && deeper <= 0xffffu && least * deeper + margin < before;
        uint after = cut ? least * deeper : before;
        uint program = g_begin[me] >> 16;
        InterlockedAdd(g_before, before);
        InterlockedAdd(g_after, after);
        if (cut) {
            InterlockedAdd(g_cut, 1u);
            if ((how & WRITES) != 0) {
                launches.Store2(program * RECORD, uint2(least, deeper));
            }
        } else {
            g_shape[me] = shape & 0x7fffffffu;
        }
        if (details_at != 0) {
            told.Store4(details_at + program * 16u, uint4(before, after, g_used[me], cut ? deeper : 0u));
        }
    }
    GroupMemoryBarrierWithGroupSync();

    [loop]
    for (n = 0; n < mine; n++) {
        uint slot = kept[n].x;
        uint shape = g_shape[slot];
        uint more = stands && kept[n].z > 1u && shape >= 0x80000000u ? (kept[n].z - 1u) >> level : 0;
        if (more != 0) {
            uint rank;
            InterlockedAdd(g_rank[slot], more, rank);
            InterlockedAdd(g_placed, 0x10000u | more, was);
            uint at = min(was >> 16, LONG - 1u);
            g_piece_at[at] = (was & 0xffffu) | (((shape >> 16) & 0x7fffu) + rank) << 16;
            g_piece_of[at] = slot | kept[n].y << 16;
        }
    }
    GroupMemoryBarrierWithGroupSync();

    uint placed = g_placed;
    uint all = (how & WRITES) != 0 ? placed & 0xffffu : 0;
    [loop]
    for (n = me; n < all; n += THREADS) {
        uint piece = 0;
        for (uint step = LONG / 2u; step != 0; step >>= 1) {
            uint next = piece + step;
            if (next < (placed >> 16) && (g_piece_at[next] & 0xffffu) <= n) {
                piece = next;
            }
        }
        uint open = 0;
        for (uint stride = PROGRAMS; stride != 0; stride >>= 1) {
            uint next = open + stride;
            if (next < (g_opened >> 16) && (g_open[next] & 0xffffu) <= n) {
                open = next;
            }
        }
        uint word = g_open[open] >> 16;
        uint fresh = word * 32u + place_of_bit(free_in(word), n - (g_open[open] & 0xffffu));
        uint at = g_piece_at[piece];
        uint slot = g_piece_of[piece] & 0xffffu;
        uint of = g_piece_of[piece] >> 16;
        uint turn = n - (at & 0xffffu);
        uint skipped = ((turn + 1u) << level) * points;
        uint have = min(counts.Load(of * 4u), (g_shape[slot] & 0xffffu) * points);
        firsts.Store(fresh * 4u, firsts.Load(of * 4u) + skipped);
        counts.Store(fresh * 4u, min(points << level, have - skipped));
        list_case((g_begin[slot] >> 16) * cases + (at >> 16) + turn, fresh);
    }
    if (me == 0) {
        told.Store4(header_at, uint4(1u, g_wrong, g_before, g_after));
        told.Store4(header_at + 16u, uint4(g_useful, rows, begun, g_cut));
        told.Store4(header_at + 32u, uint4(placed & 0xffffu, placed >> 16, level, g_opened & 0xffffu));
    }
}
