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

    internal static void Run() {
        var cards = Read();
        Need(cards.Count >= 24 && cards.Select(c => c.Word).Distinct().Count() == cards.Count,"the engine's table: " + cards.Count + " cards");
        foreach (var card in cards) {
            Offers(card);
            foreach (string code in Locale.Codes) Words(card,new Locale(code,code));
        }
        Console.WriteLine("cardMatrix: " + cards.Count + " cards, " + cards.Count(c => c.Gpu.Compatible) + " accepted; the engine's table and the launcher agree on the start, ray tracing, the upscaler, "
            + "frame generation, latency and memory, in " + Locale.Codes.Length + " languages");
    }

    static void Offers(Card card) {
        var g = card.Gpu;
        bool runs = card.Starts && card.Is("mesh");
        Same(g.Compatible,runs,card.Word + ": accepted");
        Same(g.PreferredCandidate,runs,card.Word + ": a card to choose");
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
        f.XessNext(true); f.XefgNext(null);
        Same(f.Generator("2x",null),series >= 40 ? "dlss" : g.Arc ? "xess" : "fsr",card.Word + ": the generator picked");
        Same(f.Locked("4x",null) == null,series >= 50 || g.Arc,card.Word + ": four pictures shown for each drawn");
        Same(Shell.AutoUpscaler(g,g.Rtx,true,true),card.Said("upscaler"),card.Word + ": the upscaler Auto takes");
        Need(f.Takes2x && t.TwoX && t.FrameGenerationOffered,card.Word + ": one picture made for each drawn");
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

    static void Words(Card card,Locale l) {
        var g = card.Gpu;
        string at = card.Word + " (" + l.Code + ")";
        var rows = Requirements.Checks(card.Pc(32),l,new DateTime(2026,12,22),100 * G,@"D:\cache",n => n.ToString(),"coroq-engine.exe").ToDictionary(r => r.Key);

        var lacks = new List<string>();
        if (g.barriers == false) lacks.Add(l.T("os_enhanced_barriers"));
        if (g.mesh == false) lacks.Add(l.T("meshShaders"));
        var gpu = rows["gpu"];
        Same(gpu.State,!g.Compatible ? CheckState.Fail : g.SurfacesMissing ? CheckState.Warn : CheckState.Ok,at + ": the card's row");
        Same(gpu.Value,g.Compatible ? l.T("gpuFeatures") : g.name,at + ": the card's name");
        Same(gpu.Advice,g.SurfacesMissing ? l.T("adviceSurfacesMissing") : g.Compatible ? null : l.Follow(l.T("missingHardware",String.Join(", ",lacks)),card.Starts ? l.T("adviceGpu") : l.Follow(l.T("adviceNoDriver"),l.T("adviceGpu"))),at + ": the card's advice");
        if (!card.Starts) Same(StopWords.Why(l,card.Refusal),l.T("stopCardLacks","D3D12 enhanced barriers"),at + ": the engine's refusal in the launcher's words");

        bool small = Hardware.GiB(g.vram) < Requirements.RecommendedVramGiB, shares = g.uma == true;
        Same(rows["vram"].State,small || shares ? CheckState.Warn : CheckState.Ok,at + ": the memory's row");
        Same(rows["vram"].Advice,shares ? l.T("adviceIntegrated") : small ? l.T("adviceVram",Requirements.RecommendedVramGiB) : null,at + ": the memory's advice");
        Same(rows.ContainsKey("rebar"),!shares,at + ": Resizable BAR is asked of a card alone");
        Same(rows["dxr"].State,g.Dxr11 ? CheckState.Ok : CheckState.Warn,at + ": the ray tracing row");
        Same(rows["dxr"].Advice,g.Dxr11 ? null : l.T("rtNoDxrWarning"),at + ": the ray tracing advice");
    }
}
}
