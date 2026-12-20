/*
 * Copyright 2016 Eric Biggers
 * Copyright 2026 Google LLC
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

static ATTRIBUTES u32
FUNCNAME(struct libdeflate_compressor *c, const u32 block_length,
	 const struct lz_match *cache_ptr)
{
	u32 best_cost_to_end = 0;
	u32 base_cost = 0;
	u32 length_costs[DEFLATE_MAX_MATCH_LEN + 1 + COST_SIMD_PADDING];
	size_t i;

	NO_UNROLL_LOOP
	for (i = DEFLATE_MIN_MATCH_LEN; i <= DEFLATE_MAX_MATCH_LEN; i++)
		length_costs[i] = (u32)((c->p.n.costs.length[i] <<
					 PACKED_COST_SHIFT) | i);

	for (; i < ARRAY_LEN(length_costs); i++)
		length_costs[i] = 0;

	i = block_length;
	do {
		unsigned num_matches;
		u32 literal;
		u32 best_item;

		cache_ptr--;

		num_matches = cache_ptr->length;
		literal = cache_ptr->offset;
		ASSERT(literal < DEFLATE_NUM_LITERALS);

		best_cost_to_end += c->p.n.costs.literal[literal];
		best_item = literal;

		i--;

		if (num_matches) {
			const struct lz_match *match = cache_ptr - num_matches;
			size_t len = DEFLATE_MIN_MATCH_LEN;

			do {
				size_t match_len = match->length;
				u32 offset = match->offset;
				u8 offset_slot;
				u32 packed_best;
				u32 match_cost;

				ASSERT(offset >= 1 &&
				       offset <= DEFLATE_MAX_MATCH_OFFSET);
				ASSERT(len >= DEFLATE_MIN_MATCH_LEN &&
				       len <= match_len &&
				       match_len <= DEFLATE_MAX_MATCH_LEN &&
				       i + match_len + COST_SIMD_PADDING <
					       ARRAY_LEN(c->p.n.cost_to_end));
				offset_slot = c->p.n.offset_slot_full[offset];
				packed_best = deflate_min_packed_cost(
						length_costs,
						&c->p.n.cost_to_end[i],
						len, match_len);
				match_cost = c->p.n.costs.offset_slot[offset_slot] +
					     (packed_best >> PACKED_COST_SHIFT);
				if (match_cost < best_cost_to_end) {
					best_cost_to_end = match_cost;

					STATIC_ASSERT(OPTIMUM_LEN_SHIFT >=
						      (32 - PACKED_COST_SHIFT));
					best_item = (packed_best <<
						     OPTIMUM_LEN_SHIFT) | offset;
				}
				len = match_len + 1;
			} while (++match != cache_ptr);
			cache_ptr -= num_matches;
		}
		c->p.n.cost_to_end[i] =
			(best_cost_to_end + base_cost) << PACKED_COST_SHIFT;
		c->p.n.optimum_items[i] = best_item;

		if (unlikely(best_cost_to_end >= REBASE_THRESHOLD)) {
			u32 delta = best_cost_to_end - REBASE_MARGIN;
			size_t len;

			best_cost_to_end = REBASE_MARGIN;
			base_cost += delta;
			delta <<= PACKED_COST_SHIFT;
			NO_UNROLL_LOOP
			for (len = DEFLATE_MIN_MATCH_LEN;
			     len <= DEFLATE_MAX_MATCH_LEN; len++)
				length_costs[len] -= delta;
		}
	} while (i != 0);

	return best_cost_to_end + base_cost;
}

#undef FUNCNAME
#undef ATTRIBUTES
#undef deflate_min_packed_cost
