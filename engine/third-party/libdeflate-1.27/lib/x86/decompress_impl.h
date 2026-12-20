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

#ifndef LIB_X86_DECOMPRESS_IMPL_H
#define LIB_X86_DECOMPRESS_IMPL_H

#include "cpu_features.h"

#if defined(__GNUC__) || defined(__clang__) || MSVC_PREREQ(1930)
#  define deflate_decompress_bmi2	deflate_decompress_bmi2
#  define SUFFIX			_bmi2
#  define ATTRIBUTES			_target_attribute("bmi2,bmi,lzcnt,ssse3")
#  define EXTRACT_VARBITS(word, count)  _bzhi_u32((u32)(word), (count))
#  define EXTRACT_VARBITS8(word, count) _bzhi_u32((u32)(word), (count))

static forceinline ATTRIBUTES void
copy_match_ssse3(u8 *dst, const u8 *src, u32 offset, const u8 *out_next)
{
	STATIC_ASSERT(FASTLOOP_MAX_MATCH_OVERRUN >= 47);

	if (likely(offset >= 16)) {
		_mm_storeu_si128((__m128i *)(dst + 0),
				 _mm_loadu_si128((const __m128i *)(src + 0)));
		_mm_storeu_si128((__m128i *)(dst + 16),
				 _mm_loadu_si128((const __m128i *)(src + 16)));
		_mm_storeu_si128((__m128i *)(dst + 32),
				 _mm_loadu_si128((const __m128i *)(src + 32)));
		dst += 48;
		src += 48;
		if (unlikely(dst < out_next)) {
			NO_VECTORIZE_LOOP
			do {
				_mm_storeu_si128((__m128i *)(dst + 0),
						 _mm_loadu_si128((const __m128i *)(src + 0)));
				_mm_storeu_si128((__m128i *)(dst + 16),
						 _mm_loadu_si128((const __m128i *)(src + 16)));
				dst += 32;
				src += 32;
			} while (dst < out_next);
		}
	} else {
		static const u8 _aligned_attribute(16) repeat_table[16][16] = {
			{ 0, 16, 16, 15, 16, 15, 12, 14, 16, 9, 10, 11, 12, 13, 14, 15 },
			{ 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 },
			{ 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1 },
			{ 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0 },
			{ 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3 },
			{ 0, 1, 2, 3, 4, 0, 1, 2, 3, 4, 0, 1, 2, 3, 4, 0 },
			{ 0, 1, 2, 3, 4, 5, 0, 1, 2, 3, 4, 5, 0, 1, 2, 3 },
			{ 0, 1, 2, 3, 4, 5, 6, 0, 1, 2, 3, 4, 5, 6, 0, 1 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 0, 1, 2, 3, 4, 5, 6, 7 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 0, 1, 2, 3, 4, 5, 6 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 2, 3, 4, 5 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 1, 2, 3, 4 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2, 3 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 0, 1, 2 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 0, 1 },
			{ 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0 },
		};
		__m128i mask;
		__m128i v;
		size_t step;

		ASSERT(offset >= 1 && offset <= 15);
#if __has_feature(memory_sanitizer)
		_mm_storeu_si128((__m128i *)dst, _mm_setzero_si128());
#endif
		mask = _mm_load_si128((const __m128i *)repeat_table[offset]);
		v = _mm_shuffle_epi8(_mm_loadu_si128((const __m128i *)src),
				     mask);
		step = repeat_table[0][offset];

		_mm_storeu_si128((__m128i *)dst, v);
		dst += step;
		_mm_storeu_si128((__m128i *)dst, v);
		dst += step;
		if (unlikely(dst < out_next)) {
			NO_VECTORIZE_LOOP
			do {
				_mm_storeu_si128((__m128i *)dst, v);
				dst += step;
			} while (dst < out_next);
		}
	}
}
#  define COPY_MATCH	copy_match_ssse3
#  include "../decompress_template.h"
#endif

#if defined(deflate_decompress_bmi2) && HAVE_BMI2_NATIVE
#define DEFAULT_IMPL	deflate_decompress_bmi2
#else
static inline decompress_func_t
arch_select_decompress_func(void)
{
#ifdef deflate_decompress_bmi2
	if (HAVE_BMI2(get_x86_cpu_features()))
		return deflate_decompress_bmi2;
#endif
	return NULL;
}
#define arch_select_decompress_func	arch_select_decompress_func
#endif

#endif
