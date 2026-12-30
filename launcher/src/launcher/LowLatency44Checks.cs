// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class LowLatency44Checks {
    static readonly string[] Switches = { LowLatency.OneRowSwitch, LowLatency.AntiLagSwitch, LowLatency.XellSwitch, LowLatency.ProfileSwitch,
        LowLatency.OwnWaitSwitch, FrameGen.AmdSwapChain, "COROQ_ANTILAG2_STATUS", "COROQ_REFLEX", "COROQ_OVERLAY_ADAPTER" };
    const long G = 1L << 30;
    const string AntiLag = LowLatency.AntiLag, Xell = LowLatency.Xell, Reflex = LowLatency.Reflex;

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("lowLatency44: " + what); }

    internal static void Clean(Action test) {
        var kept = Switches.ToDictionary(s => s,s => Environment.GetEnvironmentVariable(s));
        try {
            foreach (string s in Switches) Environment.SetEnvironmentVariable(s,null);
            test();
        } finally { foreach (var pair in kept) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
    }
    internal static Gpu Card(string name,int vendor,long gib) {
        return new Gpu { name = name, vendor = vendor, vram = gib * G, fl12 = true, uma = false, sm66 = true, mesh = true, bindless = true,
            root11 = true, upload_heap = true, dxr = 11, probed = true, cpu_visible = gib * G };
    }
    static Hardware Pc(Gpu gpu) {
        return new Hardware { gpus = new[]{ gpu }, physical = 8, logical = 16, ram = 32 * G, available_ram = 16 * G, Build = "26100" };
    }
    internal static Dictionary<string,object> Caps(string row,bool? armed,string unarmed,bool? onRequest,string reason,string antiLagState) {
        var caps = new Dictionary<string,object> {
            {"low_latency",new Dictionary<string,object> { {"one_row",true}, {"row",row}, {"armed",armed}, {"unarmed",unarmed}, {"on_request",onRequest}, {"reason",reason} }} };
        if (antiLagState == "bypassed")
            caps["anti_lag"] = new Dictionary<string,object> { {"available",null}, {"reason",null}, {"reason_id","not_asked"}, {"version",null}, {"state",antiLagState} };
        else if (antiLagState != null)
            caps["anti_lag"] = new Dictionary<string,object> { {"available",antiLagState != "unavailable"}, {"reason",null}, {"reason_id",null}, {"version",null}, {"state",antiLagState} };
        return caps;
    }
    internal static Dictionary<string,object> NotAsked(string row) {
        return Caps(row,false,(row == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch) + "=1",true,null,row == AntiLag ? "bypassed" : null);
    }
    static Func<string,string> Env(params string[] pairs) {
        var said = new Dictionary<string,string>();
        for (int i = 0; i + 1 < pairs.Length; i += 2) said[pairs[i]] = pairs[i + 1];
        return name => { string v; return said.TryGetValue(name,out v) ? v : null; };
    }
    static string Say(LowLatency.Unarmed why) { return why == null ? "set up" : why.Assignment + (why.OnRequest ? " on request" : " off"); }

    internal static void Run(string root) {
        Clean(() => Body(root));
        Console.WriteLine("lowLatency44: one low latency row named after the card (NVIDIA Reflex, AMD Anti-Lag 2 without Boost, Intel XeLL) in " + Locale.Codes.Length
            + " languages; set up by its own switch, then the player's request (vendor_latency), then the profile's lever, else on request; the row the player's,"
            + " locked only by its switch at 0, XeLL's refusal or the SDK's failure; the next launch said during a game that did not set it up; Off until asked,"
            + " a level writing reflex and vendor_latency (anti_lag on AMD); the switch set at the engine's start, never over a value there; Tuning, PS5 Pro,"
            + " the recommendation and the CLI by card; " + LowLatency.OneRowSwitch + "=0 test.43's rows; with " + LowLatency.OwnWaitSwitch + "=1 the engine's own wait beside the maker's");
    }

    static void OwnWaitBody(Gpu amd,Gpu intel,Func<Gpu,string> tuned) {
        Func<string,string> en = k => GameMenu.Tr("en",k);
        Need(!LowLatency.Beside(AntiLag) && !LowLatency.Beside(Xell) && tuned(amd) == "off" && tuned(intel) == "off","the engine's own wait: not offered by default");
        foreach (string code in Locale.Codes) {
            string name = GameMenu.Tr(code,LowLatency.NameKey(LowLatency.Own)), help = GameMenu.Tr(code,"menu.latency.help");
            Need(name != "" && !name.Contains(LowLatency.OwnName) && help.Contains(LowLatency.OwnName) && !help.Contains(name),code + ": the row's name and its help (" + name + ": " + help + ")");
            string kept = GameMenu.Tr(code,"menu.latency.with_fg");
            Need(kept.Contains(LowLatency.OwnName) && !kept.Contains("Reflex") && GameMenu.Tr(code,"panel.help.reflex").Contains(LowLatency.OwnName),code + ": whose low latency frame generation keeps on (" + kept + ")");
            foreach (string key in new[]{"menu.antilag.help","menu.xell.help","menu.latency.help"}) {
                string said = GameMenu.Tr(code,key);
                Need(said.Contains(LowLatency.OwnName) && said.Contains("GeForce"),code + ": " + key + " says where the engine's own was measured (" + said + ")");
            }
        }
        Need(LowLatency.WithGeneratedFrames,"the engine's own wait: with generated frames by default");
        Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,"0");
        Need(!LowLatency.WithGeneratedFrames && !LowLatency.Beside(AntiLag),LowLatency.OwnWaitSwitch + "=0: never");
        Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,"1");
        Need(LowLatency.WithGeneratedFrames && LowLatency.Beside(AntiLag) && LowLatency.Beside(Xell) && !LowLatency.Beside(Reflex) && !LowLatency.Beside(null),"offered beside Anti-Lag 2 and XeLL, never beside Reflex");
        Need(tuned(amd) == "on" && tuned(intel) == "on","offered: the recommendation turns the low latency on");
        foreach (string maker in new[]{AntiLag,Xell}) {
            string sw = maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch;
            Func<string,bool,Func<string,string>,int> shown = (reflex,asked,env) => LowLatency.ShownBeside(maker,reflex,asked,env);
            Need(shown("off",false,Env()) == 0 && shown("off",true,Env()) == 0 && shown("bogus",true,Env()) == 0 && shown("on",false,Env()) == 1 && shown("boost",false,Env()) == 1
                && shown("on",true,Env()) == 2 && shown("boost",true,Env()) == 2,maker + ": Off, the engine's own, the maker's once asked");
            Need(shown("on",true,Env(sw,"0")) == 1 && shown("on",false,Env(sw,"1")) == 2 && shown("off",false,Env(sw,"1")) == 0 && shown("on",false,Env(LowLatency.ProfileSwitch,"1")) == 2
                && shown("on",false,Env(LowLatency.ProfileSwitch,"0")) == 1,maker + ": a variable of the maker's first");
            Need(LowLatency.OwnLock(maker,Env(),en) == null && LowLatency.OwnLock(maker,Env(sw,"0"),en) == null && LowLatency.OwnLock(maker,Env(sw,"1"),en).Contains(sw + "=1")
                && LowLatency.OwnLock(maker,Env(LowLatency.ProfileSwitch,"1"),en).Contains(LowLatency.ProfileSwitch + "=1"),maker + ": the engine's own refused only where a variable sets the maker's");
            var g = GraphicsSettings.Defaults(); g.AntiLag = false;
            LowLatency.ChooseBeside(g,maker,2);
            Need(g.Reflex == "on" && g.VendorLatency && g.AntiLag == (maker == AntiLag),maker + ": the maker's picked: reflex on, vendor_latency true, anti_lag lifted on AMD");
            LowLatency.ChooseBeside(g,maker,1);
            Need(g.Reflex == "on" && !g.VendorLatency && g.Field("vendor_latency") == null,maker + ": the engine's own picked: reflex on, vendor_latency no key");
            LowLatency.ChooseBeside(g,maker,0);
            Need(g.Reflex == "off" && !g.VendorLatency,maker + ": Off picked");
        }
        Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,null);
    }

    static void Body(string root) {
        var english = new Locale("en");
        Func<string,string> en = k => GameMenu.Tr("en",k), page = k => english.T(k);
        Need(LowLatency.OneRowBy(null) && LowLatency.OneRowBy("") && LowLatency.OneRowBy("1") && LowLatency.OneRowBy("off") && !LowLatency.OneRowBy("0")
            && !LowLatency.OneRowBy(" 0 "),LowLatency.OneRowSwitch + ": on unless 0");
        Need(LowLatency.Asked("1") == true && LowLatency.Asked(" ON ") == true && LowLatency.Asked("on") == true && LowLatency.Asked("0") == false
            && LowLatency.Asked("Off ") == false && LowLatency.Asked(null) == null && LowLatency.Asked("") == null && LowLatency.Asked("yes") == null
            && LowLatency.Asked("2") == null,"the switches' words: 1 or on, 0 or off, case and spaces ignored");
        Need(LowLatency.OneRow,LowLatency.OneRowSwitch + ": on by default");

        Need(LowLatency.RowOfVendor(0x10de) == Reflex && LowLatency.RowOfVendor(0x1002) == AntiLag && LowLatency.RowOfVendor(0x8086) == Xell
            && LowLatency.RowOfVendor(0x1414) == null && LowLatency.RowOfVendor(0) == null,"the row by PCI vendor");
        Gpu amd = Card("AMD Radeon RX 9070 XT",0x1002,16), intel = Card("Intel Arc B580",0x8086,12), nvidia = Card("NVIDIA GeForce RTX 4070",0x10de,12);
        Need(LowLatency.Maker(true,amd,null) == AntiLag && LowLatency.Maker(true,intel,null) == Xell && LowLatency.Maker(true,nvidia,null) == null
            && LowLatency.Maker(true,null,null) == null,"the maker's row on AMD and Intel, Reflex's on NVIDIA and an unknown card");
        Need(LowLatency.Maker(true,null,NotAsked(AntiLag)) == AntiLag && LowLatency.Maker(true,amd,Caps(Reflex,null,null,null,null,null)) == null,
            "the last game's word before the card's vendor");
        Need(LowLatency.Maker(false,amd,null) == null && LowLatency.Maker(false,intel,Caps(Xell,true,null,null,null,null)) == null,
            LowLatency.OneRowSwitch + "=0: Reflex's row alone");

        foreach (string code in Locale.Codes) {
            var menu = GameMenu.Texts(code);
            foreach (string key in new[]{"menu.antilag","menu.antilag.help","menu.xell","menu.xell.help","menu.xell.with_xess","menu.latency.no_boost","menu.latency.with_fg","menu.status.forced",
                    "menu.status.next","menu.status.pending","menu.antilag.sample","menu.antilag.failed","unknown","panel.reflex"})
                Need(menu.ContainsKey(key) && !String.IsNullOrWhiteSpace(menu[key]),code + ": " + key + " in menu-" + code + ".json");
            Need(!menu.ContainsKey("menu.latency.on_request"),code + ": no on request text, the row is the player's");
            Func<string,string> tr = k => GameMenu.Tr(code,k);
            Need(tr(LowLatency.NameKey(AntiLag)) == "AMD Anti-Lag 2" && tr(LowLatency.NameKey(Xell)) == "Intel XeLL"
                && GameMenu.Label(GameMenu.Find("reflex"),code,false) == "NVIDIA Reflex",code + ": the row's three names");
            foreach (string maker in new[]{AntiLag,Xell}) {
                string name = tr(LowLatency.NameKey(maker)), help = tr(LowLatency.HelpKey(maker));
                Need(help != name && !help.Contains(name),code + ": " + maker + "'s help without its name");
                Need(LowLatency.Lock(maker,null,true,Env(),tr,page) == null,code + ": " + maker + " free before any game");
                string forced = LowLatency.Lock(maker,null,true,Env(maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch,"0"),tr,page);
                Need(forced != null && forced.Contains((maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch) + "=0") && forced.IndexOf('{') < 0 && !forced.Contains(name),
                    code + ": " + maker + " with its switch at 0: the switch, not the row's name (" + forced + ")");
                string waits = LowLatency.WaitNote(maker,NotAsked(maker),false,tr), changed = LowLatency.WaitNote(maker,NotAsked(maker),true,tr);
                Need(waits == tr("menu.status.next") && changed == tr("menu.status.pending") && waits != changed && !waits.Contains(name),code + ": " + maker + "'s next launch notes");
            }
            Need(tr("menu.status.forced").Contains("{0}") && !tr("menu.latency.no_boost").Contains("{") && !tr("menu.latency.no_boost").Contains(tr("menu.antilag")),
                code + ": the notes' forms");
        }
        Need(en("menu.xell.help").StartsWith("Reduces input lag on Intel cards. ",StringComparison.Ordinal)
            && en("menu.latency.no_boost") == "No Boost on this card." && en("menu.status.next") == "Next launch" && en("menu.status.pending") == "Changed, next launch",
            "the English texts, the engine's");

        Func<string,string,bool,string,string> said = (maker,own,requested,profile) => Say(LowLatency.UnarmedBy(maker,own,requested,profile));
        foreach (string maker in new[]{AntiLag,Xell}) {
            string sw = maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch;
            Need(said(maker,null,false,null) == sw + "=1 on request" && said(maker,"maybe",false,null) == sw + "=1 on request" && said(maker,null,false,"0") == sw + "=1 on request",
                maker + ": on request by default, the lever at 0 the same (" + said(maker,null,false,null) + ")");
            Need(said(maker,null,true,null) == "set up" && said(maker,null,true,"0") == "set up",maker + ": the player's request sets it up, the lever at 0 aside");
            Need(said(maker,"1",false,null) == "set up" && said(maker," On ",false,"0") == "set up" && said(maker,null,false,"1") == "set up" && said(maker,null,false," ON ") == "set up",
                maker + ": its switch or the lever at 1 set it up");
            Need(said(maker,"0",true,"1") == sw + "=0 off" && said(maker,"off",false,null) == sw + "=0 off",maker + ": its switch at 0 first, over the request and the lever");
        }
        Need(said(Reflex,"0",false,"0") == "set up","Reflex: no switch of its own here");

        Func<string,string> forcedBy = assignment => "Set by " + assignment + " for this session; your choice is kept.";
        foreach (string maker in new[]{AntiLag,Xell}) {
            Need(LowLatency.Lock(maker,null,true,Env(),en,page) == null && LowLatency.Lock(maker,NotAsked(maker),true,Env(),en,page) == null
                && LowLatency.Lock(maker,null,true,Env(LowLatency.ProfileSwitch,"0"),en,page) == null,maker + ": free before and after a game that did not ask for it, the lever at 0 too");
            Need(LowLatency.Lock(maker,Caps(maker,false,(maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch) + "=0",false,null,null),true,Env(),en,page) == null,
                maker + ": a switch at 0 at the last game only: free, the next start follows the launcher's");
        }
        Need(LowLatency.Lock(AntiLag,null,true,Env(LowLatency.AntiLagSwitch,"0"),en,page) == forcedBy("COROQ_ANTILAG2=0")
            && LowLatency.Lock(Xell,null,true,Env(LowLatency.XellSwitch," OFF "),en,page) == forcedBy("COROQ_XELL=0"),"its own switch at 0: locked, the switch named");
        Need(LowLatency.Lock(AntiLag,null,true,Env(LowLatency.AntiLagSwitch,"1"),en,page) == null && LowLatency.Lock(Xell,null,true,Env(LowLatency.XellSwitch,"1"),en,page) == null,"its switch at 1: free");
        var amdOn = Caps(AntiLag,true,null,null,null,"on");
        Need(LowLatency.Lock(AntiLag,amdOn,true,Env(),en,page) == null && LowLatency.Sample(AntiLag,amdOn,true,en) == "On",
            "AMD after a game that set it up: free, the SDK's sample under it");
        Need(LowLatency.Lock(AntiLag,Caps(AntiLag,true,null,null,null,"failed"),true,Env(),en,page) == "SDK error"
            && LowLatency.Lock(AntiLag,Caps(AntiLag,true,null,null,null,"unavailable"),true,Env(),en,page) == "Unavailable","AMD: the SDK failed or unavailable");
        Need(LowLatency.Lock(AntiLag,Caps(AntiLag,true,null,null,null,"failed"),false,Env(),en,page) == null
            && LowLatency.Sample(AntiLag,amdOn,false,en) == null,"COROQ_ANTILAG2_STATUS=0: no sample");
        var noXell = Caps(Xell,true,null,null," no runtime ",null);
        Need(LowLatency.Lock(Xell,noXell,true,Env(),en,page) == "Not available on this card. (no runtime)"
            && LowLatency.Lock(Xell,Caps(AntiLag,true,null,null,"no runtime",null),true,Env(),en,page) == null,"Intel after a game that refused XeLL: the engine's reason, its own row's only");
        ((Dictionary<string,object>)noXell["low_latency"])["reason_id"] = "failed";
        Need(LowLatency.Lock(Xell,noXell,true,Env(),en,page) == "Unavailable in the last session: see the log.","Intel, the reason named by the engine: the page's words, not the log's");
        Need(LowLatency.Lock(Reflex,NotAsked(AntiLag),true,Env(LowLatency.AntiLagSwitch,"0"),en,page) == null && LowLatency.Sample(Xell,amdOn,true,en) == null,"no maker's lock on Reflex's row");
        Need(LowLatency.WaitNote(AntiLag,NotAsked(AntiLag),false,en) == "Next launch" && LowLatency.WaitNote(Xell,NotAsked(Xell),true,en) == "Changed, next launch",
            "a game without the mode: the next launch, changed once the file asks for it");
        Need(LowLatency.WaitNote(AntiLag,amdOn,true,en) == null && LowLatency.WaitNote(AntiLag,null,true,en) == null && LowLatency.WaitNote(Xell,NotAsked(AntiLag),true,en) == null
            && LowLatency.WaitNote(Xell,Caps(Xell,false,"COROQ_XELL=0",false,null,null),true,en) == null,"no note where the mode runs, without a word, another row's, or a switch at 0");

        foreach (string maker in new[]{AntiLag,Xell}) {
            string sw = maker == AntiLag ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch;
            Need(LowLatency.Waits(maker,null,false,Env()) && LowLatency.Waits(maker,NotAsked(maker == AntiLag ? Xell : AntiLag),false,Env()) && LowLatency.Waits(maker,NotAsked(maker),true,Env()),
                maker + ": a choice waits for the next launch before any game, after another card's, and in a game that did not ask for it");
            Need(!LowLatency.Waits(maker,Caps(maker,true,null,null,null,null),false,Env()) && !LowLatency.Waits(maker,null,true,Env()) && !LowLatency.Waits(maker,null,false,Env(sw,"1"))
                && !LowLatency.Waits(maker,null,false,Env(sw,"0")) && !LowLatency.Waits(maker,null,false,Env(LowLatency.ProfileSwitch,"1")),
                maker + ": at once where the mode runs, where the frames bring it and where a variable sets it");
        }
        Need(!LowLatency.Waits(Reflex,null,false,Env()) && !LowLatency.Waits(null,null,false,Env()),"Reflex: at once");

        Need(LowLatency.Shown(AntiLag,"on",true,false,Env()) == 0 && LowLatency.Shown(AntiLag,"on",true,true,Env()) == 1 && LowLatency.Shown(AntiLag,"boost",true,true,Env()) == 1
            && LowLatency.Shown(AntiLag,"on",false,true,Env()) == 0 && LowLatency.Shown(AntiLag,"off",true,true,Env()) == 0,"AMD: Off until asked and while anti_lag is false, Boost as On");
        Need(LowLatency.Shown(AntiLag,"on",true,false,Env(LowLatency.AntiLagSwitch,"1")) == 1 && LowLatency.Shown(AntiLag,"on",true,false,Env(LowLatency.ProfileSwitch,"1")) == 1,
            "AMD set up by a variable: the file's level");
        Need(LowLatency.Shown(Xell,"on",false,true,Env()) == 1 && LowLatency.Shown(Xell,"boost",false,true,Env()) == 1 && LowLatency.Shown(Xell,"boost",true,false,Env()) == 0
            && LowLatency.Shown(Xell,"bogus",true,true,Env()) == 0,"Intel: the file's level once asked, anti_lag aside, Boost as On");
        Need(!LowLatency.HasBoost(AntiLag) && !LowLatency.HasBoost(Xell) && LowLatency.HasBoost(Reflex) && LowLatency.HasBoost(null),"Boost: Reflex's alone");
        var g = GraphicsSettings.Defaults();
        Need(!g.VendorLatency && g.Field("vendor_latency") == null,"vendor_latency: off by default, no key");
        g.AntiLag = false; g.Reflex = "off";
        LowLatency.Choose(g,AntiLag,1);
        Need(g.Reflex == "on" && g.VendorLatency && Equals(g.Field("vendor_latency"),true) && g.AntiLag && Equals(g.Field("anti_lag"),true),
            "AMD, On picked: reflex on, vendor_latency true, anti_lag lifted");
        string dir = Path.Combine(root,"low-latency-44"); Directory.CreateDirectory(dir);
        g.Save(dir,"launcher");
        var read = GraphicsSettings.Load(dir);
        Need(read.VendorLatency && read.Reflex == "on" && read.AntiLag && read.Refused.Count == 0,"written and read back (" + String.Join(",",read.Refused) + ")");
        g.AntiLag = false;
        LowLatency.Choose(g,AntiLag,0);
        Need(g.Reflex == "off" && !g.VendorLatency && g.Field("vendor_latency") == null && !g.AntiLag,"AMD, Off picked: reflex off, vendor_latency no key, anti_lag left");
        g = GraphicsSettings.Defaults(); g.AntiLag = false;
        LowLatency.Choose(g,Xell,1);
        Need(g.Reflex == "on" && g.VendorLatency && !g.AntiLag,"Intel, On picked: reflex on, vendor_latency true, anti_lag left alone");

        Need(LowLatency.LaunchSwitch(0x1002,true,Env()) == LowLatency.AntiLagSwitch && LowLatency.LaunchSwitch(0x8086,true,Env()) == LowLatency.XellSwitch,
            "a level asked on its row: COROQ_ANTILAG2 on an AMD card, COROQ_XELL on an Intel card, at the engine's start");
        Need(LowLatency.LaunchSwitch(0x1002,false,Env()) == null && LowLatency.LaunchSwitch(0x8086,false,Env()) == null,"Off: nothing set");
        Need(LowLatency.LaunchSwitch(0x10de,true,Env()) == null && LowLatency.LaunchSwitch(0x1414,true,Env()) == null,"NVIDIA or another maker: nothing set");
        Need(LowLatency.LaunchSwitch(0x1002,true,Env(LowLatency.AntiLagSwitch,"0")) == null && LowLatency.LaunchSwitch(0x8086,true,Env(LowLatency.XellSwitch,"1")) == null,
            "a value already there kept (the player's 0 wins)");
        Need(LowLatency.LaunchSwitch(0x8086,true,Env(LowLatency.OneRowSwitch,"0")) == null,LowLatency.OneRowSwitch + "=0: nothing set");
        var vars = new StringDictionary();
        LowLatency.ApplyLaunch(vars,amd,true);
        Need(vars[LowLatency.AntiLagSwitch] == "1" && !vars.ContainsKey(LowLatency.XellSwitch),"AMD asked: COROQ_ANTILAG2=1 in the engine's environment");
        vars = new StringDictionary(); vars[LowLatency.XellSwitch] = "0";
        LowLatency.ApplyLaunch(vars,intel,true);
        Need(vars[LowLatency.XellSwitch] == "0","Intel asked, COROQ_XELL=0 there: kept");
        vars = new StringDictionary();
        LowLatency.ApplyLaunch(vars,intel,false); LowLatency.ApplyLaunch(vars,nvidia,true); LowLatency.ApplyLaunch(vars,null,true);
        Need(vars.Count == 0,"Off, NVIDIA, no card: nothing in the engine's environment");

        Func<Gpu,Tuning> tuning = gpu => Tuning.For(Pc(gpu),true,true);
        Func<Gpu,string> tuned = gpu => { var t = tuning(gpu); return t == null ? "no table" : t.Reflex; };
        Func<string> cards = () => "NVIDIA " + tuned(nvidia) + ", AMD " + tuned(amd) + ", Intel " + tuned(intel);
        Need(tuned(nvidia) == "on" && tuned(amd) == "off" && tuned(intel) == "off","by default: Reflex on, Anti-Lag 2 and XeLL off (" + cards() + ")");
        var fresh = GraphicsSettings.Defaults(); fresh.Recommend(tuning(intel));
        Need(!fresh.VendorLatency && fresh.Field("vendor_latency") == null,"the recommendation never asks for the mode");
        Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,"1");
        Need(tuned(amd) == "on" && tuned(intel) == "off","COROQ_ANTILAG2=1: Anti-Lag 2 on (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,null);
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,"1");
        Need(tuned(intel) == "on" && tuned(amd) == "off","COROQ_XELL=1: XeLL on (" + cards() + ")");
        var armedArc = tuning(intel);
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,null);
        Environment.SetEnvironmentVariable(LowLatency.ProfileSwitch,"1");
        Need(tuned(amd) == "on" && tuned(intel) == "on","the lever at 1: both on (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,"0");
        Need(tuned(intel) == "off" && tuned(amd) == "on","the lever at 1, COROQ_XELL=0: its own switch first (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,null);
        Environment.SetEnvironmentVariable(LowLatency.ProfileSwitch,"0");
        Need(tuned(amd) == "off" && tuned(intel) == "off" && tuned(nvidia) == "on","the lever at 0: both off, Reflex on (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.ProfileSwitch,null);
        var arc = tuning(intel); var rx = tuning(amd);
        Func<Tuning,string> ps5pro = t => GraphicsPresets.Block(GraphicsPresets.Find("ps5pro"),GraphicsSettings.Defaults(),new PresetPc { Tuned = t, Lines = 1440 })["reflex"] as string;
        Need(ps5pro(arc) == "off" && ps5pro(rx) == "off" && ps5pro(armedArc) == "on","PS5 Pro: off on request, XeLL on once set up");
        var game = new GameEntry { console = arc.Console }; var prefs = new Preferences { console = arc.Console };
        var file = GraphicsSettings.Defaults(); file.Reflex = "off";
        Need(!Optimizer.Diff(arc,file,game,prefs,false).Any(c => c.Key == "reflex")
            && !Optimizer.Diff(rx,file,new GameEntry { console = rx.Console },new Preferences { console = rx.Console },false).Any(c => c.Key == "reflex"),
            "on request: never counted by the recommendation");
        Need(Optimizer.Diff(armedArc,file,new GameEntry { console = armedArc.Console },new Preferences { console = armedArc.Console },false)
            .Any(c => c.Key == "reflex" && (string)c.Picked == "on"),"Intel with COROQ_XELL=1: XeLL off is a difference from the recommendation");

        Func<Gpu,string,string> cli = (gpu,value) => CliPlanner.StaticLock(Pc(gpu),"series-x")("reflex",value);
        Need(LowLatency.NoBoostRefusal == "AMD Anti-Lag 2 has no Boost" && cli(amd,"on") == null && cli(amd,"off") == null && cli(amd,"boost") == LowLatency.NoBoostRefusal,
            "AMD: On taken, Boost refused (" + cli(amd,"boost") + ")");
        Need(LowLatency.XellNoBoostRefusal == "Intel XeLL has no Boost" && cli(intel,"on") == null && cli(intel,"off") == null && cli(intel,"boost") == LowLatency.XellNoBoostRefusal,
            "Intel: On taken, Boost refused (" + cli(intel,"boost") + ")");
        Need(cli(nvidia,"boost") == null && cli(nvidia,"on") == null,"NVIDIA: every level");
        Need(LowLatency.Refusal(0x1414,"on") == LowLatency.NvidiaRefusal && cli(Card("Microsoft Basic Render Driver",0x1414,0),"off") == null,"another maker: Off alone");

        Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch," 0 ");
        Need(!LowLatency.OneRow && LowLatency.Maker(LowLatency.OneRow,amd,null) == null && LowLatency.Maker(LowLatency.OneRow,intel,Caps(Xell,true,null,null,null,null)) == null,
            "the switch at 0: no maker's row");
        Need(tuned(nvidia) == "on" && tuned(amd) == "off" && tuned(intel) == "off" && !LowLatency.ArmedByDefault(intel),"the switch at 0: test.43's table (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,"1");
        Need(tuned(intel) == "off" && !LowLatency.ArmedByDefault(intel),"the switch at 0, COROQ_XELL=1: no XeLL alone, as test.43 (" + cards() + ")");
        Environment.SetEnvironmentVariable(LowLatency.XellSwitch,null);
        Need(cli(amd,"on") == LowLatency.NvidiaRefusal && cli(intel,"boost") == LowLatency.NvidiaRefusal && cli(amd,"off") == null && LowLatency.NvidiaRefusal == "NVIDIA Reflex needs an NVIDIA card",
            "the switch at 0: test.43's CLI");
        vars = new StringDictionary(); vars[LowLatency.OneRowSwitch] = "0";
        LowLatency.ApplyLaunch(vars,amd,true);
        Need(!vars.ContainsKey(LowLatency.AntiLagSwitch),"the switch at 0: nothing set at the engine's start");
        Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,null);
        OwnWaitBody(amd,intel,tuned);
    }
}

internal sealed partial class Shell {
    internal static void LowLatency44WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("lowLatency44 (window): " + what); };
        LowLatency44Checks.Clean(() => {
            const string id = "reflex";
            foreach (string code in new[]{"en","fr","pl","zh-CN"}) {
                var shell = SettingsWindow(home,code);
                string reflexName = GameMenu.Label(Setting(id),code,false), amdName = shell.M("menu.antilag"), intelName = shell.M("menu.xell");
                string xellNote = shell.M("menu.xell.with_xess"), noBoost = shell.M("menu.latency.no_boost"), next = shell.M("menu.status.next"), changed = shell.M("menu.status.pending");
                string off = shell.M("off"), on = shell.M("on"), kept = shell.M("menu.latency.with_fg");
                Func<string,bool,GraphicsSettings> settings = (reflex,antiLag) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = "fsr"; g.FrameGeneration = "off"; g.Reflex = reflex;
                    if (!antiLag) g.AntiLag = false;
                    return g;
                };
                Action<string,int,long,Dictionary<string,object>,GraphicsSettings> build = (name,vendor,gib,caps,g) => {
                    shell.hardware = Hardware.Sample();
                    var gpu = shell.hardware.gpus[0]; gpu.name = name; gpu.vendor = vendor; gpu.vram = gib << 30;
                    shell.demoCapabilities = caps; shell.demoGraphics = g;
                };
                Action<Dictionary<string,object>,GraphicsSettings> amd = (caps,g) => build("AMD Radeon RX 9070 XT",0x1002,16,caps,g), intel = (caps,g) => build("Intel Arc B580",0x8086,12,caps,g);
                Func<SettingRow> row = () => shell.RowNow(id);
                Func<string,int> named = name => shell.RowsShown(PlaceOf(id).Page.Id).Count(r => shell.pane.Rows[r].Now.Label == name);
                Func<string> rows = () => String.Join(" | ",shell.pane.Rows.Values.Select(r => r.Now.Label));
                Func<string,bool> says = words => shell.RowSaid(id).Contains(words);

                amd(null,settings("on",false));
                need(named(amdName) == 1 && named(reflexName) == 0 && row().Label == amdName && shell.RowNow(AntiLagRow) == null,
                    code + ": AMD: one row, AMD Anti-Lag 2's, no NVIDIA Reflex nor test.43's switch (" + rows() + ")");
                need(says(shell.M("menu.antilag.help")) && row().Labels.SequenceEqual(new[]{off,on}) && row().At == 0 && row().Free,
                    code + ": AMD before any game: its help, free, Off until asked (" + row().Value + ")");
                need(says(noBoost),code + ": AMD: Boost left out, its reason in the help (" + String.Join(" | ",shell.RowSaid(id)) + ")");
                need(row().When == SettingRow.Next && says(shell.M("menu.when.launch")),code + ": AMD before any game: at the next launch, as in F10 (" + String.Join(" | ",shell.RowSaid(id)) + ")");
                shell.RowPick(id,on);
                need(shell.demoGraphics.Reflex == "on" && shell.demoGraphics.VendorLatency && Equals(shell.demoGraphics.Field("vendor_latency"),true)
                    && shell.demoGraphics.AntiLag && Equals(shell.demoGraphics.Field("anti_lag"),true),code + ": AMD: On picked writes reflex, vendor_latency and anti_lag");
                need(row().At == 1 && row().Free,code + ": AMD: On shown once asked");
                need(shell.LatencyWords(shell.demoGraphics) == amdName,code + ": AMD: the presets name Anti-Lag 2 once asked");
                shell.RowPick(id,off);
                need(shell.demoGraphics.Reflex == "off" && !shell.demoGraphics.VendorLatency && shell.demoGraphics.Field("vendor_latency") == null,
                    code + ": AMD: Off picked writes reflex off and vendor_latency off");
                need(shell.LatencyWords(shell.demoGraphics) == null && shell.LatencyWords(settings("on",true)) == null,code + ": AMD: no preset names a low latency that is off");
                Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,"1");
                amd(null,settings("on",true));
                need(row().Free && row().At == 1,code + ": AMD, COROQ_ANTILAG2=1: the file's On");
                Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,"0");
                amd(null,settings("on",true));
                string forced = GameMenu.Format(shell.M("menu.status.forced"),"COROQ_ANTILAG2=0");
                need(!row().Free && row().Lock == forced && says(forced),code + ": AMD, COROQ_ANTILAG2=0: locked");
                Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,null);
                amd(LowLatency44Checks.Caps(LowLatency.AntiLag,true,null,null,null,"failed"),settings("on",true));
                string failed = shell.M("menu.antilag.failed");
                need(!row().Free && row().Lock == failed && says(failed),code + ": AMD after a game whose SDK failed: locked, " + failed);
                amd(LowLatency44Checks.Caps(LowLatency.AntiLag,true,null,null,null,"on"),settings("on",true));
                need(row().Free && says(shell.M("menu.antilag.sample")) && says(on),code + ": AMD after a game that ran it: free, its sample");
                shell.playing = true; shell.playGame = shell.current;
                try {
                    amd(LowLatency44Checks.NotAsked(LowLatency.AntiLag),settings("on",true));
                    shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
                    need(row().Free && row().At == 0 && says(next) && !says(changed) && !shell.RowWaits(id),code + ": AMD during a game without it: free, " + next);
                    shell.RowPick(id,on);
                    need(shell.demoGraphics.VendorLatency && row().At == 1 && says(changed) && shell.RowWaits(id),code + ": AMD during a game, On picked: " + changed);
                } finally { shell.playing = false; shell.playGame = null; shell.launchedNext = null; }
                amd(LowLatency44Checks.NotAsked(LowLatency.AntiLag),settings("on",true));
                need(!says(next) && !shell.RowWaits(id),code + ": AMD after that game: no note");
                var sweep = shell.CliSweepLock(GameMenu.Find(id),GraphicsSettings.Defaults(),"series-x");
                need(sweep("on") == null && sweep("off") == null && sweep("boost") == LowLatency.NoBoostRefusal,code + ": AMD: the CLI's sweep takes Off and On, not Boost");
                var xess = settings("on",true); xess.FrameGenerator = "xess"; xess.FrameGeneration = "2x";
                amd(null,xess);
                need(says(xellNote) && !says(kept),code + ": AMD while XeSS generates: XeLL named under Anti-Lag 2");
                var fsr = settings("off",true); fsr.FrameGenerator = "fsr"; fsr.FrameGeneration = "2x";
                amd(null,fsr);
                need(row().At == 0 && row().Free && says(kept) && !says(xellNote),code + ": AMD while FSR generates: the engine's own named under Anti-Lag 2, Off as it was");
                Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,"0");
                need(!says(kept),code + ": AMD, " + LowLatency.OwnWaitSwitch + "=0: not named");
                Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,null);
                Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,"0");
                need(!row().Free && says(kept),code + ": AMD, COROQ_ANTILAG2=0 while FSR generates: named under the locked row");
                Environment.SetEnvironmentVariable(LowLatency.AntiLagSwitch,null);
                string tearing = shell.T("displayTearing"), paces = GameMenu.Format(shell.M("fg.amd_driver_paces"),tearing);
                Func<bool> told = () => shell.RowSaid("frame_generation").Contains(paces);
                need(tearing == shell.M("menu.tearing") && paces.Contains(tearing) && paces.Contains("26.10.1") && !paces.Contains("{"),code + ": what the AMD driver needs (" + paces + ")");
                need(!told(),code + ": RX 9000 while FSR generates: Coroq presents, nothing said of the driver");
                Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,"1");
                need(told(),code + ": RX 9000, " + FrameGen.AmdSwapChain + "=1 while FSR generates: what the AMD driver needs to pace the pictures");
                shell.demoGraphics.FrameWarp = true;
                need(!told(),code + ": RX 9000 with Frame Warp: the engine presents, nothing said of the driver");
                shell.demoGraphics.FrameWarp = false; shell.demoGraphics.FrameGenerator = "xess";
                need(!told(),code + ": RX 9000 while XeSS generates: nothing said of the driver");
                shell.demoGraphics.FrameGenerator = null;
                need(told(),code + ": RX 9000, Auto generates with FSR: said");
                Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,"0");
                need(!told(),code + ": RX 9000, " + FrameGen.AmdSwapChain + "=0: nothing said of the driver");
                Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,"1");
                shell.hardware.gpus[0].name = "AMD Radeon RX 7800 XT";
                need(!told(),code + ": RX 7000: nothing said of the driver");
                Environment.SetEnvironmentVariable(FrameGen.AmdSwapChain,null);
                shell.hardware.gpus[0].name = "AMD Radeon RX 9070 XT"; shell.demoGraphics.FrameGenerator = "fsr";
                shell.RowPick(id,on);
                need(row().At == 1 && !says(kept),code + ": AMD, Anti-Lag 2 on while FSR generates: Anti-Lag 2 alone");
                shell.RowPick(id,off); shell.demoGraphics.FrameGeneration = "off";
                need(row().At == 0 && !says(kept) && !told(),code + ": AMD, generation off: nothing more said");

                intel(null,settings("on",true));
                need(named(intelName) == 1 && named(reflexName) == 0 && named(amdName) == 0 && row().Label == intelName,code + ": Intel: one row, Intel XeLL's (" + rows() + ")");
                need(says(shell.M("menu.xell.help")) && row().Labels.SequenceEqual(new[]{off,on}) && row().Free && row().At == 0,
                    code + ": Intel before any game: its help, free, Off until asked, no Boost");
                shell.RowPick(id,on);
                need(shell.demoGraphics.Reflex == "on" && shell.demoGraphics.VendorLatency && row().At == 1,code + ": Intel: On written and shown");
                need(shell.LatencyWords(shell.demoGraphics) == intelName,code + ": Intel: the presets name XeLL (" + shell.LatencyWords(shell.demoGraphics) + ")");
                sweep = shell.CliSweepLock(GameMenu.Find(id),GraphicsSettings.Defaults(),"series-x");
                need(sweep("on") == null && sweep("boost") == LowLatency.XellNoBoostRefusal,code + ": Intel: the CLI's sweep takes Off and On, not Boost");
                intel(null,xess);
                need(row().Label == intelName && row().At == 1 && !says(xellNote),code + ": Intel while XeSS generates: its own row, On as in the game, no note");
                shell.demoGraphics.FrameGeneration = "off";
                need(row().At == 1 && !says(xellNote),code + ": Intel, XeSS chosen and generation off: On, as in the game");
                shell.demoGraphics.FrameGenerator = null;
                need(row().At == 0 && !says(xellNote),code + ": Intel, generation off, its generator on Auto: Off until asked");
                shell.demoGraphics.FrameGeneration = "2x";
                need(row().At == 1 && !says(xellNote) && !says(kept),code + ": Intel, Auto generates with XeSS: On");
                shell.RowPick(id,off);
                need(row().At == 0 && shell.demoGraphics.Reflex == "off" && says(xellNote),code + ": Intel, Off picked while XeSS generates: XeLL named, the game keeps it on");
                Environment.SetEnvironmentVariable(FrameGen.ArcXess,"0");
                intel(null,settings("on",true)); shell.demoGraphics.FrameGeneration = "2x";
                need(row().At == 0 && !says(xellNote) && says(kept),code + ": Intel, " + FrameGen.ArcXess + "=0: FSR generates, Off until asked, the engine's own named");
                Environment.SetEnvironmentVariable(FrameGen.ArcXess,null);
                intel(LowLatency44Checks.Caps(LowLatency.Xell,true,null,null,"no runtime",null),settings("on",true));
                string noRuntime = shell.T("fgNotOffered") + " (no runtime)";
                need(!row().Free && row().Lock == noRuntime && says(noRuntime),code + ": Intel after a game that refused XeLL: locked with the engine's reason");
                Environment.SetEnvironmentVariable(LowLatency.XellSwitch,"0");
                intel(null,settings("on",true));
                forced = GameMenu.Format(shell.M("menu.status.forced"),"COROQ_XELL=0");
                need(!row().Free && row().Lock == forced && says(forced),code + ": Intel, COROQ_XELL=0: locked");
                Environment.SetEnvironmentVariable(LowLatency.XellSwitch,null);

                var dlss = settings("on",true); dlss.Upscaler = "dlss";
                build("NVIDIA GeForce RTX 4070",0x10de,12,null,dlss);
                need(named(reflexName) == 1 && named(amdName) == 0 && named(intelName) == 0 && row().Free && row().Value == on,
                    code + ": NVIDIA: Reflex's row, free, the file's On (" + rows() + ")");
                need(shell.LatencyWords(dlss) == reflexName,code + ": NVIDIA: the presets name Reflex (" + shell.LatencyWords(dlss) + ")");
                shell.demoGraphics.FrameGeneration = "2x";
                need(says(shell.M("menu.reflex.with_fg")) && !says(kept),code + ": NVIDIA while DLSS generates: Reflex named");
                shell.demoGraphics.FrameGeneration = "off";

                Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,"0");
                amd(null,settings("on",true));
                var lag = shell.RowNow(AntiLagRow);
                need(row() == null && named(reflexName) == 0 && named(amdName) == 1 && lag != null && lag.Label == amdName && lag.Kind == RowKind.Switch,
                    code + ": " + LowLatency.OneRowSwitch + "=0: test.43's switch on AMD, Reflex hidden (" + rows() + ")");
                intel(null,settings("on",true));
                need(row() == null && named(reflexName) == 0 && named(intelName) == 0 && shell.LatencyWords(shell.demoGraphics) == null,
                    code + ": " + LowLatency.OneRowSwitch + "=0: no latency row on Intel (" + rows() + ")");
                Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,null);

                Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,"1");
                string ownRow = shell.M("menu.latency"), coroq = LowLatency.OwnName;
                foreach (var one in new[]{ new { Build = amd, Name = amdName, Lifts = true }, new { Build = intel, Name = intelName, Lifts = false } }) {
                    string card = code + ": " + one.Name + " beside the engine's own: ";
                    one.Build(null,settings("on",false));
                    need(named(ownRow) == 1 && named(one.Name) == 0 && row().Labels.SequenceEqual(new[]{off,coroq,one.Name}) && row().Kind == RowKind.Drop && row().Free && row().At == 1 && row().Rest == 1,
                        card + "one row of three names, the engine's own in force (" + rows() + ": " + String.Join(", ",row().Labels) + ")");
                    shell.demoGraphics.FrameGeneration = "2x"; shell.demoGraphics.FrameGenerator = "fsr";
                    need(row().At == 1 && !says(kept),card + "while FSR generates: the row names it already");
                    shell.RowPick(id,off);
                    need(row().At == 0 && says(kept),card + "Off while FSR generates: named");
                    one.Build(null,settings("on",false));
                    need(says(shell.M("menu.latency.help")) && says(shell.M("menu.when.live")) && row().When == SettingRow.Live && shell.LatencyWords(shell.demoGraphics) == ownRow,
                        card + "its help, at once, named by the presets (" + String.Join(" | ",shell.RowSaid(id)) + ")");
                    shell.playing = true; shell.playGame = shell.current;
                    try {
                        shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
                        shell.RowPick(id,one.Name);
                        need(shell.demoGraphics.Reflex == "on" && shell.demoGraphics.VendorLatency && shell.demoGraphics.AntiLag == one.Lifts && row().At == 2 && row().When == SettingRow.Next && shell.RowWaits(id),
                            card + "the maker's picked during a game waits for the next launch");
                        shell.RowPick(id,off);
                        need(shell.demoGraphics.Reflex == "off" && !shell.demoGraphics.VendorLatency && row().At == 0 && row().When == SettingRow.Live && !shell.RowWaits(id),card + "Off picked: at once");
                        shell.RowPick(id,coroq);
                        need(shell.demoGraphics.Reflex == "on" && !shell.demoGraphics.VendorLatency && row().At == 1 && row().When == SettingRow.Live && !shell.RowWaits(id),card + "the engine's own picked: at once");
                        shell.RowPick(id,one.Name);
                        shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
                        need(row().At == 2 && row().When == SettingRow.Live && !shell.RowWaits(id),card + "a game that started with the maker's: no mark");
                        shell.RowPick(id,off);
                        need(row().At == 0 && !shell.RowWaits(id),card + "Off in that game: at once");
                        shell.RowPick(id,coroq);
                        need(row().At == 1 && row().When == SettingRow.Next && shell.RowWaits(id),card + "the engine's own in that game: at the next launch");
                    } finally { shell.playing = false; shell.playGame = null; shell.launchedNext = null; }
                    string variable = one.Lifts ? LowLatency.AntiLagSwitch : LowLatency.XellSwitch;
                    Func<string,string> by = value => GameMenu.Format(shell.M("menu.status.forced"),variable + "=" + value);
                    foreach (string value in new[]{"0","1"}) {
                        Environment.SetEnvironmentVariable(variable,value);
                        one.Build(null,settings("on",true)); shell.demoGraphics.VendorLatency = true;
                        need(row().Free && row().At == (value == "0" ? 1 : 2) && row().Off[value == "0" ? 2 : 1] == by(value) && row().Off[value == "0" ? 1 : 2] == null,card + variable + "=" + value + ": the other one refused");
                        Environment.SetEnvironmentVariable(variable,null);
                    }
                }
                amd(LowLatency44Checks.Caps(LowLatency.AntiLag,true,null,null,null,"failed"),settings("on",true)); shell.demoGraphics.VendorLatency = true;
                need(row().Free && row().At == 2 && row().Off[2] == failed && says(failed),code + ": Anti-Lag 2 failed in the last game: its choice refused, the row free");
                build("NVIDIA GeForce RTX 4070",0x10de,12,null,dlss);
                need(named(reflexName) == 1 && named(ownRow) == 0,code + ": NVIDIA keeps Reflex's row (" + rows() + ")");
                Environment.SetEnvironmentVariable(LowLatency.OwnWaitSwitch,null);
            }
        });
        Console.WriteLine("lowLatency44 (window): AMD Anti-Lag 2's row on an AMD card (free, Off until asked, On writing reflex, vendor_latency and anti_lag, Off both off,"
            + " no Boost with its reason, COROQ_ANTILAG2 at 1 and 0, the SDK's failure and sample, the next launch during a game without it), Intel XeLL's on an Intel card (free,"
            + " On written, no Boost, a game's refusal and COROQ_XELL=0), Reflex's on NVIDIA; XeLL named on AMD while XeSS generates, the engine's own while FSR does; the presets' line and the CLI; " + LowLatency.OneRowSwitch + "=0"
            + " test.43's switch on AMD and no row on Intel; the engine's own beside the maker's with " + LowLatency.OwnWaitSwitch + "=1; English, French, Polish and Chinese");
    }
}
}
