// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.InteropServices;

namespace Coroq {
// Windows groups a running window and its taskbar button by AppUserModelID. Without an
// explicit ID, the shell associated coroq-desktop.exe with the only shortcut targeting it,
// the GTA VI game shortcut, and showed the game icon and title. An explicit launcher ID
// keeps the launcher window, tray and taskbar button on the Indica leaf identity while
// game shortcuts and the engine window keep the GTA VI icon.
internal static class LauncherIdentity {
    internal const string AppId = "PoeticInsanity.Indica.Launcher";
    internal static Func<string,int> Setter;

    [DllImport("shell32.dll",CharSet = CharSet.Unicode,PreserveSig = true)]
    static extern int SetCurrentProcessExplicitAppUserModelID(string appId);
    [DllImport("shell32.dll",CharSet = CharSet.Unicode,PreserveSig = true)]
    static extern int GetCurrentProcessExplicitAppUserModelID(out IntPtr appId);

    internal static bool IsRealRun(string[] args) {
        if (args == null || args.Length == 0) return true;
        switch (args[0]) {
            case "--ui-demo":
            case "--self-test":
            case "--stand-in-engine":
            case "--rebar-probe":
            case "--preload-demo":
                return false;
            default:
                return true;
        }
    }

    internal static void Start(string[] args) {
        if (!IsRealRun(args)) return;
        Apply();
    }

    internal static int Apply() {
        var setter = Setter;
        if (setter != null) return setter(AppId);
        try { return SetCurrentProcessExplicitAppUserModelID(AppId); }
        catch (DllNotFoundException) { return unchecked((int)0x8007007E); }
        catch (EntryPointNotFoundException) { return unchecked((int)0x8007007F); }
    }

    internal static string ExplicitId() {
        IntPtr pointer;
        int result = GetCurrentProcessExplicitAppUserModelID(out pointer);
        if (result != 0 || pointer == IntPtr.Zero) return null;
        try { return Marshal.PtrToStringUni(pointer); }
        finally { Marshal.FreeCoTaskMem(pointer); }
    }
}
}
