// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class CliBenchChecks {
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("cliSweep: " + what); }
    static CliBench.Measure M(double fps,double low1,int over100,string status = "complete") {
        return new CliBench.Measure { Status = status, Fps = fps, Low1 = low1, Over100 = over100, Folder = "f" };
    }
    internal static void Run() {
        string folder = Path.Combine(Path.GetTempPath(),"coroq-clisweep-" + Guid.NewGuid().ToString("N"));
        try {
            foreach (var s in GameMenu.Settings) {
                Need(s.Choices != null && s.Choices.Length > 0,s.Key + " has values");
                foreach (var choice in s.Choices) {
                    var g = GraphicsSettings.Defaults();
                    GameMenu.Choose(g,s,choice);
                    Need(GameMenu.Chosen(g,s) == choice,s.Key + " = " + choice + " read back (" + GameMenu.Chosen(g,s) + ")");
                    string one = Path.Combine(folder,s.Key);
                    Files.RemoveTree(one);
                    g.Save(one,"self-test");
                    Need(GameMenu.Chosen(GraphicsSettings.Load(one),s) == choice,s.Key + " = " + choice + " through graphics.json");
                }
            }
            foreach (var pick in SwitchKeys.All) {
                var s = GameMenu.Swept(pick.Key);
                Need(GameMenu.Find(pick.Key) == null && s.Env == pick.Env && s.Choices.SequenceEqual(pick.Words),pick.Key + ": a switch to sweep");
                foreach (var choice in s.Choices.Concat(new string[]{null})) {
                    var g = GraphicsSettings.Defaults();
                    GameMenu.Choose(g,s,choice);
                    Need(GameMenu.Chosen(g,s) == (choice ?? s.Choices[0]),pick.Key + " = " + CliBench.Said(choice) + " read back (" + GameMenu.Chosen(g,s) + ")");
                }
            }
            Need(GameMenu.Swept("reflex") == GameMenu.Find("reflex") && GameMenu.Swept("frob") == null && GameMenu.Swept(null) == null,"what a sweep takes");
            var title = GraphicsSettings.Defaults();
            GameMenu.Choose(title,GameMenu.Find("motion_blur"),"on");
            GameMenu.Choose(title,GameMenu.Find("motion_blur"),null);
            Need(GameMenu.Chosen(title,GameMenu.Find("motion_blur")) == null,"default: the game's own again");
        } finally { Files.RemoveTree(folder); }

        string refused;
        Func<string,string> none = v => null, noVariable = v => null;
        var reference = GraphicsSettings.Defaults();
        var reflex = GameMenu.Find("reflex");
        var values = CliBench.Values(reflex,reference,null,none,noVariable,out refused);
        Need(refused == null && values.Select(v => v.Name).SequenceEqual(new[]{"off","boost"}) && values.All(v => v.Skipped == null),"reflex from on: off and boost");
        var generating = GraphicsSettings.Defaults(); generating.FrameGeneration = "2x";
        values = CliBench.Values(reflex,generating,null,none,noVariable,out refused);
        Need(refused == null && values.First(v => v.Name == "off").Skipped.Contains("frame generation"),"Reflex off under frame generation: skipped");
        CliBench.Values(reflex,reference,null,v => "no NVIDIA card",noVariable,out refused);
        Need(refused != null && refused.StartsWith("no value of reflex",StringComparison.Ordinal),"every value locked: refused");
        CliBench.Values(reflex,reference,null,none,v => v == "COROQ_REFLEX" ? "boost" : null,out refused);
        Need(refused != null && refused.Contains("COROQ_REFLEX"),"a setting imposed by its variable: refused");
        var native = GraphicsSettings.Defaults(); native.Upscaler = "off";
        CliBench.Values(GameMenu.Find("upscaler_mode"),native,null,none,noVariable,out refused);
        Need(refused != null && refused.Contains("DLSS, FSR or XeSS"),"the upscaler's mode without an upscaler: refused");
        CliBench.Values(GameMenu.Find("upscaler_sharpening"),native,null,none,noVariable,out refused);
        Need(refused != null,"the sharpening without an upscaler: refused");
        CliBench.Values(GameMenu.Find("render_scale"),reference,null,none,noVariable,out refused);
        Need(refused != null && refused.Contains("custom"),"the internal resolution outside the custom mode: refused");
        var custom = GraphicsSettings.Defaults(); custom.Upscaler = "dlss"; custom.DlssMode = "custom";
        values = CliBench.Values(GameMenu.Find("render_scale"),custom,null,none,noVariable,out refused);
        Need(refused == null && values.Count == 68 && values[0].Name == "33%" && values[67].Name == "100%","the internal resolution in the custom mode: 33 to 100 %");
        CliBench.Values(GameMenu.Find("frame_generator"),reference,null,none,noVariable,out refused);
        Need(refused != null && refused.Contains("frame generation on"),"the frame generator without frame generation: refused");
        values = CliBench.Values(GameMenu.Find("taa"),reference,null,none,noVariable,out refused);
        Need(refused == null && reference.TaaHeld && values.First(v => v.Name == "0").Skipped != null && values.Where(v => v.Name != "0").All(v => v.Skipped == null),"TAA 0 under DLSS: skipped");
        values = CliBench.Values(GameMenu.Find("resolution"),reference,null,v => v == "3840x2160" ? "not tested yet on series-x" : null,noVariable,out refused);
        Need(refused == null && values.Count == 5 && values.Single(v => v.Skipped != null).Name == "3840x2160","an untested size: skipped");
        var blur = GraphicsSettings.Defaults(); GameMenu.Choose(blur,GameMenu.Find("motion_blur"),"on");
        values = CliBench.Values(GameMenu.Find("motion_blur"),blur,new[]{"off","on","default"},none,noVariable,out refused);
        Need(refused == null && values.Select(v => v.Name).SequenceEqual(new[]{"off",null}),"the values asked, \"default\" the game's own, the reference's own left out");

        var flow = GameMenu.Swept(SwitchKeys.MiddleImage);
        values = CliBench.Values(flow,reference,new[]{"off","on"},none,noVariable,out refused);
        Need(refused == null && values.Select(v => v.Name).SequenceEqual(new[]{"off","on"}) && values.All(v => v.Skipped == null),"Indica Flow from Auto: off and on");
        var always = GraphicsSettings.Defaults(); always.SetSwitch(SwitchKeys.MiddleImage,"on");
        values = CliBench.Values(flow,always,new[]{"off","on","default"},none,noVariable,out refused);
        Need(refused == null && values.Select(v => v.Name).SequenceEqual(new[]{"off","auto"}),"Indica Flow from On: the reference measures it, \"default\" is Auto");
        CliBench.Values(flow,reference,null,none,v => v == "COROQ_MIDDLE_IMAGE" ? "1" : null,out refused);
        Need(refused != null && refused.Contains("COROQ_MIDDLE_IMAGE"),"Indica Flow imposed by its variable: refused");
        values = CliBench.Values(GameMenu.Swept("rr_model"),reference,new[]{"default"},none,noVariable,out refused);
        Need(refused == null && values.Single().Name == "default","a value named default stays that value");

        Func<List<CliBench.Step>,string> shape = steps => String.Join(" ",steps.Select(x => x.Reference ? "R" : x.Value));
        var abcd = new[]{"a","b","c","d"};
        Need(shape(CliBench.Steps(abcd,2,"r")) == "R a b c d R" && shape(CliBench.Steps(abcd,3,"r")) == "R a b R c d R"
            && shape(CliBench.Steps(new[]{"a"},2,"r")) == "R a R" && shape(CliBench.Steps(abcd,1,"r")) == "R a b c d","the reference's runs placed (" + shape(CliBench.Steps(abcd,3,"r")) + ")");
        for (int m = 1; m <= CliBench.MostReferenceRuns; m++)
            for (int n = 1; n <= 7; n++) {
                var steps = CliBench.Steps(abcd.Concat(new[]{"e","f","g"}).Take(n).ToList(),m,"r");
                Need(steps.Count == n + m && steps.Count(x => x.Reference) == m && steps.First().Reference && (m == 1 || steps.Last().Reference)
                    && steps.Select(x => x.Number).SequenceEqual(Enumerable.Range(1,n + m)),"steps of " + n + " values and " + m + " references");
            }
        Need(CliBench.Steps(abcd,9,"r").Count(x => x.Reference) == CliBench.MostReferenceRuns && CliBench.Steps(abcd,0,"r").Count(x => x.Reference) == 1,"1 to 5 references");

        var refs = new List<CliBench.Measure> { M(59.7,45.0,0), M(60.3,45.4,2) };
        var noise = CliBench.NoiseOf(refs);
        Need(noise.Known && Math.Abs(noise.FpsPct.Value - 1.0) < 1e-6 && Math.Abs(noise.Fps.Value - 60) < 1e-9 && noise.Over100Spread == 2,"the noise from the reference's runs");
        Need(CliBench.Compare("x",M(60.3,45.2,1),noise).Verdict == CliBench.NoEffect,"within the noise: no measurable effect");
        Need(CliBench.Compare("x",M(60.6,45.2,1),noise).Verdict == CliBench.NoEffect,"at the noise's edge: no measurable effect");
        Need(CliBench.Compare("x",M(61.0,45.2,1),noise).Verdict == CliBench.Effect,"the frame rate beyond the noise: an effect");
        Need(CliBench.Compare("x",M(60.0,47.0,1),noise).Verdict == CliBench.Effect,"the 1% low beyond the noise: an effect");
        Need(CliBench.Compare("x",M(60.0,45.2,3),noise).Verdict == CliBench.NoEffect && CliBench.Compare("x",M(60.0,45.2,4),noise).Verdict == CliBench.Effect,"frames over 100 ms against their spread");
        var failed = CliBench.Compare("x",M(60.0,45.2,0,"failed"),noise);
        Need(failed.Verdict == CliBench.Unknown && failed.Reason.Contains("did not complete"),"a value's run that failed: unknown");
        Func<double,double,double,double,CliBench.Measure> drawn = (fps,low1,all,allLow1) => { var m = M(fps,low1,0); m.Rendered = all; m.RenderedLow1 = allLow1; return m; };
        var alone = CliBench.NoiseOf(new List<CliBench.Measure> { drawn(59.7,45,59.7,45), drawn(60.3,45.4,60.3,45.4) });
        var added = CliBench.Compare("on",drawn(60.1,45.2,118.8,84.4),alone);
        Need(!alone.Flow && added.Flow && added.Verdict == CliBench.Effect && Math.Abs(added.RenderedPct.Value - 98) < 1e-6 && Math.Abs(added.FpsPct.Value) < 0.2,
            "Indica Flow's frames count: an effect though the game's own frames stay within the noise");
        Need(CliBench.RowText(added) == "on: 118.8 fps rendered, 1% low 84.4, 60.1 of them the game's own; +98.0 % fps rendered, +86.7 % 1% low, +0.2 % of the game's own, 0 frame(s) over 100 ms: effect",
            "a value with Indica Flow in words: " + CliBench.RowText(added));
        var none_ = new List<CliBench.Row> { CliBench.Compare("off",drawn(60.1,45.2,60.1,45.2),alone), CliBench.Compare("on",drawn(60.1,45.2,60.1,45.2),alone) };
        CliBench.SayNoFlow(none_); CliBench.SayNoFlow(new[]{ added });
        Need(none_[0].Reason == null && none_[1].Reason == CliBench.NoFlow && added.Reason == null && CliBench.Placebo(none_) == null && CliBench.RowText(none_[1]).EndsWith("no measurable effect (" + CliBench.NoFlow + ")",StringComparison.Ordinal),
            "Indica Flow asked for and none drawn: said, never called a placebo: " + CliBench.RowText(none_[1]));
        var same = CliBench.Compare("x",drawn(60.1,45.2,60.1,45.2),alone);
        Need(!same.Flow && same.Verdict == CliBench.NoEffect && CliBench.RowText(same) == "x: +0.2 % fps, 0.0 % 1% low, 0 frame(s) over 100 ms: no measurable effect","a value without it, as before: " + CliBench.RowText(same));
        var slower = CliBench.NoiseOf(new List<CliBench.Measure> { drawn(59.7,45,118,84), drawn(60.3,45.4,118.4,84.4) });
        Need(slower.Flow && CliBench.Compare("x",drawn(57,45.2,118.2,84.2),slower).Verdict == CliBench.Effect,"fewer frames of the game's own under the same total: an effect");
        var single = CliBench.NoiseOf(new List<CliBench.Measure> { M(60,45,0), M(0,0,0,"failed") });
        Need(!single.Known && CliBench.Compare("x",M(60,45,0),single).Verdict == CliBench.Unknown,"one complete reference: the noise unknown, never guessed");
        var still = CliBench.NoiseOf(new List<CliBench.Measure> { M(60,45,0), M(60,45,0) });
        Need(still.Known && still.FpsPct == 0 && CliBench.Compare("x",M(60.01,45,0),still).Verdict == CliBench.Effect,"no spread measured: any change is an effect");
        Func<string[],bool?> placebo = verdicts => CliBench.Placebo(verdicts.Select(v => new CliBench.Row { Verdict = v }));
        Need(placebo(new[]{CliBench.NoEffect,CliBench.NoEffect,CliBench.Skipped}) == true && placebo(new[]{CliBench.NoEffect,CliBench.Effect}) == false
            && placebo(new[]{CliBench.NoEffect,CliBench.Unknown}) == null && placebo(new[]{CliBench.Unknown,CliBench.Effect}) == false && placebo(new[]{CliBench.Skipped}) == null,
            "possibly a placebo: every value within the noise");
        var swept = new List<CliBench.Value> { new CliBench.Value { Name = "off" }, new CliBench.Value { Name = "boost" }, new CliBench.Value { Name = "x", Skipped = "why" } };
        var plan = CliBench.Steps(new[]{"off","boost"},2,"on");
        var rows = CliBench.Rows(swept,plan,new List<CliBench.Measure> { M(59.7,45,0), M(60.2,45.1,0) },CliBench.NoiseOf(CliBench.ReferenceRunsOf(plan,new List<CliBench.Measure> { M(59.7,45,0), M(60.2,45.1,0) })));
        Need(rows.Select(r => r.Value + ":" + r.Verdict).SequenceEqual(new[]{"off:" + CliBench.Unknown,"boost:" + CliBench.NotRun,"x:" + CliBench.Skipped}),
            "rows of a sweep ended early (" + String.Join(",",rows.Select(r => r.Value + ":" + r.Verdict)) + ")");

        var passes = CliBench.Plan(new[]{3,1,3},true,5);
        Need(passes.Select(p => (p.Warmup ? "w" : "m") + p.Zone).SequenceEqual(new[]{"w1","w3","m1","m3"}) && passes.Where(p => !p.Warmup).All(p => p.Round == 1),"the zones asked, warm-up first");
        Need(CliBench.Plan(null,false,5).Select(p => p.Zone).SequenceEqual(Enumerable.Range(1,5)),"every zone without --zones");

        var result = Shell.CliChecksResult(CliBench.Plan(new[]{1,2},false,5),60,45);
        var run = CliBench.RunJson(result,"folder",Benchmark.Builtin,CliBench.Plan(new[]{1,2},false,5));
        Need(run.Keys.SequenceEqual(CliBench.RunKeys),"a run's fields");
        var zones = (List<object>)run["zones"];
        Need(zones.Count == 2 && zones.Cast<Dictionary<string,object>>().All(z => z.Keys.SequenceEqual(CliBench.ZoneKeys)) && ((Dictionary<string,object>)run["overall"]).Keys.SequenceEqual(CliBench.StatsKeys),
            "a zone's and the whole's fields");
        var nothing = CliBench.RunJson(null,"folder",Benchmark.Builtin,CliBench.Plan(new[]{1},false,5));
        Need(nothing.Keys.SequenceEqual(CliBench.RunKeys) && nothing["status"] as string == CliBench.NotRun && nothing["overall"] == null,"a run that never began: the same fields");
        var row = CliBench.RowJson(CliBench.Compare("off",M(60.3,45.2,1),noise));
        Need(row.Keys.SequenceEqual(CliBench.ValueKeys) && CliBench.RowJson(new CliBench.Row { Value = "x", Verdict = CliBench.Skipped, Reason = "why" }).Keys.SequenceEqual(CliBench.ValueKeys),"a value's fields");
        var block = CliBench.ReferenceJson("on",noise);
        Need(block.Keys.SequenceEqual(CliBench.ReferenceKeys) && ((Dictionary<string,object>)block["noise"]).Keys.SequenceEqual(CliBench.NoiseKeys),"the reference's fields");
        var sweep = CliBench.SweepJson(CliBench.Head("bench","sweep","Game","series-x",null),"reflex","folder",new List<int>{1,2},"done","on",noise,rows,null);
        Need(new[]{"event"}.Concat(sweep.Keys).SequenceEqual(CliBench.SweepKeys),"a sweep's fields");
        var back = Files.Json.Deserialize<Dictionary<string,object>>(Files.Json.Serialize(sweep));
        Need(back.Keys.SequenceEqual(sweep.Keys) && back["status"] as string == "done" && ((Dictionary<string,object>)back["reference"])["value"] as string == "on","the JSON read back");
        Need(CliBench.RunText(result,CliBench.Plan(new[]{1,2},false,5)).Contains("zone 2: 60.0 fps") && CliBench.RowText(CliBench.Compare("off",M(60.3,45.2,1),noise)).EndsWith("no measurable effect",StringComparison.Ordinal),
            "the text lines");

        using (var bytes = new MemoryStream()) {
            var w = Cli.Utf8(bytes); w.Write("Shaders prêts"); w.Flush();
            var b = bytes.ToArray();
            Need(b.Length == 14 && b[0] == (byte)'S' && b[10] == 0xC3 && b[11] == 0xAA && b[13] == (byte)'s',"the redirected output in UTF-8, no byte-order mark (" + b.Length + " bytes)");
        }
        var lines = new List<string>();
        Cli.Sink = lines.Add; Cli.AsJson = true;
        try { Need(Cli.Settings() == Cli.Ok,"settings ends done"); }
        finally { Cli.Sink = null; Cli.AsJson = false; }
        var docs = lines.Select(l => Files.Json.Deserialize<Dictionary<string,object>>(l)).ToList();
        Need(docs.Count == CliSettings.All.Length + 1 && docs.Take(CliSettings.All.Length).All(d => d.Keys.SequenceEqual(Cli.SettingKeys))
            && docs.Last()["event"] as string == "result" && (int)docs.Last()["settings"] == CliSettings.All.Length && docs[0]["key"] as string == GameMenu.Settings[0].Key,
            "the settings' lines");
        Console.WriteLine("cliSweep: " + GameMenu.Settings.Length + " settings by their words through graphics.json, a sweep's values and refusals, its steps, the noise from the reference's runs, the verdicts, the JSON's fields");
    }
}
}
