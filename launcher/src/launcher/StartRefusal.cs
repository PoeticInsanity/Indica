// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System.ComponentModel;
using System.Linq;

namespace Coroq {
internal static class StartRefusal {
    static readonly int[] AppControl = { 4551, 4556, 4557, 4558, 4559 }, Virus = { 225, 226 };
    const int Elevation = 740;

    internal static Problem Of(string program,Win32Exception e,string otherwise = "engineStartFailed") {
        int code = e.NativeErrorCode;
        string key = AppControl.Contains(code) ? "startUnsigned" : Virus.Contains(code) ? "startThreat" : code == Elevation ? "startElevated" : otherwise;
        return new Problem(key,Product.Shown(program),e.Message);
    }
    internal static void Of(JournalSession session,string engine) {
        if (session.Refused != 0) throw Of(engine,new Win32Exception(session.Refused));
    }
}
}
