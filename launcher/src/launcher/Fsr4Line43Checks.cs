// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class Fsr4Line43Checks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("fsr4Line43: " + what); }
    static Gpu Card(string name,int vendor) { return new Gpu { name = name, vendor = vendor }; }
    internal static Dictionary<string,object> AmdCaps(string served,bool offered,string reasonId,int gib = 16) {
        var caps = Demo.GameCaps("amd",gib * 1024,served);
        Demo.SetFsr4(caps,offered,served,reasonId);
        return caps;
    }
    internal static Dictionary<string,object> Models(string tier,bool offered,bool light,string advised,string served,string reasonId,int gib = 16) {
        var caps = Demo.GameCaps(tier,gib * 1024,served);
        Demo.SetFsr4(caps,offered,light,advised,served,reasonId);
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

            Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,null);
            string[] models = {Fsr4Fallback.Four,Fsr4Fallback.Light};
            Func<Dictionary<string,object>,string> runs = caps => String.Join(",",models.Select(w => { bool? can = ConfigReasons.Fsr4Runs(caps,w); return can == null ? "unknown" : can.Value ? "yes" : "no"; }));
            var small = Card("AMD Radeon(TM) Graphics",0x1002); small.uma = true;
            var mobile = Card("AMD Radeon RX 7600M XT",0x1002);
            Need(ConfigReasons.Fsr4Runs(Models("amd",true,true,"4","3.1.6",null),"auto") == null && ConfigReasons.Fsr4Runs(Models("amd",true,true,"4","3.1.6",null),"3.1") == null,"Auto and FSR 3.1 are for every card");
            foreach (var told in new[]{
                new { What = "no game yet", Gpu = rx7900, Caps = (Dictionary<string,object>)null, Runs = "unknown,unknown", Advised = "4", Untried = false },
                new { What = "no game yet, an RX 7000 of a laptop", Gpu = mobile, Caps = (Dictionary<string,object>)null, Runs = "unknown,unknown", Advised = "4", Untried = false },
                new { What = "no game yet, FSR 4 from the start", Gpu = rx9070, Caps = (Dictionary<string,object>)null, Runs = "unknown,unknown", Advised = (string)null, Untried = false },
                new { What = "no game yet, not a card of AMD's list", Gpu = rx5700, Caps = (Dictionary<string,object>)null, Runs = "unknown,unknown", Advised = (string)null, Untried = false },
                new { What = "no game yet, a GeForce", Gpu = rtx, Caps = (Dictionary<string,object>)null, Runs = "unknown,unknown", Advised = (string)null, Untried = false },
                new { What = "a game with an engine before the light model", Gpu = rx6600, Caps = AmdCaps("3.1.6",true,null), Runs = "unknown,unknown", Advised = "4", Untried = false },
                new { What = "both models, the full one advised", Gpu = rx7900, Caps = Models("amd",true,true,"4","3.1.6",null), Runs = "yes,yes", Advised = "4", Untried = false },
                new { What = "both models, the light one advised", Gpu = small, Caps = Models("amd",true,true,"4-light","3.1.6",null), Runs = "yes,yes", Advised = "4-light", Untried = false },
                new { What = "both models, a card AMD does not list", Gpu = small, Caps = Models("amd",true,true,null,"3.1.6",null), Runs = "yes,yes", Advised = (string)null, Untried = true },
                new { What = "the light model alone, a GeForce", Gpu = rtx, Caps = Models("rtx40",false,true,null,"3.1.6","not_offered"), Runs = "no,yes", Advised = (string)null, Untried = true },
                new { What = "AMD's own on an RX 9000", Gpu = rx9070, Caps = Models("amd",true,false,null,"4.1.2",null), Runs = "yes,no", Advised = (string)null, Untried = false },
                new { What = "neither model", Gpu = rx5700, Caps = Models("amd",false,false,null,"3.1.6","not_offered"), Runs = "no,no", Advised = (string)null, Untried = false },
                new { What = "refused by the driver", Gpu = rx6600, Caps = Models("amd",false,false,null,"3.1.6","refused"), Runs = "unknown,unknown", Advised = "4", Untried = false },
                new { What = "FSR never read", Gpu = rx6600, Caps = Models("amd",false,false,null,null,null), Runs = "unknown,unknown", Advised = "4", Untried = false },
            }) {
                Need(runs(told.Caps) == told.Runs,told.What + ": what runs (" + runs(told.Caps) + ")");
                Need(ConfigReasons.Fsr4Advised(told.Gpu,told.Caps) == told.Advised,told.What + ": the model advised (" + ConfigReasons.Fsr4Advised(told.Gpu,told.Caps) + ")");
                Need(ConfigReasons.Fsr4Untried(told.Caps) == told.Untried,told.What + ": what AMD does not offer " + (told.Untried ? "said" : "left"));
            }
            foreach (string asked in models) {
                Need(!ConfigReasons.Fsr4LeftToChoose(rx7900,Models("amd",true,true,"4","3.1.6",null),"fsr",asked),"nothing left to choose with " + asked);
                Need(ConfigReasons.FsrNoteShown(rx7900,"3.1.6",asked) && !ConfigReasons.FsrNoteShown(rx7900,"4.1.2",asked),"the line with " + asked + " until FSR 4 runs");
            }

            string english = new Locale("en","en").T("fsr4Rule");
            Need(english == "FSR 4: if this card and its driver support it. Otherwise FSR 3.1.","the English words: " + english);
            foreach (string code in Locale.Codes) {
                var l = new Locale(code,code);
                Need(l.Code == code,code + ": the locale runs in " + l.Code);
                string rule = l.T("fsr4Rule");
                Need(rule != "fsr4Rule" && rule.Length > 0 && (code == "en" || rule != english),code + ": the line translated");
                Need(rule.StartsWith("FSR 4",StringComparison.Ordinal) && !rule.Contains("AMD") && rule.Contains("FSR 3.1"),code + ": FSR 4 first, no maker, FSR 3.1 (" + rule + ")");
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
                Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,null);
                shell.Fsr4ModelsShown(need,fsr,choose);
            }
        } finally { Environment.SetEnvironmentVariable(ConfigReasons.Fsr4LineSwitch,before); }
        Console.WriteLine("fsr4Line43 (window): RX 7900 XTX under FSR 4.1.2 the version line alone, under FSR 3.1.6 where to turn FSR 4 on, the fixed line on an RX 9070 XT"
            + " or with FSR 4 asked, an RX 6600 not offered the configuration, nothing on an RTX 4070, test.42's lines at 0, the model advised and turned on in one press,"
            + " the models a card cannot run greyed, in " + Locale.Codes.Length + " languages");
    }
    void Fsr4ModelsShown(Action<bool,string> need,Func<GraphicsSettings> fsr,string choose) {
        const string field = Fsr4Fallback.Field;
        string code = locale.Code, light = M("menu.sw.fsr_version.4-light"), untried = M("menu.sw.fsr_version.untried"), missing = M("menu.dlss_rr.why.not_available");
        Func<string,string> advice = name => GameMenu.Format(M("menu.sw.fsr_version.advice"),name);
        Func<string,Button> use = name => LogicalAll<Button>(pane.Help).FirstOrDefault(b => NameOf(b) == T("fsr4Use",name));
        need(!cardOnly && light.Contains("FSR 4") && light != "FSR 4",code + ": the light model's name (" + light + ")");
        cardOnly = true;
        try {
            foreach (string model in new[]{Fsr4Fallback.Four,Fsr4Fallback.Light}) {
                string name = model == Fsr4Fallback.Light ? light : "FSR 4";
                CardIs("AMD Radeon RX 6750 XT",0x1002,12,Fsr4Line43Checks.Models("amd",true,true,model,"3.1.6",null,12),fsr());
                need(RowSaid(field).Contains(advice(name)) && !RowSaid(field).Contains(untried) && RowNow(field).Off == null,code + ": RX 6750 XT, " + name + " advised (" + String.Join(" | ",RowSaid(field)) + ")");
                need(RowSaid("upscaler").Contains(choose) && use(name) != null && use(name).IsEnabled,code + ": RX 6750 XT, one press for " + name + " beside the upscaler (" + String.Join(" | ",RowSaid("upscaler")) + ")");
                use(name).RaiseEvent(new RoutedEventArgs(System.Windows.Controls.Primitives.ButtonBase.ClickEvent));
                need(demoGraphics.SwitchWord(field) == model && RowNow(field).Value == name && !RowSaid("upscaler").Contains(choose) && use(name) == null,code + ": RX 6750 XT, " + name + " turned on (" + demoGraphics.SwitchWord(field) + ")");
            }
            CardIs("AMD Radeon RX 6750 XT",0x1002,12,null,fsr());
            need(RowSaid(field).Contains(advice("FSR 4")) && RowNow(field).Off == null && RowNow("upscaler").FixLabel == null,code + ": RX 6750 XT before any game, FSR 4 advised, nothing greyed");
            CardIs("AMD Radeon RX 5700 XT",0x1002,8,Fsr4Line43Checks.Models("amd",false,false,null,"3.1.6","not_offered",8),fsr());
            var none = RowNow(field);
            need(none.Off != null && none.Off.SequenceEqual(new[]{null,missing,missing,null}) && none.Notes.Count == 0,code + ": RX 5700 XT, neither model to choose");
            CardIs("AMD Radeon RX 9070 XT",0x1002,16,Fsr4Line43Checks.Models("amd",true,false,null,"4.1.2",null),fsr());
            need(RowNow(field).Off.SequenceEqual(new[]{null,null,missing,null}) && RowNow(field).Notes.Count == 0,code + ": RX 9070 XT, no light model");
            foreach (var other in new[]{ Tuple.Create("NVIDIA GeForce GTX 1660",0x10de,"nvidia"), Tuple.Create("Intel(R) Arc(TM) B580 Graphics",0x8086,"intel") }) {
                CardIs(other.Item1,other.Item2,12,null,fsr());
                need(RowNow(field) == null,code + ": " + other.Item1 + " before any game, no version to choose");
                CardIs(other.Item1,other.Item2,12,Fsr4Line43Checks.Models(other.Item3,false,false,null,"3.1.6","not_offered",12),fsr());
                need(RowNow(field) == null,code + ": " + other.Item1 + " without FSR 4, no version to choose");
                CardIs(other.Item1,other.Item2,12,Fsr4Line43Checks.Models(other.Item3,false,true,null,"3.1.6","not_offered",12),fsr());
                need(RowNow(field) != null && RowSaid(field).Contains(untried) && RowNow("upscaler").FixLabel == null && RowNow(field).Off.SequenceEqual(new[]{null,missing,null,null}),
                    code + ": " + other.Item1 + " that runs FSR 4 Light alone, to choose, never advised");
                var chosen = fsr(); chosen.SetSwitch(field,Fsr4Fallback.Light);
                CardIs(other.Item1,other.Item2,12,Fsr4Line43Checks.Models(other.Item3,false,false,null,"3.1.6","refused",12),chosen);
                need(RowNow(field) != null && RowSaid("upscaler").Contains(T("fsr4Refused","3.1.6")),code + ": " + other.Item1 + " refused by its driver, said, the version still to change");
            }
        } finally { cardOnly = false; }
    }
}
}
