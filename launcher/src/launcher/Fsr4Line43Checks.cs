// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class Fsr4Line43Checks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("fsr4Line43: " + what); }
    static Gpu Card(string name,int vendor) { return new Gpu { name = name, vendor = vendor }; }
    internal static Dictionary<string,object> AmdCaps(string served,bool offered,string reasonId,int gib = 16) {
        var caps = Demo.GameCaps("amd",gib * 1024,served);
        Demo.SetFsr4(caps,offered,served,reasonId);
        return caps;
    }
    static string Keys(Reason r) { return r == null ? "nothing" : String.Join(",",r.Keys); }

    internal static void Run() {
        string before = Environment.GetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch);
        try {
            Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,null);
            Need(ConfigReasons.Fsr4LineOn,"on by default");
            Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,"1");
            Need(ConfigReasons.Fsr4LineOn,"on at 1");
            Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,"0");
            Need(!ConfigReasons.Fsr4LineOn,"off at 0");

            foreach (string four in new[]{"4.1.2","4","4.0.2"," 4.1.2 "}) Need(ConfigReasons.ServesFsr4(four),four + " is FSR 4");
            foreach (string other in new[]{null,"","3.1.6","3.1.4","2.3.4","unknown","FSR 4.1.2"}) Need(!ConfigReasons.ServesFsr4(other),"\"" + other + "\" is not FSR 4");

            var rx7900 = Card("AMD Radeon RX 7900 XTX",0x1002);
            var rx6600 = Card("AMD Radeon RX 6600",0x1002);
            var rx5700 = Card("AMD Radeon RX 5700 XT",0x1002);
            var rx9070 = Card("AMD Radeon RX 9070 XT",0x1002); rx9070.driver = "32.0.32029.2010";
            var rtx = Card("NVIDIA GeForce RTX 4070",0x10de);
            foreach (string mode in new[]{"1","0"}) {
                Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,mode == "1" ? null : "0");
                bool on = mode == "1";
                string at = " (COROQ_FSR4_LINE=" + mode + ")";
                Need(ConfigReasons.FsrNoteShown(rx9070,"4.1.2","auto") == !on,"RX 9070 XT under FSR 4.1.2: the line " + (on ? "left" : "said") + at);
                Need(ConfigReasons.FsrNoteShown(rx9070,null,"auto") && ConfigReasons.FsrNoteShown(rx9070,"3.1.6","auto"),"RX 9070 XT before any game or under FSR 3.1.6: the line" + at);
                foreach (var older in new[]{rx7900,rx6600,rx5700}) {
                    Need(ConfigReasons.FsrNoteShown(older,null,"auto") == !on,older.name + ", Auto: FSR 3.1, the line " + (on ? "left" : "said") + at);
                    Need(ConfigReasons.FsrNoteShown(older,"3.1.6","4"),older.name + ", FSR 4 asked: the line" + at);
                }
                Need(ConfigReasons.FsrNoteShown(rx9070,null,"3.1") == !on,"FSR 3.1 asked: the line " + (on ? "left" : "said") + at);
                foreach (string asked in new[]{"auto","4","3.1"})
                    Need(!ConfigReasons.FsrNoteShown(rtx,null,asked) && !ConfigReasons.FsrNoteShown(rtx,"3.1.6",asked) && !ConfigReasons.FsrNoteShown(null,null,asked),"never off a Radeon, " + asked + at);
                var left = AmdCaps("3.1.6",true,null);
                Need(ConfigReasons.Fsr4LeftToChoose(rx7900,left,"fsr","auto") == on,"RX 7900 XTX offered FSR 4 under FSR 3.1.6: " + (on ? "said" : "left") + at);
                Need(!ConfigReasons.Fsr4LeftToChoose(rx7900,left,"fsr","4") && !ConfigReasons.Fsr4LeftToChoose(rx7900,left,"fsr","3.1") && !ConfigReasons.Fsr4LeftToChoose(rx7900,left,"xess","auto"),"a version chosen, another upscaler: nothing" + at);
                Need(!ConfigReasons.Fsr4LeftToChoose(rx7900,AmdCaps("4.1.2",true,null),"fsr","auto") && !ConfigReasons.Fsr4LeftToChoose(rx7900,AmdCaps("3.1.6",false,"not_offered"),"fsr","auto")
                    && !ConfigReasons.Fsr4LeftToChoose(rx7900,null,"fsr","auto") && !ConfigReasons.Fsr4LeftToChoose(rtx,Demo.GameCaps("rtx40",12288,"3.1.6"),"fsr","auto"),"FSR 4 running, not offered, no game, a GeForce: nothing" + at);
                Need(ConfigReasons.FsrNoteShown(rx6600) && !ConfigReasons.FsrNoteShown(rtx),"the line's card, as test.42 had it" + at);
                Need(ConfigReasons.Fsr4(rx7900,AmdCaps("4.1.2",true,null),"fsr") == null,"RX 7900 XTX offered FSR 4.1.2: nothing" + at);
                Need(Keys(ConfigReasons.Fsr4(rx7900,AmdCaps("3.1.6",false,"not_offered"),"fsr")) == "fsr4Here","RX 7900 XTX not offered: the configuration" + at);
                string six = Keys(ConfigReasons.Fsr4(rx6600,AmdCaps("3.1.6",false,"not_offered"),"fsr"));
                Need(six == (on ? "fsr4Here" : "fsr4Card"),"RX 6600 not offered: " + six + at);
                string sixOld = Keys(ConfigReasons.Fsr4(rx6600,Demo.GameCaps("amd",8192,"3.1.4"),"fsr"));
                Need(sixOld == (on ? "fsr4Here" : "fsr4Card"),"RX 6600, FSR 3.1.4 from an engine before the word: " + sixOld + at);
                Need(Keys(ConfigReasons.Fsr4(rx5700,AmdCaps("3.1.6",false,"not_offered"),"fsr")) == "fsr4Card","RX 5700 XT: the card" + at);
                Need(Keys(ConfigReasons.Fsr4(rx9070,AmdCaps("3.1.6",false,"not_offered"),"fsr")) == "fsr4Driver","RX 9070 XT: the driver" + at);
            }

            string english = new Locale("en","en").T("fsr4Rule");
            Need(english == "FSR 4: if AMD offers it for this card. Otherwise FSR 3.1.","the English words: " + english);
            foreach (string code in Locale.Codes) {
                var l = new Locale(code,code);
                Need(l.Code == code,code + ": the locale runs in " + l.Code);
                string rule = l.T("fsr4Rule");
                Need(rule != "fsr4Rule" && rule.Length > 0 && (code == "en" || rule != english),code + ": the line translated");
                Need(rule.StartsWith("FSR 4",StringComparison.Ordinal) && rule.Contains("AMD") && rule.Contains("FSR 3.1"),code + ": FSR 4 first, AMD, FSR 3.1 (" + rule + ")");
                Need(rule.IndexOf('{') < 0 && rule.IndexOf('\n') < 0 && rule.IndexOf("  ",StringComparison.Ordinal) < 0,code + ": one plain line (" + rule + ")");
                foreach (var pair in l.Strings.Where(p => p.Key.StartsWith("fsr4",StringComparison.Ordinal)))
                    Need(pair.Value.IndexOf("9000",StringComparison.Ordinal) < 0 && pair.Value.IndexOf("RDNA",StringComparison.OrdinalIgnoreCase) < 0,code + ": " + pair.Key + " names a series (" + pair.Value + ")");
            }
        } finally { Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,before); }
        Console.WriteLine("fsr4Line43: the switch, FSR 4 from the version's major, the line and the reasons with and without it, the words in " + Locale.Codes.Length + " languages");
    }
}

internal sealed partial class Shell {
    internal static void Fsr4Line43WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("fsr4Line43: " + what); };
        string before = Environment.GetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch);
        try {
            foreach (string code in Locale.Codes) {
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window runs in " + shell.locale.Code);
                string rule = shell.T("fsr4Rule"), loaded = GameMenu.Choice("fsr",code) + " 4.1.2";
                string choose = GameMenu.Format(shell.M("upscaler.status.fsr4_to_choose"),shell.M("menu.sw.fsr_version"));
                need(choose.Contains("FSR 4") && choose.Contains(shell.M("menu.sw.fsr_version")) && choose.IndexOf('{') < 0,code + ": FSR 4 left to choose, its words (" + choose + ")");
                Func<int> ruled = () => shell.RowSaid("upscaler").Count(t => t == rule);
                Func<bool> toChoose = () => shell.RowSaid("upscaler").Contains(choose);
                Func<bool> versioned = () => shell.RowNow("upscaler").Facts.Any(f => f[0] == shell.T("loadedLastSession") && f[1] == loaded) && shell.RowSaid("upscaler").Contains(loaded);
                Func<string> reasons = () => {
                    var why = ConfigReasons.Fsr4(shell.SettingsGpu,shell.EngineCapabilities(),"fsr");
                    need(why == null || shell.RowSaid("upscaler").Contains(why.Text(shell.locale)),code + ": the reason said");
                    return why == null ? "" : String.Join(",",why.Keys);
                };
                Func<GraphicsSettings> fsr = () => { var g = GraphicsSettings.Defaults(); g.Upscaler = "fsr"; g.FrameGeneration = "off"; return g; };
                foreach (string mode in new[]{"1","0"}) {
                    bool on = mode == "1";
                    string at = " (COROQ_FSR4_LINE=" + mode + ")";
                    Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,on ? null : "0");
                    shell.CardIs("AMD Radeon RX 7900 XTX",0x1002,24,Fsr4Line43Checks.AmdCaps("4.1.2",true,null,24),fsr());
                    need(versioned(),code + ": RX 7900 XTX, the version line (" + loaded + ")" + at);
                    need(ruled() == (on ? 0 : 1),code + ": RX 7900 XTX under FSR 4.1.2, the fixed line " + (on ? "left" : "said") + at);
                    need(reasons().Length == 0 && !toChoose(),code + ": RX 7900 XTX under FSR 4, no reason (" + reasons() + ")" + at);
                    shell.CardIs("AMD Radeon RX 7900 XTX",0x1002,24,null,fsr());
                    need(ruled() == (on ? 0 : 1) && !toChoose(),code + ": RX 7900 XTX before any game, the fixed line " + (on ? "left" : "said") + at);
                    var four = fsr(); four.SetSwitch("fsr_version","4");
                    shell.CardIs("AMD Radeon RX 7900 XTX",0x1002,24,null,four);
                    need(ruled() == 1,code + ": RX 7900 XTX, FSR 4 asked, the fixed line" + at);
                    shell.CardIs("AMD Radeon RX 7900 XTX",0x1002,24,Fsr4Line43Checks.AmdCaps("3.1.6",true,null,24),fsr());
                    need(ruled() == (on ? 0 : 1) && toChoose() == on,code + ": RX 7900 XTX offered FSR 4 under FSR 3.1.6, where to turn it on " + (on ? "said" : "left") + at);
                    shell.CardIs("AMD Radeon RX 9070 XT",0x1002,16,null,fsr());
                    need(ruled() == 1,code + ": RX 9070 XT before any game, the fixed line" + at);
                    shell.CardIs("AMD Radeon RX 6600",0x1002,8,Fsr4Line43Checks.AmdCaps("3.1.6",false,"not_offered",8),fsr());
                    need(reasons() == (on ? "fsr4Here" : "fsr4Card") && ruled() == 0,code + ": RX 6600 not offered FSR 4, " + reasons() + at);
                    shell.CardIs("NVIDIA GeForce RTX 4070",0x10de,12,null,fsr());
                    need(ruled() == 0,code + ": RTX 4070, no line" + at);
                }
            }
        } finally { Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,before); }
        Console.WriteLine("fsr4Line43 (window): RX 7900 XTX under FSR 4.1.2 the version line alone, under FSR 3.1.6 where to turn FSR 4 on, the fixed line on an RX 9070 XT"
            + " or with FSR 4 asked, an RX 6600 not offered the configuration, nothing on an RTX 4070, test.42's lines at 0, in " + Locale.Codes.Length + " languages");
    }
}
}
