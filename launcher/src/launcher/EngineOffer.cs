// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;

namespace Coroq {
internal sealed class EngineOffer {
    internal bool? Available;
    internal string Reason, ReasonId, Version, Most;
    internal bool Known { get { return Available.HasValue; } }
    internal static EngineOffer Of(object block) {
        var d = block as Dictionary<string,object>;
        var o = new EngineOffer();
        if (d == null) return o;
        o.Most = d.Get("most") as string;
        if (d.Get("reason_id") as string == "not_asked") return o;
        if (d.Get("available") is bool) o.Available = (bool)d.Get("available");
        o.Reason = d.Get("reason") as string;
        o.ReasonId = d.Get("reason_id") as string;
        o.Version = d.Get("version") as string;
        return o;
    }
    internal static EngineOffer Upscaler(Dictionary<string,object> caps,string name) { return Of((caps.Get("upscalers") as Dictionary<string,object>).Get(name)); }
    internal static bool Stale(DateTime writtenUtc,DateTime? lastLaunchUtc) { return lastLaunchUtc.HasValue && writtenUtc < lastLaunchUtc.Value; }
    internal static string WhyKey(string id) {
        switch (id) {
            case "driver_too_old": return "fgWhyDriverTooOld";
            case "not_on_this_card": return "fgNotOffered";
            case "game_build": return "engineOtherBuild";
            case "failed": return "engineNotStarted";
            default: return null;
        }
    }
    internal static string Why(string id,string own,Func<string,string> t) {
        string key = WhyKey(id);
        if (key != null) return t(key);
        return t("fgNotOffered") + (String.IsNullOrWhiteSpace(own) ? "" : " (" + own.Trim() + ")");
    }
    internal static string Refusal(EngineOffer said,bool stale,Func<string,string> t) {
        return said.Available == false && !stale ? Why(said.ReasonId,said.Reason,t) : null;
    }
    internal static EngineOffer AntiLag(Dictionary<string,object> caps) { return Of(caps.Get("anti_lag")); }
    internal static string AntiLagState(Dictionary<string,object> caps,bool stale) {
        if (stale) return null;
        var block = caps.Get("anti_lag") as Dictionary<string,object>;
        string state = block.Get("state") as string;
        var offer = Of(block);
        switch (state) {
            case "bypassed": return block.Get("available") == null && block.Get("reason_id") as string == "not_asked" ? state : null;
            case "unavailable": return offer.Available == false ? state : null;
            case "on": case "off": case "pending": case "paused": case "failed":
                return offer.Available == true ? state : null;
            default: return null;
        }
    }
    internal static EngineOffer XessGeneration(Dictionary<string,object> caps) {
        var fg = caps.Get("frame_generation") as Dictionary<string,object>;
        return Of(fg.Get("xess") ?? (fg.Get("generators") as Dictionary<string,object>).Get("xess"));
    }
}
}
