// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;

namespace Coroq {
internal static class CardMatrixChecks {
    const string Table = "case-1222-cards.json";
    const long G = 1L << 30;

    sealed class Card {
        internal string Word, Refusal;
        internal Gpu Gpu;
        internal bool Starts;
        internal Dictionary<string,object> Engine;
        internal string Said(string key) { return Engine.Get(key) as string; }
        internal bool Is(string key) { return Object.Equals(Engine.Get(key),true); }
        internal Hardware Pc(long ram) { return new Hardware { gpus = new[]{ Gpu }, physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2, Build = "26100", Release = "24H2" }; }
    }

    static readonly string[][] SlowestFirst = {
        new[]{"AMD Radeon 780M Graphics/1/shared","NVIDIA GeForce GTX 1650/4","NVIDIA GeForce GTX 1060 6GB/6","NVIDIA GeForce GTX 1660/6","NVIDIA GeForce RTX 3050/8","NVIDIA GeForce RTX 5050/8",
            "NVIDIA GeForce RTX 4060/8","NVIDIA GeForce RTX 5060/8","NVIDIA GeForce RTX 5060 Ti/16","NVIDIA GeForce RTX 5070/12","NVIDIA GeForce RTX 5070 Ti/16","NVIDIA GeForce RTX 5080/16"},
        new[]{"NVIDIA GeForce RTX 2050/4","NVIDIA GeForce GTX 1650 SUPER/4","NVIDIA GeForce GTX 1070/8","NVIDIA GeForce GTX 1080/8","NVIDIA GeForce GTX 1080 Ti/11","NVIDIA GeForce RTX 4060 Ti/16"},
        new[]{"AMD Radeon(TM) 890M Graphics/16/shared","AMD Radeon RX 6400/4","AMD Radeon RX 6500 XT/4","AMD Radeon RX 5500 XT/8","AMD Radeon RX 5600 XT/6","AMD Radeon RX 5700 XT/8",
            "AMD Radeon RX 6600/8","AMD Radeon RX 6700 XT/12","AMD Radeon RX 6800 XT/16","AMD Radeon RX 7800 XT/16","AMD Radeon RX 7900 XTX/24"},
        new[]{"Intel(R) Arc(TM) 140V GPU (16GB)/1/shared","Intel(R) Arc(TM) A310 Graphics/4","Intel(R) Arc(TM) A380 Graphics/6","Intel(R) Arc(TM) A580 Graphics/8","Intel(R) Arc(TM) A750 Graphics/8",
            "Intel(R) Arc(TM) A770 Graphics/16"},
        new[]{"AMD Radeon(TM) 890M Graphics/32/shared","AMD Radeon(TM) 8060S Graphics/32/shared","NVIDIA GeForce RTX 4060/8"},
        new[]{"NVIDIA GeForce RTX 4050 Laptop GPU/6","NVIDIA GeForce RTX 4060 Laptop GPU/8","NVIDIA GeForce RTX 4060/8"},
        new[]{"AMD Radeon RX 5600M/6","AMD Radeon RX 5600 XT/6"}, new[]{"AMD Radeon RX 6600M/8","AMD Radeon RX 6600/8"}, new[]{"AMD Radeon RX 6800M/12","AMD Radeon RX 6800/16"},
        new[]{"AMD Radeon RX 7600S/8","AMD Radeon RX 7600/8"}, new[]{"AMD Radeon RX 7900M/16","AMD Radeon RX 7800 XT/16"}, new[]{"AMD Radeon RX 9060 XT/16","AMD Radeon RX 9070/16"},
        new[]{"Intel(R) Arc(TM) A370M Graphics/4","Intel(R) Arc(TM) A380 Graphics/6"}, new[]{"Intel(R) Arc(TM) A730M Graphics/12","Intel(R) Arc(TM) A750 Graphics/8"},
        new[]{"Intel(R) Arc(TM) A770M Graphics/16","Intel(R) Arc(TM) A770 Graphics/16"}, new[]{"Intel(R) Arc(TM) B390 GPU/1/shared","Intel(R) Arc(TM) B570 Graphics/10","Intel(R) Arc(TM) B580 Graphics/12"},
        new[]{"NVIDIA GeForce RTX 2060/6","NVIDIA GeForce RTX 2070/8","NVIDIA GeForce RTX 2080 Ti/11"}, new[]{"NVIDIA GeForce RTX 2060/6","NVIDIA GeForce RTX 3060/12"},
        new[]{"NVIDIA GeForce RTX 3060/12","NVIDIA GeForce RTX 3060 Ti/8","NVIDIA GeForce RTX 3070/8","NVIDIA GeForce RTX 3080/10","NVIDIA GeForce RTX 3090/24"},
        new[]{"NVIDIA GeForce RTX 4060/8","NVIDIA GeForce RTX 4060 Ti/8","NVIDIA GeForce RTX 4070/12","NVIDIA GeForce RTX 4070 Ti/12","NVIDIA GeForce RTX 4080/16","NVIDIA GeForce RTX 4090/24","NVIDIA GeForce RTX 5090/32"},
        new[]{"AMD Radeon RX 6600/8","AMD Radeon RX 7600/8","AMD Radeon RX 7700 XT/12","AMD Radeon RX 7800 XT/16"}, new[]{"AMD Radeon RX 7600/8","AMD Radeon RX 9060 XT/8"}, new[]{"AMD Radeon RX 9070 XT/16","AMD Radeon RX 7900 XTX/24"},
    };

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("cardMatrix: " + what); }
    static void Same(object got,object want,string what) { Need(Object.Equals(got,want),what + ": " + (got ?? "nothing") + ", not " + (want ?? "nothing")); }

    static List<Card> Read() {
        string text;
        using (var r = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream(Table))) text = r.ReadToEnd();
        var cards = new List<Card>();
        foreach (var entry in Files.Json.Deserialize<List<Dictionary<string,object>>>(text)) {
            var engine = (Dictionary<string,object>)entry["engine"];
            cards.Add(new Card { Word = (string)entry["card"], Gpu = Files.Json.ConvertToType<Gpu>(entry["gpu"]), Engine = engine,
                Starts = (bool)engine["starts"], Refusal = engine["refusal"] as string });
        }
        return cards;
    }

    static void WithoutTheFallback(List<Card> cards) {
        string before = Environment.GetEnvironmentVariable(Gpu.BarycentricsFallback);
        Environment.SetEnvironmentVariable(Gpu.BarycentricsFallback,"0");
        try {
            foreach (var card in cards) {
                Offers(card);
                foreach (string code in Locale.Codes) Words(card,new Locale(code,code));
            }
            Same(String.Join(" ",cards.Where(c => c.Gpu.SurfacesMissing).Select(c => c.Word)),"a380 a750","surfaces missing with the engine's fallback off");
        } finally { Environment.SetEnvironmentVariable(Gpu.BarycentricsFallback,before); }
        Same(cards.Count(c => c.Gpu.SurfacesMissing),before == "0" ? 2 : 0,"cards with surfaces missing");
    }

    internal static void Run() {
        var cards = Read();
        Need(cards.Count >= 24 && cards.Select(c => c.Word).Distinct().Count() == cards.Count,"the engine's table: " + cards.Count + " cards");
        WithoutTheFallback(cards);
        foreach (var card in cards) {
            Offers(card);
            Scheduler(card);
            foreach (string code in Locale.Codes) Words(card,new Locale(code,code));
        }
        int ranked = Ranks();
        Pairs(cards);
        Console.WriteLine("cardMatrix: " + cards.Count + " cards, " + cards.Count(c => c.Gpu.Compatible) + " accepted; the engine's table and the launcher agree on the start, ray tracing, the upscaler, "
            + "frame generation, latency and memory, in " + Locale.Codes.Length + " languages; before a benchmark, none of " + ranked + " cards is said faster than a stronger one");
    }

    static double Estimate(string said) {
        var p = said.Split('/');
        var g = new Gpu { name = p[0], vendor = p[0].StartsWith("NVIDIA",StringComparison.Ordinal) ? 0x10de : p[0].StartsWith("AMD",StringComparison.Ordinal) ? 0x1002 : 0x8086, vram = Int64.Parse(p[1]) * G,
            fl12 = true, uma = p.Length > 2, dxr = 11 };
        return Tuning.For(new Hardware { gpus = new[]{ g }, physical = 8, logical = 16, ram = 64 * G, available_ram = 32 * G },true,true).Family.Base;
    }
    static int Ranks() {
        foreach (var rank in SlowestFirst)
            for (int i = 1; i < rank.Length; i++)
                Need(Estimate(rank[i - 1]) <= Estimate(rank[i]),rank[i - 1] + " is estimated at " + Estimate(rank[i - 1]) + ", the stronger " + rank[i] + " at " + Estimate(rank[i]));
        return SlowestFirst.SelectMany(rank => rank).Distinct().Count();
    }

    static void Scheduler(Card card) {
        var l = new Locale("en","en");
        bool asks = GpuFamily.OfTier(card.Said("tier")) > 0;
        Action<string,Action<ReadyFacts>> off = (how,change) => {
            var f = ReadyFacts.Sample(card.Pc(32),l,n => n.ToString(),@"C:\cache","coroq-engine.exe");
            f.Facts.Hags = PcFacts.HagsUnknown;
            change(f);
            Same(ReadyChecks.Rows(f).Any(r => r.Key == "hags"),asks,card.Word + ": Windows' GPU scheduler asked for, " + how);
        };
        off("off in its settings",f => f.Scheduling = false);
        off("off in the engine's report",f => f.Os = new EngineOs { Hags = false, HagsSupported = true });
        off("off on the card",f => f.Facts.Hags = PcFacts.HagsOff);
        off("on after a restart",f => { f.Facts.Hags = PcFacts.HagsOff; f.SchedulingMode = 2; });
    }

    static void Pairs(List<Card> cards) {
        Func<string,Gpu> gpu = word => cards.First(c => c.Word == word).Gpu;
        Action<string,string,string> picked = (one,two,want) => {
            foreach (var pair in new[]{ new[]{ gpu(one),gpu(two) }, new[]{ gpu(two),gpu(one) } })
                Same(new Hardware { gpus = pair }.Preferred.name,gpu(want).name,one + " beside " + two);
        };
        picked("gtx1080ti","780m","gtx1080ti");
        picked("rx5700xt","140v","rx5700xt");
        picked("gtx1060","rtx2060","rtx2060");
        picked("rx580","780m","780m");
    }

    static void Offers(Card card) {
        var g = card.Gpu;
        Same(g.Compatible,card.Starts,card.Word + ": accepted");
        Same(g.PreferredCandidate,card.Starts,card.Word + ": a card to choose");
        Same(g.MeshEmulated,g.mesh == false,card.Word + ": its mesh shaders emulated");
        Same(g.SurfacesMissing,!Gpu.BarycentricsEmulated && (card.Word == "a380" || card.Word == "a750"),card.Word + ": surfaces missing");
        Same(g.Rebar,null,card.Word + ": the memory the processor reaches is not in the table");
        if (g.uma != true) Same(PcReadiness.GpuSupport(g),g.upload_heap == true ? PcReadiness.Possible.Yes : PcReadiness.Possible.No,card.Word + ": Resizable BAR on this card");
        if (!card.Starts) { Need(card.Refusal != null,card.Word + ": refused without a word"); return; }

        int series = GpuFamily.OfTier(card.Said("tier"));
        Same(g.RtxSeries,series,card.Word + ": the RTX family");
        Same(g.vram >> 20,Convert.ToInt64(card.Engine["memory_mb"]),card.Word + ": the card's memory");
        Same(g.Dxr11,card.Is("rays"),card.Word + ": ray tracing");
        Same(LowLatency.RowOfVendor(g.vendor),card.Said("latency"),card.Word + ": the latency row");

        var t = Tuning.For(card.Pc(32),true,true);
        Need(t != null,card.Word + ": no recommended settings");
        Same(t.Upscaler,card.Said("upscaler"),card.Word + ": the recommended upscaler");
        Same(t.RayTracing,card.Is("rays") && !ArcRt.OffByDefault(g),card.Word + ": the recommended ray tracing");
        Same(Tuning.For(card.Pc(32),true,false).Upscaler,card.Said("upscaler") == "xess" ? "fsr" : card.Said("upscaler"),card.Word + ": the upscaler without XeSS");
        Need(t.Family.Name != "unknown",card.Word + ": estimated by its memory alone");
        Same(t.VideoGiB,Math.Max(1,Hardware.GiB(g.vram)),card.Word + ": the memory the settings count");
        long gib = t.VideoGiB;
        Same(t.Tier,gib >= 16 ? "high" : gib >= 12 ? "medium" : gib >= 8 ? "low" : "below",card.Word + ": the class");
        Same(t.TextureDetail,gib >= 12 ? 0 : gib >= 8 ? 1 : 2,card.Word + ": the texture detail");
        if (gib < 12) Same(t.Console,"series-s",card.Word + ": the console");

        var f = FrameGen.For(g,true,t.Tier);
        string most = series >= 50 ? "2x,3x,4x" : series >= 40 ? "2x" : "";
        Same(f.Dlss,series >= 40,card.Word + ": DLSS frame generation");
        Same(String.Join(",",f.Accepts["dlss"].OrderBy(c => c).ToArray()),most,card.Word + ": what DLSS frame generation takes");
        Same(String.Join(",",f.Accepts["fsr"].ToArray()),"2x",card.Word + ": what FSR frame generation takes");
        Same(f.Generator("2x",null),series >= 40 ? "dlss" : "fsr",card.Word + ": the generator picked without XeSS");
        f.XessNext(true); f.XefgNext(false,null);
        Same(f.Generator("2x",null),series >= 40 ? "dlss" : g.Arc ? "xess" : "fsr",card.Word + ": the generator picked");
        Same(f.Locked("4x",null) == null,series >= 50 || g.Arc,card.Word + ": four pictures shown for each drawn");
        Same(Shell.AutoUpscaler(g,g.Rtx,true,true),card.Said("upscaler"),card.Word + ": the upscaler Auto takes");
        Need(f.Takes2x && t.TwoX && t.FrameGenerationOffered,card.Word + ": one picture made for each drawn");
        Same(f.Warnings("2x",null).Any(w => w[0] == "fgLowBaseVram" || w[0] == "fgWarnBase30"),gib <= 8 || t.Family.Base < 30,card.Word + ": the line on a base under 30, estimated at " + t.Family.Base);
        Same(FrameGen.For(g,false,t.Tier).Takes2x,series >= 40,card.Word + ": frame generation without FSR");
        if (g.uma != true && gib >= Requirements.RecommendedVramGiB) Same(Fit(g,t),"fits",card.Word + ": the recommended settings in its memory");
    }
    static string Fit(Gpu g,Tuning t) {
        t.FitOutput(3840,2160);
        var output = OutputShapes.Parse(t.Resolution);
        var at = new VramFit.Card { Vram = g.vram, Rtx = g.Rtx, Vendor = g.vendor, Arch = GpuFamily.Architecture(g.name), Console = t.Console, Width = output[0], Height = output[1] };
        at.StreamMib = VramFit.StreamTarget(VramFit.Calibrated,at,null,t.StreamBudget,g.budget,32 * G);
        return VramFit.Measure(at,new VramFit.Choice { Upscaler = t.Upscaler, DlssMode = t.DlssMode, DlssPreset = "default", FrameGeneration = t.FrameGeneration,
            TextureDetail = t.TextureDetail }).Verdict;
    }

    static readonly Dictionary<string,string> OrLess = new Dictionary<string,string> { {"en","or less"}, {"fr","ou moins"}, {"de","oder weniger"}, {"es","o menos"}, {"it","o meno"}, {"pl","lub mniej"}, {"pt-BR","ou menos"},
        {"ru","\u043c\u0435\u043d\u044c\u0448\u0435"}, {"zh-CN","\u6216\u66f4\u5c11"} };
    static void Words(Card card,Locale l) {
        var g = card.Gpu;
        string at = card.Word + " (" + l.Code + ")";
        if (g.VideoGiB < FrameGen.OverMemoryGiB)
            foreach (string said in new[]{ l.T("fgLowBaseVram"), l.T("fgWarnMemory"), l.T("fgWarnVram8"), GameMenu.Tr(l.Code,"fg.warning.vram") })
                Need(said.Contains("8") && said.Contains(OrLess[l.Code]),at + ", " + g.VideoGiB + " GB: the line speaks of a card of 8 GB: " + said);
        var rows = Requirements.Checks(card.Pc(32),l,new DateTime(2026,12,22),100 * G,@"C:\cache",n => n.ToString(),"coroq-engine.exe").ToDictionary(r => r.Key);

        var gpu = rows["gpu"];
        bool emulated = card.Starts && g.mesh == false;
        Same(gpu.State,!card.Starts ? CheckState.Fail : emulated || g.SurfacesMissing ? CheckState.Warn : CheckState.Ok,at + ": the card's row");
        Same(gpu.Value,card.Starts && !emulated && !g.SurfacesMissing ? l.T("gpuFeatures") : g.name,at + ": the card's name");
        Same(gpu.Advice,!card.Starts ? l.Sentences(new[]{ l.T("missingHardware",l.T("os_enhanced_barriers")), l.T("adviceNoDriver"), l.T("adviceGpu") })
            : emulated ? l.Follow(l.T("adviceMeshEmulated"),l.T("adviceMeshNoRays")) : g.SurfacesMissing ? l.T("adviceSurfacesMissing") : null,at + ": the card's advice");
        if (!card.Starts) Same(StopWords.Why(l,card.Refusal),l.T("stopCardLacks","D3D12 enhanced barriers"),at + ": the engine's refusal in the launcher's words");

        bool small = Hardware.GiB(g.vram) < Requirements.RecommendedVramGiB, shares = g.uma == true;
        Same(rows["vram"].State,small || shares ? CheckState.Warn : CheckState.Ok,at + ": the memory's row");
        Same(rows["vram"].Advice,shares ? l.T("adviceIntegrated") : small ? l.T("adviceVram",Requirements.RecommendedVramGiB) : null,at + ": the memory's advice");
        Need(!small || !rows["vram"].Advice.Contains(GameMenu.Tr(l.Code,"preset.ultra")),at + ": the memory's advice asks for the preset the games start with: " + rows["vram"].Advice);
        Same(rows.ContainsKey("rebar"),!shares,at + ": Resizable BAR is asked of a card alone");
        Same(rows["dxr"].State,g.Dxr11 ? CheckState.Ok : CheckState.Warn,at + ": the ray tracing row");
        Same(rows["dxr"].Advice,g.Dxr11 ? null : l.T("rtNoDxrWarning"),at + ": the ray tracing advice");
    }
}
}
