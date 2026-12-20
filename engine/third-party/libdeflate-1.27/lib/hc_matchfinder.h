/*
 * Copyright 2016 Eric Biggers
 *
 * Permission is hereby granted, free of charge, to any person
 * obtaining a copy of this software and associated documentation
 * files (the "Software"), to deal in the Software without
 * restriction, including without limitation the rights to use,
 * copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following
 * conditions:
 *
 * The above copyright notice and this permission notice shall be
 * included in all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
 * EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES
 * OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
 * NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
 * HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
 * WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
 * OTHER DEALINGS IN THE SOFTWARE.
 */

#ifndef LIB_HC_MATCHFINDER_H
#define LIB_HC_MATCHFINDER_H

#include "matchfinder_common.h"

#define HC_MATCHFINDER_HASH3_ORDER	15
#define HC_MATCHFINDER_HASH4_ORDER	16

#define HC_MATCHFINDER_TOTAL_HASH_SIZE			\
	(((1UL << HC_MATCHFINDER_HASH3_ORDER) +		\
	  (1UL << HC_MATCHFINDER_HASH4_ORDER)) * sizeof(mf_pos_t))

#if defined(__GNUC__) || __has_attribute(may_alias)
typedef machine_word_t __attribute__((may_alias)) hc_link_t;
#else
typedef machine_word_t hc_link_t;
#endif

#define HC_MATCHFINDER_HOPS_PER_WORD	\
	((int)(sizeof(hc_link_t) / sizeof(mf_pos_t)))

struct MATCHFINDER_ALIGNED hc_matchfinder  {
	mf_pos_t hash3_tab[1UL << HC_MATCHFINDER_HASH3_ORDER];

	mf_pos_t hash4_tab[1UL << HC_MATCHFINDER_HASH4_ORDER];

	union {
		mf_pos_t single_hop[MATCHFINDER_WINDOW_SIZE];
		hc_link_t multi_hop[MATCHFINDER_WINDOW_SIZE];
	} next_tab;
};

static forceinline size_t
hc_matchfinder_size(bool multi_hop)
{
	return offsetof(struct hc_matchfinder, next_tab) +
	       MATCHFINDER_WINDOW_SIZE *
	       (multi_hop ? sizeof(hc_link_t) : sizeof(mf_pos_t));
}

static forceinline hc_link_t
hc_matchfinder_get_link(const struct hc_matchfinder *mf, mf_pos_t node)
{
	return mf->next_tab.multi_hop[node & (MATCHFINDER_WINDOW_SIZE - 1)];
}

static forceinline mf_pos_t
hc_last_hop(hc_link_t link)
{
	return (mf_pos_t)(link >> (16 * (HC_MATCHFINDER_HOPS_PER_WORD - 1)));
}

static forceinline hc_link_t
hc_matchfinder_prepend(struct hc_matchfinder *mf, u32 cur_pos,
		       mf_pos_t old_first, bool multi_hop)
{
	hc_link_t old_first_link;

	if (!multi_hop) {
		mf->next_tab.single_hop[cur_pos] = old_first;
		return 0;
	}
	old_first_link = hc_matchfinder_get_link(mf, old_first);
	mf->next_tab.multi_hop[cur_pos] =
		(old_first_link << 16) | (u16)old_first;
	return old_first_link;
}

static forceinline void
hc_matchfinder_init(struct hc_matchfinder *mf, bool multi_hop)
{
	STATIC_ASSERT(HC_MATCHFINDER_TOTAL_HASH_SIZE %
		      MATCHFINDER_SIZE_ALIGNMENT == 0);

	matchfinder_init((mf_pos_t *)mf, HC_MATCHFINDER_TOTAL_HASH_SIZE);

	if (multi_hop)
		mf->next_tab.multi_hop[0] = (hc_link_t)0x0001000100010001 *
					    (u16)MATCHFINDER_INITVAL;
}

static forceinline void
hc_matchfinder_slide_window(struct hc_matchfinder *mf, bool multi_hop)
{
	STATIC_ASSERT(sizeof(mf->next_tab.single_hop) %
		      MATCHFINDER_SIZE_ALIGNMENT == 0);
	STATIC_ASSERT(sizeof(*mf) % MATCHFINDER_SIZE_ALIGNMENT == 0);

	matchfinder_rebase((mf_pos_t *)mf, hc_matchfinder_size(multi_hop));
}

static forceinline u32
hc_matchfinder_longest_match(struct hc_matchfinder * const mf,
			     const u8 ** const in_base_p,
			     const u8 * const in_next,
			     u32 best_len,
			     const u32 max_len,
			     const u32 nice_len,
			     const u32 max_search_depth,
			     u32 * const next_hashes,
			     u32 * const offset_ret,
			     const bool multi_hop)
{
	u32 depth_remaining = max_search_depth;
	const u8 *best_matchptr = in_next;
	mf_pos_t cur_node3, cur_node4;
	hc_link_t cur_link = 0;
	hc_link_t next_link = 0;
	unsigned link_remaining = 0;
	u32 hash3, hash4;
	u32 next_hashseq;
	u32 seq4;
	const u8 *matchptr;
	u32 len;
	u32 cur_pos = in_next - *in_base_p;
	const u8 *in_base;
	mf_pos_t cutoff;

	if (unlikely(cur_pos == MATCHFINDER_WINDOW_SIZE)) {
		hc_matchfinder_slide_window(mf, multi_hop);
		*in_base_p += MATCHFINDER_WINDOW_SIZE;
		cur_pos = 0;
	}

	in_base = *in_base_p;
	cutoff = cur_pos - MATCHFINDER_WINDOW_SIZE;

	if (unlikely(max_len < 5))
		goto out;

	hash3 = next_hashes[0];
	hash4 = next_hashes[1];

	cur_node3 = mf->hash3_tab[hash3];
	cur_node4 = mf->hash4_tab[hash4];

	mf->hash3_tab[hash3] = cur_pos;

	mf->hash4_tab[hash4] = cur_pos;
	cur_link = hc_matchfinder_prepend(mf, cur_pos, cur_node4, multi_hop);

	next_hashseq = get_unaligned_le32(in_next + 1);
	next_hashes[0] = lz_hash(next_hashseq & 0xFFFFFF, HC_MATCHFINDER_HASH3_ORDER);
	next_hashes[1] = lz_hash(next_hashseq, HC_MATCHFINDER_HASH4_ORDER);
	prefetchw(&mf->hash3_tab[next_hashes[0]]);
	prefetchw(&mf->hash4_tab[next_hashes[1]]);

#define HC_BEGIN_WALK()							\
	do {								\
		if (multi_hop) {					\
			link_remaining = HC_MATCHFINDER_HOPS_PER_WORD;	\
			next_link = hc_matchfinder_get_link(mf,		\
						hc_last_hop(cur_link));	\
		}							\
	} while (0)

#define HC_ADVANCE()							\
	do {								\
		if (!multi_hop) {					\
			cur_node4 = mf->next_tab.single_hop[cur_node4 &	\
					(MATCHFINDER_WINDOW_SIZE - 1)];	\
		} else {						\
			cur_node4 = (mf_pos_t)cur_link;			\
			if (--link_remaining != 0) {			\
				cur_link >>= 16;			\
			} else {					\
				\
				cur_link = next_link;			\
				link_remaining =			\
					HC_MATCHFINDER_HOPS_PER_WORD;	\
				next_link = hc_matchfinder_get_link(mf,	\
						hc_last_hop(cur_link));	\
			}						\
		}							\
	} while (0)

	if (best_len < 4) {
		if (cur_node3 <= cutoff)
			goto out;

		seq4 = load_u32_unaligned(in_next);

		if (best_len < 3) {
			matchptr = &in_base[cur_node3];
			if (load_u24_unaligned(matchptr) == loaded_u32_to_u24(seq4)) {
				best_len = 3;
				best_matchptr = matchptr;
			}
		}

		if (cur_node4 <= cutoff)
			goto out;

		HC_BEGIN_WALK();
		for (;;) {
			matchptr = &in_base[cur_node4];

			if (load_u32_unaligned(matchptr) == seq4)
				break;

			HC_ADVANCE();
			if (cur_node4 <= cutoff || !--depth_remaining)
				goto out;
		}

		best_matchptr = matchptr;
		best_len = lz_extend(in_next, best_matchptr, 4, max_len);
		if (best_len >= nice_len)
			goto out;
		HC_ADVANCE();
		if (cur_node4 <= cutoff || !--depth_remaining)
			goto out;
	} else {
		if (cur_node4 <= cutoff || best_len >= nice_len)
			goto out;
		HC_BEGIN_WALK();
	}

	for (;;) {
		for (;;) {
			matchptr = &in_base[cur_node4];

		#if UNALIGNED_ACCESS_IS_FAST
			if ((load_u32_unaligned(matchptr + best_len - 3) ==
			     load_u32_unaligned(in_next + best_len - 3)) &&
			    (load_u32_unaligned(matchptr) ==
			     load_u32_unaligned(in_next)))
		#else
			if (matchptr[best_len] == in_next[best_len])
		#endif
				break;

			HC_ADVANCE();
			if (cur_node4 <= cutoff || !--depth_remaining)
				goto out;
		}

	#if UNALIGNED_ACCESS_IS_FAST
		len = 4;
	#else
		len = 0;
	#endif
		len = lz_extend(in_next, matchptr, len, max_len);
		if (len > best_len) {
			best_len = len;
			best_matchptr = matchptr;
			if (best_len >= nice_len)
				goto out;
		}

		HC_ADVANCE();
		if (cur_node4 <= cutoff || !--depth_remaining)
			goto out;
	}
#undef HC_BEGIN_WALK
#undef HC_ADVANCE
out:
	*offset_ret = in_next - best_matchptr;
	return best_len;
}

static forceinline void
hc_matchfinder_skip_bytes(struct hc_matchfinder * const mf,
			  const u8 ** const in_base_p,
			  const u8 *in_next,
			  const u8 * const in_end,
			  const u32 count,
			  u32 * const next_hashes,
			  const bool multi_hop)
{
	u32 cur_pos;
	u32 hash3, hash4;
	u32 next_hashseq;
	u32 remaining = count;

	if (unlikely(count + 5 > in_end - in_next))
		return;

	cur_pos = in_next - *in_base_p;
	hash3 = next_hashes[0];
	hash4 = next_hashes[1];
	do {
		if (unlikely(cur_pos == MATCHFINDER_WINDOW_SIZE)) {
			hc_matchfinder_slide_window(mf, multi_hop);
			*in_base_p += MATCHFINDER_WINDOW_SIZE;
			cur_pos = 0;
		}
		mf->hash3_tab[hash3] = cur_pos;
		hc_matchfinder_prepend(mf, cur_pos, mf->hash4_tab[hash4],
				       multi_hop);
		mf->hash4_tab[hash4] = cur_pos;

		next_hashseq = get_unaligned_le32(++in_next);
		hash3 = lz_hash(next_hashseq & 0xFFFFFF, HC_MATCHFINDER_HASH3_ORDER);
		hash4 = lz_hash(next_hashseq, HC_MATCHFINDER_HASH4_ORDER);
		cur_pos++;
	} while (--remaining);

	prefetchw(&mf->hash3_tab[hash3]);
	prefetchw(&mf->hash4_tab[hash4]);
	next_hashes[0] = hash3;
	next_hashes[1] = hash4;
}

#endif
