// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;

namespace Coroq {
internal static class LowLatency {
    internal const string OneRowSwitch = "COROQ_LATENCY_ONE_ROW";
    internal const string AntiLagSwitch = "COROQ_ANTILAG2";
    internal const string XellSwitch = "COROQ_XELL";
    internal const string ProfileSwitch = "COROQ_VENDOR_LATENCY_DEFAULT";
    internal const string OwnWaitSwitch = "COROQ_TICK_PACE", Own = "coroq", OwnName = "Indica";
    internal const string Reflex = "reflex", AntiLag = "anti_lag", Xell = "xell";
    internal const string NoBoostRefusal = "AMD Anti-Lag 2 has no Boost", XellNoBoostRefusal = "Intel XeLL has no Boost";
    internal const string NvidiaRefusal = "NVIDIA Reflex needs an NVIDIA card";

    internal static bool OneRow { get { return OneRowBy(Environment.GetEnvironmentVariable(OneRowSwitch)); } }
    internal static bool OneRowBy(string value) { return value == null || value.Trim() != "0"; }

    internal static bool? Asked(string value) {
        if (value == null) return null;
        switch (value.Trim().ToLowerInvariant()) {
            case "1": case "on": return true;
            case "0": case "off": return false;
            default: return null;
        }
    }

    internal static string RowOfVendor(int vendor) {
        switch (vendor) {
            case 0x10de: return Reflex;
            case 0x1002: return AntiLag;
            case 0x8086: return Xell;
            default: return null;
        }
    }

    internal static string Maker(bool oneRow,Gpu gpu,Dictionary<string,object> caps) {
        if (!oneRow) return null;
        string row = Block(caps).Get("row") as string;
        if (row == null && gpu != null) row = RowOfVendor(gpu.vendor);
        return row == AntiLag || row == Xell ? row : null;
    }

    internal static bool? OwnWaitForTests;
    static bool? OwnWait { get { return OwnWaitForTests ?? Asked(Environment.GetEnvironmentVariable(OwnWaitSwitch)); } }
    internal static bool Beside(string maker) { return (maker == AntiLag || maker == Xell) && OwnWait == true; }
    internal static bool WithGeneratedFrames { get { return OwnWait != false; } }
    internal static bool InPlaceOfReflex {
        get { return OwnWait ?? !"frames".Equals((Environment.GetEnvironmentVariable(OwnWaitSwitch) ?? "").Trim(),StringComparison.OrdinalIgnoreCase); }
    }

    internal static string NameKey(string maker) { return maker == Own ? "menu.latency" : maker == AntiLag ? "menu.antilag" : maker == Xell ? "menu.xell" : "panel.reflex"; }
    internal static string HelpKey(string maker) { return maker == AntiLag ? "menu.antilag.help" : maker == Xell ? "menu.xell.help" : "panel.help.reflex"; }
    internal static bool HasBoost(string maker) { return maker != AntiLag && maker != Xell; }

    internal sealed class Unarmed {
        internal string Assignment;
        internal bool OnRequest;
    }

    static string SwitchOf(string maker) { return maker == AntiLag ? AntiLagSwitch : XellSwitch; }

    internal static Unarmed UnarmedBy(string maker,string own,bool requested,string profile) {
        if (maker != AntiLag && maker != Xell) return null;
        bool? said = Asked(own);
        if (said == true) return null;
        if (said == false) return new Unarmed { Assignment = SwitchOf(maker) + "=0" };
        if (requested || Asked(profile) == true) return null;
        return new Unarmed { Assignment = SwitchOf(maker) + "=1", OnRequest = true };
    }

    internal static string Lock(string maker,Dictionary<string,object> caps,bool samples,Func<string,string> env,Func<string,string> m,Func<string,string> t) {
        if (maker != AntiLag && maker != Xell) return null;
        if (Asked(env(SwitchOf(maker))) == false) return GameMenu.Format(m("menu.status.forced"),SwitchOf(maker) + "=0");
        if (maker == Xell) {
            var block = Block(caps);
            string reason = block.Get("row") as string == Xell ? block.Get("reason") as string : null;
            return String.IsNullOrWhiteSpace(reason) ? null : EngineOffer.Why(block.Get("reason_id") as string,reason,t);
        }
        string state = samples ? EngineOffer.AntiLagState(caps,false) : null;
        return state == "unavailable" || state == "failed" ? Sample(maker,caps,samples,m) : null;
    }

    static bool? WaitsBy(string maker,Dictionary<string,object> caps) {
        var block = Block(caps);
        if (block == null || block.Get("row") as string != maker) return null;
        return Object.Equals(block.Get("armed"),false) && Object.Equals(block.Get("on_request"),true);
    }
    internal static bool Waits(string maker,Dictionary<string,object> caps,bool asked,Func<string,string> env) {
        if (maker != AntiLag && maker != Xell) return false;
        var next = UnarmedBy(maker,env(SwitchOf(maker)),asked,env(ProfileSwitch));
        return WaitsBy(maker,caps) ?? (next != null && next.OnRequest);
    }
    internal static string WaitNote(string maker,Dictionary<string,object> caps,bool asked,Func<string,string> m) {
        return WaitsBy(maker,caps) == true ? m(asked ? "menu.status.pending" : "menu.status.next") : null;
    }

    internal static string Sample(string maker,Dictionary<string,object> caps,bool samples,Func<string,string> m) {
        string state = maker == AntiLag && samples ? EngineOffer.AntiLagState(caps,false) : null;
        if (state == null || state == "bypassed") return null;
        return m(state == "on" || state == "off" ? state : state == "unavailable" ? "unknown" : "menu.antilag." + state);
    }

    internal static int Shown(string maker,string reflex,bool antiLag,bool asked,Func<string,string> env) {
        var next = UnarmedBy(maker,env(SwitchOf(maker)),asked,env(ProfileSwitch));
        if (next != null && next.OnRequest) return 0;
        if (maker == AntiLag && !antiLag) return 0;
        int at = Math.Max(0,Array.IndexOf(GraphicsSettings.Reflexes,reflex));
        return HasBoost(maker) ? at : Math.Min(at,1);
    }

    internal static void Choose(GraphicsSettings g,string maker,int index) {
        g.Reflex = GraphicsSettings.Reflexes[index];
        g.VendorLatency = index != 0;
        if (maker == AntiLag && index != 0 && !g.AntiLag) g.AntiLag = true;
    }

    static string MakerSet(string maker,Func<string,string> env) {
        bool? own = Asked(env(SwitchOf(maker)));
        if (own != null) return SwitchOf(maker) + (own.Value ? "=1" : "=0");
        return Asked(env(ProfileSwitch)) == true ? ProfileSwitch + "=1" : null;
    }
    internal static bool Fixed(string maker,Func<string,string> env) { return MakerSet(maker,env) != null; }
    static bool ByMaker(string maker,bool asked,Func<string,string> env) {
        string set = MakerSet(maker,env);
        return set == null ? asked : set.EndsWith("=1",StringComparison.Ordinal);
    }
    internal static string OwnLock(string maker,Func<string,string> env,Func<string,string> m) {
        return ByMaker(maker,false,env) ? GameMenu.Format(m("menu.status.forced"),MakerSet(maker,env)) : null;
    }
    internal static int ShownBeside(string maker,string reflex,bool asked,Func<string,string> env) {
        return Array.IndexOf(GraphicsSettings.Reflexes,reflex) < 1 ? 0 : ByMaker(maker,asked,env) ? 2 : 1;
    }
    internal static void ChooseBeside(GraphicsSettings g,string maker,int index) {
        if (index == 2) { Choose(g,maker,1); return; }
        g.Reflex = GraphicsSettings.Reflexes[index]; g.VendorLatency = false;
    }

    internal static bool ArmedByDefault(Gpu gpu) {
        string maker = gpu == null || !OneRow ? null : RowOfVendor(gpu.vendor);
        if (Beside(maker)) return true;
        if (maker != AntiLag && maker != Xell) return false;
        return UnarmedBy(maker,Environment.GetEnvironmentVariable(SwitchOf(maker)),false,Environment.GetEnvironmentVariable(ProfileSwitch)) == null;
    }

    internal static string LaunchSwitch(int vendor,bool asked,Func<string,string> vars) {
        if (!asked || !OneRowBy(vars(OneRowSwitch))) return null;
        string row = RowOfVendor(vendor);
        if (row != AntiLag && row != Xell) return null;
        return String.IsNullOrEmpty(vars(SwitchOf(row))) ? SwitchOf(row) : null;
    }
    internal static void ApplyLaunch(System.Collections.Specialized.StringDictionary vars,Gpu gpu,bool asked) {
        string name = gpu == null ? null : LaunchSwitch(gpu.vendor,asked,n => vars[n]);
        if (name != null) vars[name] = "1";
    }

    internal static string Refusal(int vendor,string value) {
        string row = OneRow ? RowOfVendor(vendor) : null;
        if (row == null) return NvidiaRefusal;
        if (HasBoost(row) || value != "boost") return null;
        return row == AntiLag ? NoBoostRefusal : XellNoBoostRefusal;
    }

    static Dictionary<string,object> Block(Dictionary<string,object> caps) { return caps.Get("low_latency") as Dictionary<string,object>; }
}
}
