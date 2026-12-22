// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
namespace Coroq {
internal static class BenchPrepDetail {
    internal const string Variable = "COROQ_BENCH_PREP_DETAIL";
    internal static bool Enabled { get { return Product.Enabled(Variable); } }
}
}
