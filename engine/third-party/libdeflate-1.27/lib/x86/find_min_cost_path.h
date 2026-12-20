/*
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

#ifndef LIB_X86_FIND_MIN_COST_PATH_H
#define LIB_X86_FIND_MIN_COST_PATH_H

#include "cpu_features.h"

#if defined(__GNUC__) || defined(__clang__) || defined(_MSC_VER)

#define ATTRIBUTES	_target_attribute("avx2")

static forceinline ATTRIBUTES u32
deflate_min_packed_cost_avx2(const u32 *length_costs, const u32 *cost_to_end,
			     const size_t start_len, const size_t max_len)
{
	size_t len = start_len;
	static const u32 _aligned_attribute(64) tail_masks[15] = {
		0, 0, 0, 0, 0, 0, 0, 0, ~0U, ~0U, ~0U, ~0U, ~0U, ~0U, ~0U,
	};
	__m256i v_best, v_cost;
	__m128i best128;

	STATIC_ASSERT(COST_SIMD_PADDING >= 7);

	v_best = _mm256_add_epi32(
		_mm256_loadu_si256((const __m256i *)&length_costs[len]),
		_mm256_loadu_si256((const __m256i *)&cost_to_end[len]));
	if (likely(len + 7 >= max_len)) {
		v_best = _mm256_or_si256(
			v_best,
			_mm256_loadu_si256((const __m256i *)&tail_masks[len + 7 - max_len]));
	} else {
		len += 8;
		while (len + 7 < max_len) {
			v_cost = _mm256_add_epi32(
				_mm256_loadu_si256((const __m256i *)&length_costs[len]),
				_mm256_loadu_si256((const __m256i *)&cost_to_end[len]));
			v_best = _mm256_min_epu32(v_cost, v_best);
			len += 8;
		}
		len = max_len - 7;
		v_cost = _mm256_add_epi32(
			_mm256_loadu_si256((const __m256i *)&length_costs[len]),
			_mm256_loadu_si256((const __m256i *)&cost_to_end[len]));
		v_best = _mm256_min_epu32(v_cost, v_best);
	}
	best128 = _mm_min_epu32(_mm256_castsi256_si128(v_best),
				_mm256_extracti128_si256(v_best, 1));
	best128 = _mm_min_epu32(best128, _mm_shuffle_epi32(best128, 0x31));
	best128 = _mm_min_epu32(best128, _mm_shuffle_epi32(best128, 0x02));
	return _mm_cvtsi128_si32(best128);
}
#define deflate_min_packed_cost_simd	deflate_min_packed_cost_avx2
#define have_min_packed_cost_simd()	HAVE_AVX2(get_x86_cpu_features())

#endif

#endif
