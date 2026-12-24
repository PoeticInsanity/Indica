// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.Win32.SafeHandles;

namespace Coroq {
internal static class CliConsent {
    internal const string Unseen = "unseen", UnseenMessage = "the Windows session is locked or has no screen: no one can answer";
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern SafeFileHandle CreateFileW(string name,uint access,uint share,IntPtr security,uint creation,uint flags,IntPtr template);
    [DllImport("kernel32.dll",CharSet = CharSet.Unicode,SetLastError = true)]
    static extern bool ReadConsoleW(SafeFileHandle console,[Out] char[] text,int most,out int read,IntPtr control);
    [DllImport("kernel32.dll")] static extern bool FlushConsoleInputBuffer(SafeFileHandle console);
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window,uint which);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);

    static bool OnScreen() {
        if (Product.TestHeadless) return true;
        IntPtr console = GetConsoleWindow();
        return console != IntPtr.Zero && IsWindowVisible(GetAncestor(console,3));
    }
    static SafeFileHandle Keyboard() {
        if (Cli.ErrorRedirected() || !OnScreen()) return null;
        var keys = CreateFileW("CONIN$",0xC0000000,3,IntPtr.Zero,3,0,IntPtr.Zero);
        if (!keys.IsInvalid) return keys;
        keys.Dispose();
        return null;
    }
    internal static string Ask(AgentPolicy.Ask ask,int seconds) {
        using (var keys = Keyboard()) if (keys != null) return InTerminal(ask,seconds,keys);
        if (!Environment.UserInteractive || AgentPolicy.SessionLocked()) return Unseen;
        Say("Indica asks on this PC's screen: without an answer in " + seconds + " s, this is refused." + Environment.NewLine);
        return AgentBanner.AskConsent(ask,seconds);
    }
    static string InTerminal(AgentPolicy.Ask ask,int seconds,SafeFileHandle keys) {
        var words = AgentBanner.Words(ask.Language);
        string said = null;
        FlushConsoleInputBuffer(keys);
        Say(String.Join(Environment.NewLine,AgentBanner.Lines(words,ask)) + Environment.NewLine + words.T("agentConsentTerminal") + " [y/N] ");
        var reader = new Thread(() => {
            var text = new char[256];
            int read;
            if (ReadConsoleW(keys,text,text.Length,out read,IntPtr.Zero)) said = new string(text,0,read);
        }) { IsBackground = true };
        reader.Start();
        if (!reader.Join(TimeSpan.FromSeconds(seconds))) { Say(Environment.NewLine); return "timeout"; }
        return Granted(said) ? "granted" : "refused";
    }
    internal static bool Granted(string said) {
        string word = (said ?? "").Trim().ToLowerInvariant();
        return word == "y" || word == "yes";
    }
    static void Say(string text) {
        try { Console.Error.Write(text); Console.Error.Flush(); } catch (IOException) {} catch (ObjectDisposedException) {}
    }
}
}
