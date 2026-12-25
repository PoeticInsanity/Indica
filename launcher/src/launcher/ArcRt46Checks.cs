// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void ArcRt46Checks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("arcRt46: " + what); };
        const long G = 1L << 30;
        Func<string,int,long,int,Gpu> card = (name,vendor,vram,dxr) => new Gpu { name = name, vendor = vendor, vram = vram * G, fl12 = true, uma = false,
            sm66 = true, mesh = true, bindless = true, root11 = true, upload_heap = true, dxr = dxr, probed = true };
        Func<Gpu,long,Hardware> pc = (g,ram) => new Hardware { gpus = new[]{ g }, physical = 8, logical = 16, ram = ram * G, available_ram = ram * G / 2 };
        var b580 = pc(card("Intel(R) Arc(TM) B580 Graphics",0x8086,12,11),32);
        var a770 = pc(card("Intel Arc A770",0x8086,16,11),32);
        var rtx = pc(card("NVIDIA GeForce RTX 4070",0x10de,12,11),32);
        var rx = pc(card("AMD Radeon RX 6600",0x1002,8,11),16);
        var noDxr = pc(card("AMD Radeon RX 5700 XT",0x1002,8,0),16);

        Func<Tuning,Hardware,Dictionary<string,string>> picked = (t,h) => {
            var here = new PresetPc { Tuned = t, Hardware = h, Lines = 1440, Dxr = h.Preferred.Dxr11 };
            return GraphicsPresets.List(null,here).ToDictionary(preset => preset.Id,preset => {
                var g = GraphicsSettings.Defaults(); g.Recommend(t);
                GraphicsPresets.Write(preset,g,here);
                return g.RayTracingMode;
            });
        };
        string[] presets = {GraphicsPresets.Console,GraphicsPresets.Balanced,GraphicsPresets.Ps5ProNative,GraphicsPresets.Quality,GraphicsPresets.Ps5Pro,GraphicsPresets.UltrawideMax};
        string[] cardPresets = {GraphicsPresets.Console,GraphicsPresets.Balanced,GraphicsPresets.Ps5ProNative,GraphicsPresets.Ps5Pro};
        Func<Dictionary<string,string>,string,bool> every = (modes,mode) => presets.All(modes.ContainsKey) && modes.Values.All(m => m == mode);
        Func<Dictionary<string,string>,string[],string,bool> each = (modes,ids,mode) => ids.All(modes.ContainsKey) && ids.All(key => modes[key] == mode);
        Func<Dictionary<string,string>,string> list = modes => String.Join(", ",modes.Select(m => m.Key + " " + m.Value));

        foreach (var h in new[]{ b580, a770 }) {
            string name = h.Preferred.name;
            foreach (bool xess in new[]{ true, false }) {
                var t = Tuning.For(h,true,xess);
                need(t != null && t.ArcRtOff && !t.RayTracing && GraphicsSettings.RayTracingFor(t) == "off",
                    name + ": ray tracing off by default (" + (t == null ? "no table" : t.RayTracing ? "on" : "off") + ")");
                var g = GraphicsSettings.Defaults(); g.Recommend(t);
                need(g.RayTracingMode == "off" && GraphicsSettings.RecommendedBlock(t).Get("ray_tracing_mode") as string == "off",name + ": the first start and the recommended block off");
                var modes = picked(t,h);
                need(each(modes,cardPresets,"off"),name + ": the card-based presets stay off (" + list(modes) + ")");
                need(modes.ContainsKey(GraphicsPresets.Quality) && modes[GraphicsPresets.Quality] == "dxr"
                    && modes.ContainsKey(GraphicsPresets.UltrawideMax) && modes[GraphicsPresets.UltrawideMax] == "dxr",
                    name + ": Ultra and Ultrawide Max keep their approved explicit DXR and the launcher's Arc reset handles it at the next start (" + list(modes) + ")");
            }
        }
        foreach (var h in new[]{ rtx, rx }) {
            var t = Tuning.For(h,true);
            var g = GraphicsSettings.Defaults(); g.Recommend(t);
            need(t != null && !t.ArcRtOff && t.RayTracing && g.RayTracingMode == "dxr" && !ArcRt.OffByDefault(h.Preferred),h.Preferred.name + ": ray tracing on by default as before");
            need(every(picked(t,h),"dxr"),h.Preferred.name + ": DXR with every built-in preset (" + list(picked(t,h)) + ")");
        }
        var without = Tuning.For(noDxr,true);
        need(without != null && !without.ArcRtOff && !without.RayTracing,"RX 5700 XT without DXR 1.1: off as before");

        string home = Path.Combine(root,"arcrt46");
        if (Directory.Exists(home)) Directory.Delete(home,true);
        Directory.CreateDirectory(home);
        Func<string,string> fileOf = exe => Path.Combine(home,"games",TitleKey(new GameEntry { path = exe }),GraphicsSettings.FileName);
        Action<string,Dictionary<string,object>> write = (file,fields) => {
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllText(file,Files.Json.Serialize(fields));
        };
        Func<string,string,Dictionary<string,object>> doc = (mode,block) => {
            var d = new Dictionary<string,object> { {"format",GraphicsSettings.Format}, {"version",GraphicsSettings.Version}, {"language","en"},
                {"upscaler","xess"}, {"dlss_mode","performance"} };
            if (mode != "-") d["ray_tracing_mode"] = mode;
            if (block != null) d["recommended"] = new Dictionary<string,object> { {"ray_tracing_mode",block}, {"dlss_mode","performance"} };
            return d;
        };
        Func<string,Dictionary<string,object>> read = file => Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(file));
        Func<string,string> modeOf = file => read(file).Get("ray_tracing_mode") as string;
        Func<string,string> blockOf = file => { var b = read(file).Get("recommended") as Dictionary<string,object>; return b == null ? null : b.Get("ray_tracing_mode") as string; };
        string own = GraphicsSettings.PathIn(home), asRecommended = Path.Combine(home,"dflt","game.exe"), nul = Path.Combine(home,"nul","game1.exe"),
            off = Path.Combine(home,"off","game2.exe"), console = Path.Combine(home,"console","game3.exe"), chosen = Path.Combine(home,"chosen","game4.exe"),
            held = Path.Combine(home,"held","game5.exe");
        write(own,doc("-","dxr"));
        write(fileOf(asRecommended),doc("dxr","dxr"));
        write(fileOf(nul),doc(null,"dxr"));
        write(fileOf(off),doc("off","dxr"));
        write(fileOf(console),doc("console","dxr"));
        write(fileOf(chosen),doc("dxr","off"));
        write(fileOf(held),doc("dxr","dxr"));
        var all = new[]{ own, fileOf(asRecommended), fileOf(nul), fileOf(off), fileOf(console), fileOf(chosen), fileOf(held) };
        var allBytes = all.Select(f => File.ReadAllBytes(f)).ToArray();
        var kept = new[]{ fileOf(off), fileOf(console), fileOf(chosen) };
        var keptBytes = kept.Select(f => File.ReadAllBytes(f)).ToArray();
        var p = new Preferences { onboarded = true, language = "en" };
        foreach (string exe in new[]{ asRecommended, nul, off, console, chosen, held }) p.library.Add(new GameEntry { path = exe });
        bool changed;
        int reset;

        foreach (var h in new[]{ rtx, rx, noDxr }) {
            reset = ArcRt.Run(home,p,h.Preferred,null,out changed);
            need(reset == 0 && !changed && !p.arcRtReset,"M4 " + h.Preferred.name + ": nothing written, nothing marked");
        }
        need(all.Select(f => File.ReadAllBytes(f)).Zip(allBytes,(a,b) => a.SequenceEqual(b)).All(x => x),"M4 every file byte for byte on NVIDIA and AMD");

        using (new FileStream(fileOf(held),FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
            reset = ArcRt.Run(home,p,b580.Preferred,null,out changed);
        }
        need(reset == 3 && !changed && !p.arcRtReset,"M3 a held file: the others reset, no mark (" + reset + ")");
        need(modeOf(own) == "off" && blockOf(own) == "off" && modeOf(fileOf(asRecommended)) == "off" && blockOf(fileOf(asRecommended)) == "off"
            && modeOf(fileOf(nul)) == "off","M1 no key, null and dxr as recommended: off, the block too");
        var rest = read(fileOf(asRecommended));
        need(rest.Get("upscaler") as string == "xess" && rest.Get("dlss_mode") as string == "performance"
            && ((Dictionary<string,object>)rest.Get("recommended")).Get("dlss_mode") as string == "performance","M1 the rest of the file kept");
        need(kept.Select(f => File.ReadAllBytes(f)).Zip(keptBytes,(a,b) => a.SequenceEqual(b)).All(x => x),"M1 the player's off, console and dxr over a block that says off: byte for byte");
        reset = ArcRt.Run(home,p,b580.Preferred,null,out changed);
        need(reset == 1 && changed && p.arcRtReset && modeOf(fileOf(held)) == "off","M3 the held file reset at the next start, then the mark (" + reset + ")");

        var player = GraphicsSettings.LoadFile(fileOf(asRecommended));
        player.RayTracingMode = "dxr";
        player.Save(Path.GetDirectoryName(fileOf(asRecommended)),"launcher");
        for (int start = 0; start < 2; start++) {
            reset = ArcRt.Run(home,p,b580.Preferred,null,out changed);
            need(reset == 0 && !changed && modeOf(fileOf(asRecommended)) == "dxr","M2 turned on again: kept at start " + (start + 2) + " (" + modeOf(fileOf(asRecommended)) + ")");
        }
        var unmarked = new Preferences { onboarded = true, language = "en" };
        unmarked.library.AddRange(p.library);
        reset = ArcRt.Run(home,unmarked,b580.Preferred,null,out changed);
        need(reset == 0 && changed && unmarked.arcRtReset && modeOf(fileOf(asRecommended)) == "dxr","M2 the player's dxr over the reset's block kept, an unmarked profile too");

        Func<string,string> standIn = exe => {
            string folder = Path.Combine(root,"arcrt46-" + Path.GetFileNameWithoutExtension(exe));
            Directory.CreateDirectory(folder);
            File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),
                "<Game><ExecutableList><Executable Name='" + exe + "' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(folder,exe),"a stand-in, not a title");
            return Path.Combine(folder,exe);
        };
        const string id = "ray_tracing_mode";
        Func<Shell,GameEntry,SettingRow> row = (s,entry) => {
            s.current = entry;
            var shown = s.RowDrawn(id);
            need(shown != null && s.pane.Rows.Values.Count(r => r.Now.Label == s.M("menu.rt")) == 1 && shown.Now.Kind == RowKind.Switch && shown.Now.Free,"W1 one ray tracing row, a free switch");
            return shown.Now;
        };
        Func<Shell,int> lines = s => s.RowSaid(id).Count(line => line == s.T("arcRtOff"));
        string windowHome = Path.Combine(root,"arcrt46-window");
        if (Directory.Exists(windowHome)) Directory.Delete(windowHome,true);
        Directory.CreateDirectory(windowHome);
        var wp = new Preferences { onboarded = true, language = "en" };
        var shell = ShellIn(windowHome,wp);
        shell.hardware = b580;
        var game = shell.AddGame(standIn("arc.exe"));
        var rt = row(shell,game);
        string gameHome = shell.TitleHome(game);
        need(GraphicsSettings.Load(gameHome).RayTracingMode == "off","W1 a new game on an Intel card starts off (" + GraphicsSettings.Load(gameHome).RayTracingMode + ")");
        need(rt.At == 0,"W1 Off shown, On free");
        need(lines(shell) == 1,"W1 the line in its help on an Intel card (" + lines(shell) + ")");
        shell.RowChoose(id,1);
        rt = row(shell,game);
        need(GraphicsSettings.Load(gameHome).RayTracingMode == "dxr" && rt.At == 1 && lines(shell) == 1,"W1 turned on by the player: written, shown, the line kept");
        shell.hardware = rtx;
        var other = shell.AddGame(standIn("rtx.exe"));
        rt = row(shell,other);
        need(GraphicsSettings.Load(shell.TitleHome(other)).RayTracingMode == "dxr" && rt.At == 1 && lines(shell) == 0,
            "W1 on an NVIDIA card: on as before, no line (" + lines(shell) + ")");

        string startHome = Path.Combine(root,"arcrt46-start");
        if (Directory.Exists(startHome)) Directory.Delete(startHome,true);
        Directory.CreateDirectory(startHome);
        write(GraphicsSettings.PathIn(startHome),doc("dxr","dxr"));
        var sp = new Preferences { onboarded = true, language = "en", lastVersion = "0.3.0" };
        var next = new Shell(startHome,sp,false);
        next.hardware = b580;
        next.SettleForHardware(b580);
        need(sp.arcRtReset && GraphicsSettings.Load(startHome).RayTracingMode == "off" && blockOf(GraphicsSettings.PathIn(startHome)) == "off",
            "W2 the start resets once and marks (" + GraphicsSettings.Load(startHome).RayTracingMode + ")");

        need(InterfaceLanguages.Bundled.Length == 9,"T1 nine languages");
        foreach (string code in InterfaceLanguages.Bundled) {
            var l = new Locale(code,code);
            need(l.Strings.ContainsKey("arcRtOff") && l.T("arcRtOff").StartsWith("Intel Arc",StringComparison.Ordinal),"T1 " + code + ": the line");
        }
        need(new Locale("en","en").T("arcRtOff") == "Intel Arc: ray tracing off by default.","T1 the English line");
        Console.WriteLine("arcRt46: Intel Arc off by default (first start, recommended, every built-in preset), NVIDIA and AMD as before; reset once on an Intel card"
            + " (no key, null, dxr as recommended), the player's choices byte for byte, a held file tried again, nothing on other cards; turned on again kept;"
            + " the line in the row's help on Intel only, On free; the start's settle resets and marks; the line in nine languages");
    }
}
}
