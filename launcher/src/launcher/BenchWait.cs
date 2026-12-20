// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal static class BenchWait {
    internal const string Variable = "COROQ_BENCH_WAIT_NOTICE";
    internal static bool Enabled { get { return Product.Enabled(Variable); } }
    internal static bool Needed(GameEntry g,bool preparing) {
        return Enabled && (preparing || Shell.PrepIncomplete(g));
    }
}
}
