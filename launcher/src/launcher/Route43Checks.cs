// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static class Route43Checks {
    static string Accepted(FrameGen f) { return String.Join(",",f.Accepts["dlss"].OrderBy(c => FrameGen.Multiplier(c)).ToArray()); }
    static Gpu Card(string name,int vendor) { return new Gpu { name = name, vendor = vendor, vram = 24L << 30 }; }

    internal static Dictionary<string,object> RanAt2x() {
        var caps = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","on",null));
        ((Dictionary<string,object>)caps["card"])["video_memory_mb"] = 24576;
        var route = (Dictionary<string,object>)caps[DlssFgRtx2030.Field];
        route["most"] = "2x"; route["said"] = "2x";
        var dlss = (Dictionary<string,object>)((Dictionary<string,object>)((Dictionary<string,object>)caps["frame_generation"])["generators"])["dlss"];
        dlss["most"] = "2x";
        foreach (var pair in (Dictionary<string,object>)dlss["multipliers"]) {
            var m = (Dictionary<string,object>)pair.Value;
            bool two = pair.Key == "2x";
            m["accepted"] = two; m["reason"] = two ? null : "DLSS offers at most 2x on this card";
        }
        return caps;
    }
    internal static Dictionary<string,object> LetGo(string why) {
        var caps = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","off",null));
        ((Dictionary<string,object>)caps["card"])["video_memory_mb"] = 24576;
        ((Dictionary<string,object>)caps[DlssFgRtx2030.Field])["reason_id"] = why;
        return caps;
    }
    static FrameGen Next(Gpu gpu,Dictionary<string,object> caps,bool on,bool early,string bound = "4x",bool thirdParty = false) {
        var f = caps == null ? FrameGen.For(gpu,true,null) : FrameGen.From(caps);
        if (caps != null && !f.Available["fsr"] && !f.EngineReason.ContainsKey("fsr")) { f.Available["fsr"] = true; f.Accepts["fsr"].Add("2x"); }
        f.MfgNext(true,true);
        f.RouteNext(on,true,thirdParty,early,bound);
        f.XessNext(true); f.XefgNext(false,null);
        return f;
    }

    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("routeOffer43: " + what); };
        Gpu rtx3090 = Card("NVIDIA GeForce RTX 3090",0x10de), rtx2080 = Card("NVIDIA GeForce RTX 2080 Ti",0x10de);
        var beyond = new[]{"5x","6x","8x"};

        string before = Environment.GetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch);
        try {
            foreach (string value in new[]{null,"","1","yes"}) {
                Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,value);
                need(DlssFgRtx2030.OfferEarly,"the switch " + (value ?? "unset") + ": on");
            }
            Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,"0");
            need(!DlssFgRtx2030.OfferEarly,"the switch at 0: off");
            var off = FrameGen.From(RanAt2x()); off.RouteNext(true,true);
            need(off.RouteOn && off.RouteBound == null && Accepted(off) == "2x","the switch at 0: test.42's x2 alone (" + Accepted(off) + ")");
            Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,null);
            var on = FrameGen.From(RanAt2x()); on.RouteNext(true,true);
            need(on.RouteOn && on.RouteBound == "4x" && Accepted(on) == "2x,3x,4x","by default: x2 to x4 (" + Accepted(on) + ")");
        } finally { Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,before); }
        need(DlssFgRtx2030.OfferEarlySwitch == "COROQ_ROUTE_OFFER_EARLY" && DlssFgRtx2030.MfgVariable == "COROQ_DLSS_ROUTE_MFG","the variables' names");
        need(DlssFgRtx2030.Bound(null) == "4x" && DlssFgRtx2030.Bound("1") == "4x" && DlssFgRtx2030.Bound(" 0 ") == "2x","the route's bound: x4, x2 where the engine's variable says 0");

        var f = Next(rtx3090,RanAt2x(),true,false);
        need(f.RouteOn && Accepted(f) == "2x" && f.Locked("3x","dlss") == "fgNotOffered" && f.Locked("4x","dlss") == "fgNotOffered","test.42 after x2: the report's lock (" + Accepted(f) + ")");

        var cases = new List<Tuple<string,Gpu,Dictionary<string,object>>> {
            Tuple.Create("after a game at x2",rtx3090,RanAt2x()),
            Tuple.Create("before any game",rtx3090,(Dictionary<string,object>)null),
            Tuple.Create("before any game, an RTX 20",rtx2080,(Dictionary<string,object>)null),
            Tuple.Create("after a game with it off",rtx3090,Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","off",null))),
            Tuple.Create("after a game at x4",rtx3090,Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","on",null))),
        };
        var notAsked = Fg42Checks.RouteNotAsked(null); ((Dictionary<string,object>)notAsked[DlssFgRtx2030.Field])["state"] = "off"; ((Dictionary<string,object>)notAsked[DlssFgRtx2030.Field])["reason_id"] = "not_asked";
        cases.Add(Tuple.Create("after a game that never asked",rtx3090,notAsked));
        foreach (var c in cases) {
            f = Next(c.Item2,c.Item3,true,true);
            string at = c.Item1 + ": ";
            need(f.RouteOn && f.RouteBound == "4x" && f.Dlss && Accepted(f) == "2x,3x,4x",at + "DLSS x2 to x4 (" + Accepted(f) + ")");
            foreach (string m in new[]{"2x","3x","4x"})
                need(f.Locked(m,"dlss") == null && f.Locked(m,null) == null && f.Generator(m,null) == "dlss" && f.ExperimentalOn(m,null),at + m + " by DLSS, experimental");
            foreach (string m in beyond) need(f.Locked(m,"dlss") == "fgRouteBound" && f.Locked(m,null) == "fgRouteBound",at + m + ": the route's bound (" + f.Locked(m,"dlss") + ")");
            need(f.Locked("dynamic","dlss") == "fgRouteNoDynamic",at + "dynamic: the route's reason");
            need(FrameGen.Choices.All(m => f.Locked(m,"dlss") != "fgNotOffered" && f.Locked(m,"dlss") != "fgNeedsRtx50"),at + "never \"not offered by this card\" nor an RTX 50's reason");
            need(!f.Fsr && f.Locked("2x","fsr") == "fgFsrRoute" && !f.NoDlssOnRtx && !f.RouteOff,at + "FSR refused while the route holds");
            need(f.Locked("3x","xess") == "fgXefgTurnOn" && f.Accepts["xess"].SetEquals(new[]{"2x"}),at + "XeSS as before");
        }

        foreach (var c in cases) {
            f = Next(c.Item2,c.Item3,false,true);
            string at = c.Item1 + ", the option off: ";
            need(!f.RouteOn && f.RouteOff && !f.Dlss && f.Accepts["dlss"].Count == 0 && f.NoDlssOnRtx && f.NoDlssKey == "fgRouteOff",at + "DLSS not there");
            need(FrameGen.Choices.Where(m => m != "off").All(m => f.Locked(m,"dlss") == "fgRouteOff"),at + "each multiplier says to turn it on");
            need(f.Fsr && f.Accepts["fsr"].SetEquals(new[]{"2x"}) && f.Generator("2x",null) == "fsr" && f.Locked("2x",null) == null && f.RunsFsr2("2x",null),at + "FSR x2");
        }
        var guard = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","off",null));
        ((Dictionary<string,object>)guard[DlssFgRtx2030.Field])["reason_id"] = "off_after_failed_start";
        f = Next(rtx3090,guard,false,true);
        need(f.RouteOff && f.Locked("3x","dlss") == "fgRouteOff","the guard's mark: turn it on");
        f = Next(rtx3090,guard,true,true);
        need(f.RouteOn && Accepted(f) == "2x,3x,4x","the guard's mark, turned on again: x2 to x4");

        foreach (string why in new[]{"fg_off_at_start","fsr_chosen","xess_chosen","frame_warp"}) {
            f = Next(rtx3090,LetGo(why),true,true);
            need(f.RouteOn && f.RouteBound == "4x" && f.Dlss && Accepted(f) == "2x,3x,4x" && !f.NoDlssOnRtx,why + ": DLSS x2 to x4 for the next start (" + Accepted(f) + ")");
            foreach (string m in new[]{"2x","3x","4x"})
                need(f.Locked(m,"dlss") == null && f.Locked(m,null) == null && f.Generator(m,null) == "dlss" && f.ExperimentalOn(m,null),why + ": " + m + " by DLSS, experimental");
            need(f.Fsr && f.Locked("2x","fsr") == null && f.Locked("3x","fsr") == "fgFsrOne",why + ": FSR x2 still offered (" + f.Locked("2x","fsr") + ")");
            f = Next(rtx3090,LetGo(why),false,true);
            need(!f.RouteOn && f.RouteOff && !f.Dlss && f.Locked("3x","dlss") == "fgRouteOff" && f.RunsFsr2("2x",null),why + ", the option off: turn it on, FSR x2");
        }
        foreach (var c in cases.Concat(new[]{Tuple.Create("after a game with Frame Warp",rtx3090,LetGo("frame_warp"))})) {
            f = Next(c.Item2,c.Item3,false,true); f.WarpNext(true);
            string at = c.Item1 + ", Frame Warp on: ";
            need(!f.RouteOn && !f.RouteOff && !f.Dlss && FrameGen.Choices.Where(m => m != "off").All(m => f.Locked(m,"dlss") == FrameGen.WarpKey),at + "DLSS not taken, for that reason");
            need(f.Generator("2x",null) == "fsr" && f.Locked("2x",null) == null && f.RunsFsr2("2x",null) && f.Locked("3x",null) == "fgFsrOne" && !f.ExperimentalOn("2x",null),at + "FSR x2 alone");
            f = Next(c.Item2,c.Item3,false,true); f.WarpNext(false);
            need(f.RouteOff && f.Locked("2x","dlss") == "fgRouteOff",at + "the option off is said first");
        }

        foreach (string why in new[]{"sr_failed","streamline_refused","unlocker_files_missing"}) {
            var failed = Files.Json.Deserialize<Dictionary<string,object>>(Demo.RouteCapabilities("rtx30","failed",why));
            f = Next(rtx3090,failed,true,true);
            need(!f.RouteOn && !f.RouteOff && !f.Dlss && f.Locked("2x","dlss") == "fgNoDlssStreamline" && f.Fsr && f.Generator("2x",null) == "fsr",why + ": test.42's word");
        }
        f = Next(rtx3090,null,true,true,"4x",true);
        need(!f.RouteOn && !f.RouteOff && !f.Dlss && f.Locked("2x","dlss") == "fgNoDlssStreamline","a third-party package: not taken");
        f = Next(rtx3090,RanAt2x(),true,true,"2x");
        need(f.RouteOn && Accepted(f) == "2x" && f.Locked("3x","dlss") == "fgNotOffered" && f.Locked("6x","dlss") == "fgNotOffered","the developers' x2: x2 alone");
        f = FrameGen.For(rtx3090,true,null); f.DlssNeedsHags = true; f.RouteNext(true,true,false,true,"4x");
        need(f.RouteOn && Accepted(f) == "2x,3x,4x" && f.Locked("2x","dlss") == "fgNeedsHags" && f.Locked("4x","dlss") == "fgNeedsHags","the scheduler off: x2 to x4 wait for it");

        foreach (var other in new[]{Card("NVIDIA GeForce RTX 4070",0x10de),Card("NVIDIA GeForce RTX 5070",0x10de),Card("AMD Radeon RX 7900 XTX",0x1002),
                Card("Intel Arc B580",0x8086),Card("NVIDIA GeForce GTX 1660",0x10de)}) {
            var a = Next(other,null,true,true); var b = Next(other,null,true,false);
            need(!a.RouteOn && !a.RouteOff && FrameGen.Asked.All(g => a.Accepts[g].SetEquals(b.Accepts[g]) && a.Available[g] == b.Available[g])
                && FrameGen.Choices.All(m => a.Locked(m,null) == b.Locked(m,null) && a.Locked(m,"dlss") == b.Locked(m,"dlss")),other.name + ": untouched");
        }

        var en = new Locale("en");
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            string bound = l.T("fgRouteBound"), noDynamic = l.T("fgRouteNoDynamic"), name = GameMenu.Tr(code,DlssFgRtx2030.MenuKey), turn = l.T("fgRouteOff"),
                down = l.T("fgRouteStepDown");
            need(l.Strings.ContainsKey("fgRouteBound") && l.Strings.ContainsKey("fgRouteNoDynamic") && l.Strings.ContainsKey("fgRouteOff") && l.Strings.ContainsKey("fgRouteStepDown"),code + ": the keys");
            need(bound.Contains("DLSS") && bound.Contains("×4") && bound.Length <= 80,code + ": the bound (" + bound + ")");
            need(noDynamic.Contains("DLSS") && noDynamic.Length <= 90,code + ": dynamic (" + noDynamic + ")");
            need(turn.IndexOf('{') < 0 && turn.Contains(name) && turn.Contains("×2") && turn.Contains("×4") && turn.Length - name.Length <= 60,code + ": turn it on (" + turn + ")");
            need(down.Contains("×2") && down.Contains("F10") && down.Contains("Streamline") && down.Length <= 140,code + ": the step down (" + down + ")");
            need(l.Strings.ContainsKey(FrameGen.WarpKey) && l.T(FrameGen.WarpKey).Contains("Frame Warp") && l.T(FrameGen.WarpKey).Length <= 60,code + ": Frame Warp's reason (" + l.T(FrameGen.WarpKey) + ")");
            need(code == "en" || (bound != en.T("fgRouteBound") && noDynamic != en.T("fgRouteNoDynamic") && down != en.T("fgRouteStepDown")),code + ": its own words");
            foreach (string words in new[]{bound,noDynamic,turn,down})
                need(words.IndexOf("://",StringComparison.Ordinal) < 0 && words.IndexOf('\n') < 0 && words.IndexOf("dashdogy",StringComparison.OrdinalIgnoreCase) < 0
                    && words.IndexOf("Coroq",StringComparison.Ordinal) < 0,code + ": no link, no author, no product name (" + words + ")");
        }
        Console.WriteLine("routeOffer43: on an RTX 20 or 30 with the route on, DLSS x2 to x4 before any game and after one at x2 (test.42: x3 and x4 not offered), beyond x4 and"
            + " dynamic the route's reason, the option off a reason to turn it on; a game that let it go, a third-party package, the developers' x2 as before; other cards"
            + " untouched; COROQ_ROUTE_OFFER_EARLY=0 gives test.42's offer; the words in " + Locale.Codes.Length + " languages");
    }
}

internal sealed partial class Shell {
    internal static void RouteOffer43WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("routeOffer43: " + what); };
        string switchBefore = Environment.GetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch);
        try {
            foreach (string code in new[]{"fr","en","ru"}) {
                var shell = SettingsWindow(home,code);
                Func<string,bool,GraphicsSettings> settings = (choice,on) => {
                    var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.FrameGeneration = choice; g.FrameGenerator = "dlss"; DlssFgRtx2030.Set(g,on); return g;
                };
                Action<Dictionary<string,object>,GraphicsSettings> rtx3090 = (caps,g) => shell.CardIs("NVIDIA GeForce RTX 3090",0x10de,24,caps,g);
                Func<string,bool> offered = label => shell.RowNow("frame_generation").Labels.Contains(label);
                Func<string,string> why = label => shell.RowRefuses("frame_generation",label) ?? "offered";
                Func<string,bool> says = key => shell.RowSaid("frame_generation").Contains(shell.T(key));
                Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,null);
                foreach (var caps in new[]{Route43Checks.RanAt2x(),null}) {
                    string at = code + (caps == null ? ", before any game: " : ", after a game at x2: ");
                    rtx3090(caps,settings("2x",true));
                    need(offered("×2") && offered("×3") && offered("×4") && says("fgExperimental"),at + "×2 to ×4 offered, experimental (×3: " + why("×3") + ")");
                    need(why("×6") == shell.T("fgRouteBound") && why("×8") == shell.T("fgRouteBound"),at + "×6 and ×8: the route's bound (" + why("×6") + ")");
                    need(why(shell.M("fg.dynamic")) == shell.T("fgRouteNoDynamic"),at + "dynamic: the route's reason (" + why(shell.M("fg.dynamic")) + ")");
                    need(new[]{"×2","×3","×4","×5","×6","×8"}.All(label => why(label) != shell.T("fgNotOffered") && why(label) != shell.T("fgNeedsRtx50")),
                        at + "no \"not offered by this card\" on the route");
                    need(!says("fgRouteStepDown"),at + "×2 chosen: no step down said");
                    rtx3090(caps,settings("4x",true));
                    need(shell.RowNow("frame_generation").Value == "×4" && says("fgRouteStepDown"),at + "×4 chosen, the step down said");
                    rtx3090(caps,settings("2x",false));
                    need(!offered("×3") && !offered("×4") && says("fgRouteOff") && !says("fgNoDlssStreamline"),at + "the option off: no ×3 nor ×4, the line that says to turn it on (" + why("×3") + ")");
                }
                foreach (string kept in new[]{"fg_off_at_start","fsr_chosen"}) {
                    rtx3090(Route43Checks.LetGo(kept),settings("2x",true));
                    need(offered("×2") && offered("×3") && offered("×4") && !says("fgNoDlssStreamline"),
                        code + ", " + kept + ": ×2 to ×4 offered for the next start (×3: " + why("×3") + ")");
                    need(shell.RowNow("frame_generator").Labels.Contains("FSR") && shell.RowNow("frame_generator").Free,code + ", " + kept + ": FSR still to choose");
                }
                Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,"0");
                rtx3090(Route43Checks.RanAt2x(),settings("2x",true));
                need(why("×3") == shell.T("fgNotOffered") && why("×4") == shell.T("fgNotOffered"),code + ", the switch at 0: not offered (" + why("×3") + ")");
                rtx3090(null,settings("2x",true));
                need(says("fgNoDlssStreamline") && !offered("×3"),code + ", the switch at 0: no DLSS before any game");
            }
        } finally { Environment.SetEnvironmentVariable(DlssFgRtx2030.OfferEarlySwitch,switchBefore); }
        Console.WriteLine("routeOffer43 (window): on an RTX 3090 after a game at x2 and before any game, ×2 to ×4 offered and experimental, ×6, ×8 and dynamic for the route's"
            + " reasons, the step down said at ×4; the option off, the line that says to turn it on; COROQ_ROUTE_OFFER_EARLY=0, not offered");
    }
}
}
