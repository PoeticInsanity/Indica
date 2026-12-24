// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal static class CommitAdviceChecks {
    const long G = 1L << 30;

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("commitAdvice: " + what);
    }

    static string[] Fixed(int gib) {
        string mb = (gib * 1024).ToString(CultureInfo.InvariantCulture);
        return new[]{@"C:\pagefile.sys " + mb + " " + mb};
    }

    static void Matrix(Locale locale,bool headroom) {
        foreach (int ram in new[]{16,32,64}) {
            foreach (int file in new[]{4,24,87}) {
                long limit = (ram + file) * G;
                string pc = ram + "/" + file;
                foreach (string entry in new[]{@"?:\pagefile.sys",@"?:\pagefile.sys 0 0",@"C:\pagefile.sys 0 0",@"D:\pagefile.sys"}) {
                    foreach (long free in new[]{0L,limit - 8 * G}) {
                        var auto = CommitAdvice.Check(ram * G,limit,free,new[]{entry},locale);
                        Need(auto != null && auto.State == CheckState.Ok && auto.Advice == null && !CommitAdvice.Warns(auto),
                            "automatic management must stay silent " + pc);
                    }
                }

                var row = CommitAdvice.Check(ram * G,limit,limit - 8 * G,Fixed(file),locale);
                bool shortage = ram + file - 8 < CommitAdvice.SessionGiB;
                bool large = !headroom && (file == 87 || (file == 24 && ram == 64));
                Need(row != null && CommitAdvice.Warns(row) == (shortage || large),"fixed " + pc);
                Need(row.Value == (large ? locale.T("commitLarge") : locale.T("commitRoom",CommitAdvice.SessionGiB,ram + file - 8)),"reason " + pc);
                Need(row.Key == (large ? CommitAdvice.LargeFile : "commit"),"row " + pc);
                var obstacle = StartObstacle.Find(new[]{row},null,"C:",null);
                Need(obstacle.Check == (shortage ? row : null),"start diagnosis " + pc);
                if (!shortage && !large) Need(row.Advice == null,"adequate " + pc);
            }
        }
    }

    static void Languages(bool headroom) {
        var labels = new Dictionary<string,string> {
            {"en","System managed size"}, {"fr","Taille gérée par le système"}, {"es","Tamaño administrado por el sistema"},
            {"de","Größe wird vom System verwaltet"}, {"it","Dimensioni gestite dal sistema"},
            {"pt-BR","Tamanho gerenciado pelo sistema"}, {"ru","Размер по выбору системы"},
            {"pl","Rozmiar kontrolowany przez system"}, {"zh-CN","系统管理的大小"}
        };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            var low = CommitAdvice.Check(16 * G,20 * G,12 * G,Fixed(4),l);
            var large = CommitAdvice.Check(64 * G,88 * G,80 * G,Fixed(24),l);
            string hint = headroom ? l.Follow(l.T("commitCloseApps"),l.T("commitShortAdvice")) : l.T("crashHint_pagefile");
            Need(l.T("commitOtherDrive","C:").Contains(labels[code]) && l.T("crashHint_pagefile").Contains(labels[code]),code + ": the words of Windows");
            Need(hint.Contains(labels[code]) && low.Advice == l.Follow(hint,l.T("commitWhere",l.T("commitPath")))
                && large.Advice == (headroom ? null : low.Advice) && low.Value != large.Value,code + " recommendation");
            Need(!low.Advice.Any(Char.IsDigit),code + " numeric advice");
            Need(!l.Strings.Keys.Any(k => k.StartsWith("adviceCommit",StringComparison.Ordinal)),code + " retired advice");
        }
    }

    internal static void Run() {
        var en = new Locale("en");
        const long margin = CommitAdvice.SessionBytes;
        Need(CommitAdvice.HeadroomOnly,"default");
        var ample = CommitAdvice.Check(32 * G,64 * G,51 * G,Fixed(32),en);
        Need(ample.State == CheckState.Ok && ample.Advice == null,"keep a sufficient fixed file");
        Need(!CommitAdvice.Warns(CommitAdvice.Check(16 * G,48 * G,margin,Fixed(32),en)),"exact session margin");
        Need(CommitAdvice.Warns(CommitAdvice.Check(16 * G,48 * G,margin - 1,Fixed(32),en)),"one byte short despite file size");
        Need(CommitAdvice.Warns(CommitAdvice.Check(64 * G,151 * G,0,Fixed(87),en)),"exhausted large file");
        Matrix(en,true);
        Languages(true);
        var mixed = new[]{Fixed(87)[0],@"D:\pagefile.sys 0 0"};
        Need(!CommitAdvice.Warns(CommitAdvice.Check(16 * G,103 * G,0,mixed,en)),"managed drive takes precedence");
        var split = new[]{@"C:\pagefile.sys 12288 12288",@"d:\PAGEFILE.SYS  12288 12288"};
        Need(CommitAdvice.Check(64 * G,88 * G,80 * G,split,en).State == CheckState.Ok,"adequate across drives");
        foreach (string entry in new[]{"bad",@"C:\pagefile.sys 4096 2048",@"C:\pagefile.sys 0 4096",
            @"C:\pagefile.sys 4096 x",@"C:\pagefile.sys 99999999999999 99999999999999"}) {
            Need(CommitAdvice.Check(16 * G,20 * G,0,new[]{entry},en) == null,"unknown " + entry);
        }
        foreach (var none in new[]{new string[0],new[]{""},new[]{" ",""}}) {
            var row = CommitAdvice.Check(16 * G,16 * G,9 * G,none,en);
            Need(CommitAdvice.Warns(row) && row.Key == "commit" && row.Value == en.T("commitRoom",CommitAdvice.SessionGiB,9)
                && row.Advice == CommitAdvice.Check(16 * G,20 * G,12 * G,Fixed(4),en).Advice,"no paging file, short of memory");
            Need(StartObstacle.Find(new[]{row},null,"C:",null).Check == row,"no paging file: said before the start");
            var enough = CommitAdvice.Check(64 * G,64 * G,margin,none,en);
            Need(enough.State == CheckState.Ok && enough.Advice == null,"no paging file, enough memory");
        }
        var range = new[]{@"C:\pagefile.sys 2048 4096"};
        Need(CommitAdvice.Check(16 * G,18 * G,8 * G,range,en).Value == en.T("commitRoom",CommitAdvice.SessionGiB,10)
            && CommitAdvice.Warns(CommitAdvice.Check(16 * G,18 * G,8 * G,range,en)),"a range counts for the most it may reach");
        Need(!CommitAdvice.Warns(CommitAdvice.Check(16 * G,18 * G,8 * G,new[]{@"C:\pagefile.sys 2048 28672"},en))
            && CommitAdvice.Warns(CommitAdvice.Check(16 * G,18 * G,8 * G,new[]{@"C:\pagefile.sys 2048 28671"},en)),"a range large enough, and one just short");
        Need(CommitAdvice.Check(16 * G,20 * G,0,null,en) == null,"unreadable registry");
        Need(CommitAdvice.Check(0,20 * G,0,Fixed(4),en) == null && CommitAdvice.Check(16 * G,0,0,Fixed(4),en) == null
            && CommitAdvice.Check(16 * G,20 * G,-1,Fixed(4),en) == null && CommitAdvice.Check(16 * G,20 * G,21 * G,Fixed(4),en) == null,
            "inconsistent sample");
        Need(!CommitAdvice.Warns(CommitAdvice.Check(16 * G,40 * G,margin,Fixed(24),en)),"exact session margin");
        Need(CommitAdvice.Warns(CommitAdvice.Check(16 * G,40 * G,margin - 1,Fixed(24),en)),"one byte short");
        Environment.SetEnvironmentVariable(CommitAdvice.HeadroomSwitch,"0");
        try {
            Matrix(en,false);
            Languages(false);
            Need(CommitAdvice.Check(64 * G,88 * G,80 * G,split,en).Key == CommitAdvice.LargeFile,"sum across drives");
            Need(!CommitAdvice.Warns(CommitAdvice.Check(16 * G,48 * G,0,Fixed(32),en)),"capped need");
            Need(CommitAdvice.Warns(CommitAdvice.Check(16 * G,48 * G - 1,0,Fixed(32),en)),"one byte below cap");
            Need(!CommitAdvice.Warns(CommitAdvice.Check(64 * G,87 * G,79 * G,Fixed(23),en)),"below excess threshold");
        } finally { Environment.SetEnvironmentVariable(CommitAdvice.HeadroomSwitch,null); }

        Environment.SetEnvironmentVariable(CommitAdvice.Switch,"0");
        Need(CommitAdvice.Check(16 * G,20 * G,0,Fixed(4),en) == null
            && CommitAdvice.Check(64 * G,88 * G,80 * G,Fixed(24),en) == null,"switch off");
        Console.WriteLine("commitAdvice: session headroom, fixed sizes, managed silent, " + Locale.Codes.Length + " languages, fallback");
    }
}
}
