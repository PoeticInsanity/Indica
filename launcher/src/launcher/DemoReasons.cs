// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal static partial class Demo {
    internal static Dictionary<string,object> GameCaps(string tier,int videoMemoryMb,string fsrVersion) {
        bool dlss = tier == "rtx40" || tier == "rtx50";
        Func<bool,string,Dictionary<string,object>> offer = (there,version) => version == null && !there
            ? new Dictionary<string,object> { {"available",null}, {"reason",null}, {"reason_id","not_asked"}, {"version",null} }
            : new Dictionary<string,object> { {"available",there}, {"reason",there ? null : "not on this card"}, {"reason_id",null}, {"version",there ? version : null} };
        var caps = new Dictionary<string,object> {
            {"format","coroq-capabilities"}, {"version",1}, {"card",new Dictionary<string,object> { {"tier",tier}, {"video_memory_mb",videoMemoryMb} }},
            {"frame_generation",new Dictionary<string,object> { {"engine_choice",dlss ? "dlss" : "fsr"}, {"running",null}, {"reflex_forced",true},
                {"generators",new Dictionary<string,object> { {"dlss",Generator(dlss,dlss ? null : "ngx_not_ready")}, {"fsr",Generator(true,null)} }} }},
            {"upscalers",new Dictionary<string,object> { {"dlss",offer(tier.StartsWith("rtx"),"310.2.1")}, {"fsr",offer(fsrVersion != null,fsrVersion)}, {"xess",offer(true,"2.0.1")} }},
            {"os",new Dictionary<string,object> { {"build",26100}, {"hags_enabled",true}, {"checks",new Dictionary<string,object> { {"raytracing_1_1",true}, {"hags",true} }} }} };
        return caps;
    }
    static Dictionary<string,object> Generator(bool available,string reasonId) {
        var multipliers = new Dictionary<string,object>();
        foreach (var c in FrameGen.Choices.Where(x => x != "off")) {
            bool accepted = available && c == "2x";
            multipliers[c] = new Dictionary<string,object> { {"accepted",accepted}, {"reason",accepted ? null : "not offered"}, {"warning",false}, {"warnings",new object[0]} };
        }
        return new Dictionary<string,object> { {"available",available}, {"reason",available ? null : "the engine's words for " + (reasonId ?? "a refusal")},
            {"reason_id",available ? null : reasonId}, {"most",available ? "2x" : null}, {"multipliers",multipliers} };
    }
    static Dictionary<string,object> Block(Dictionary<string,object> caps,string name) { return (Dictionary<string,object>)caps[name]; }
    internal static void SetFsr4(Dictionary<string,object> caps,bool offered,bool light,string advised,string served,string reasonId) {
        ((Dictionary<string,object>)Block(caps,"upscalers")["fsr"])["fsr4"] = new Dictionary<string,object> { {"offered",offered}, {"light",light}, {"advised",advised}, {"served",served}, {"reason_id",reasonId} };
    }
}
}
