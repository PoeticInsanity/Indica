// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepMemoryChecks(string root,string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepMemory: " + what); };
        UiContext();
        const long G = 1L << 30, M = 1L << 20;
        need(MemoryHeadroom.Of(8 * G,12 * G) == Headroom.Fine && MemoryHeadroom.Of(null,null) == Headroom.Fine,"plenty, or nothing known: no notice");
        need(MemoryHeadroom.Of(2560 * M,4 * G) == Headroom.Fine,"exactly at the low marks: no notice");
        need(MemoryHeadroom.Of(2559 * M,12 * G) == Headroom.Low && MemoryHeadroom.Of(8 * G,4 * G - 1) == Headroom.Low,"under 2.5 GiB of RAM or 4 GiB of commit: low");
        need(MemoryHeadroom.Of(G - 1,12 * G) == Headroom.Critical && MemoryHeadroom.Of(8 * G,2 * G - 1) == Headroom.Critical,"under 1 GiB of RAM or 2 GiB of commit: critical");
        need(MemoryHeadroom.Of(2 * G,null) == Headroom.Low && MemoryHeadroom.Of(null,G) == Headroom.Critical,"one figure known is enough");
        need(CommitAdvice.Chosen(new[]{@"C:\pagefile.sys 4096 4096"}) && CommitAdvice.Chosen(new[]{@"C:\pagefile.sys 1024 4096"}) && CommitAdvice.Chosen(new string[0])
            && !CommitAdvice.Chosen(new[]{@"?:\pagefile.sys"}) && !CommitAdvice.Chosen(new[]{@"C:\pagefile.sys 0 0"}) && !CommitAdvice.Chosen(null),
            "a size chosen by the player, or no paging file, told apart from a managed one");
        foreach (string language in Locale.Codes) {
            var shell = new Shell(home,new Preferences { onboarded = true, language = language },true);
            foreach (var key in new[]{"lowMemoryTitle","lowMemoryValue","lowMemoryRam","lowMemoryCommit","lowMemoryAdvice","lowMemoryCritical","commitShortAdvice"})
                need(shell.T(key,"1","2") != key && shell.T(key,"1","2").Trim().Length > 0,language + ": " + key);
            string low = shell.LowMemoryText(Headroom.Low,2 * G,3 * G,false), critical = shell.LowMemoryText(Headroom.Critical,512 * M,G,true);
            need(low.Contains(shell.T("lowMemoryAdvice")) && !low.Contains(shell.T("commitShortAdvice")) && !low.Contains("{"),language + ": the low notice, no paging file advice for a managed file");
            need(critical.Contains(shell.T("lowMemoryCritical")) && critical.EndsWith(shell.T("commitShortAdvice")) && !critical.Contains("{"),language + ": the critical notice, the managed size advised for a fixed file");
            need(shell.LowMemoryText(Headroom.Low,2 * G,null,false).StartsWith(shell.T("lowMemoryRam",shell.Size(2 * G)))
                && shell.LowMemoryText(Headroom.Low,null,3 * G,false).StartsWith(shell.T("lowMemoryCommit",shell.Size(3 * G))),language + ": one figure");
            if (language == "en") need(low == "2 GB of RAM and 3 GB of virtual memory free. Preparing shaders may slow down: close unused apps.","en: the words (" + low + ")");
        }
        Console.WriteLine("prepMemory: before shaders are prepared, a notice under 2.5 GiB of free RAM or 4 GiB of free commit, critical under 1 and 2 GiB, the managed paging file advised only for a fixed one, nine languages");
    }
}
}
