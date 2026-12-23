// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

namespace Coroq {
internal static class ProgramIcons {
    const int AssociationsChanged = 0x08000000;
    internal static Action<string> Recorder;

    internal static void DrawAgain(string folder) {
        if (Recorder == null && Product.TestHeadless) return;
        string[] programs;
        try { programs = Directory.GetFiles(folder,"*.exe"); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return; }
        if (Recorder != null) { foreach (string program in programs) Recorder(Path.GetFileName(program)); return; }
        var thread = new Thread(() => Tell(programs)) { IsBackground = true, Name = "program icons" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }
    internal static void Tell(IEnumerable<string> programs) {
        try {
            foreach (string program in programs) {
                int image = Shell_GetCachedImageIndexW(program,0,0);
                if (image >= 0) SHUpdateImageW(program,0,0,image);
            }
            SHChangeNotify(AssociationsChanged,0,IntPtr.Zero,IntPtr.Zero);
        } catch (EntryPointNotFoundException) { }
    }
    [DllImport("shell32.dll")] static extern void SHChangeNotify(int change,uint flags,IntPtr item,IntPtr other);
    [DllImport("shell32.dll",CharSet = CharSet.Unicode)] static extern int Shell_GetCachedImageIndexW(string path,int index,uint flags);
    [DllImport("shell32.dll",CharSet = CharSet.Unicode)] static extern void SHUpdateImageW(string path,int index,uint flags,int image);
}
}
