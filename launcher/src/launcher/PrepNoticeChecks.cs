// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;

namespace Coroq {
internal sealed partial class Shell {
    internal static void PrepNoticeChecks(string root,string home) {
        UiContext();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("prepNotice: " + what); };
        var titles = new[]{ Path.Combine(root,"title-notice-a"), Path.Combine(root,"title-notice-b") };
        foreach (string t in titles) {
            Directory.CreateDirectory(t);
            File.WriteAllText(Path.Combine(t,"MicrosoftGame.config"),
                "<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(t,"title.exe"),"a stand-in, not a title");
        }
        string key = Product.Build().cache_digest;
        need(key == "cache-key-2","the stand-in package's key: " + (key ?? "none"));
        Func<string,Hardware> machine = driver => new Hardware { gpus = new[]{ new Gpu { name = "NVIDIA Quadro RTX 4000", vendor = 0x10DE, fl12 = true, driver = driver } } };
        Func<GameEntry,string> cause = x => { var s = ShaderState.Of(new ShaderFacts { Game = x, Available = true }); return s.Phase == ShaderPhase.Rebuild ? s.Cause : null; };
        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code, prepLevel = "essential" };
            var shell = ShellIn(home,p);
            var g = shell.AddGame(Path.Combine(titles[0],"title.exe"));
            var h = shell.AddGame(Path.Combine(titles[1],"title.exe"));
            foreach (var x in new[]{ g, h }) { x.shaders = "ready"; x.shaderBuild = "engine-b"; x.shaderCache = key; x.shaderDriver = "566.36"; x.pipelines = 1000; x.prepared = 1000; }
            need(shell.T("playNewEngine").Length > 0 && shell.T("playNewDriver").Length > 0 && shell.T("playNewEngine") != shell.T("playNewDriver"),code + ": the words of the two causes");
            need(shell.Outdated(machine("566.36")).Count == 0 && g.staleBy == null && cause(g) == null,code + ": prepared under this key and driver: nothing said");
            g.shaderCache = "cache-key-1";
            var stale = shell.Outdated(null);
            need(stale.Count == 1 && stale[0] == g && cause(g) == "engine" && h.staleBy == null,code + ": the engine named for the game it made stale");
            var driverStale = shell.Outdated(machine("572.16"));
            need(driverStale.Count == 1 && driverStale[0] == h && cause(h) == "driver",code + ": the driver named for the other");
            g.prepared = 400;
            need(cause(g) == null,code + ": partly made: no longer said");
            h.shaders = "ready"; h.prepared = 1000;
            need(cause(h) == null,code + ": made: nothing said");
            FolderChecks(shell,h,machine,cause,code,need);
        }
        Console.WriteLine("prepNotice: a new engine or a new driver named as the cause of a preparation to make again, until it has begun, nine languages; the engine run from another folder on an NVIDIA card too, never on the others");
    }
    static void FolderChecks(Shell shell,GameEntry g,Func<string,Hardware> machine,Func<GameEntry,string> cause,string code,Action<bool,string> need) {
        const string Off = "COROQ_PREP_PER_FOLDER";
        string kept = Environment.GetEnvironmentVariable(Off);
        var here = machine("572.16");
        var other = new Hardware { gpus = new[]{ new Gpu { name = "AMD Radeon RX 7600", vendor = 0x1002, fl12 = true, driver = "572.16" } } };
        g.staleBy = null; g.shaderPlace = null; g.shaderDriver = "572.16";
        try {
            EngineFolderProbe = @"D:\one\native";
            need(shell.Outdated(null).Count == 0 && g.shaderPlace == null,code + ": the folder kept before the card is known");
            need(shell.Outdated(here).Count == 0 && g.shaders == "ready" && g.shaderPlace != null,code + ": ready by a version that kept no folder: takes this one");
            string first = g.shaderPlace;
            EngineFolderProbe = @"d:\ONE\Native";
            need(shell.Outdated(here).Count == 0 && g.shaderPlace == first,code + ": the same folder in other letters");
            EngineFolderProbe = @"D:\two\native";
            need(shell.Outdated(other).Count == 0 && g.shaders == "ready",code + ": another folder without an NVIDIA card: nothing to prepare again");
            Environment.SetEnvironmentVariable(Off,"0");
            need(shell.Outdated(here).Count == 0 && g.shaders == "ready",code + ": " + Off + "=0: the folder still looked at");
            Environment.SetEnvironmentVariable(Off,null);
            var stale = shell.Outdated(here);
            need(stale.Count == 1 && stale[0] == g && cause(g) == "folder",code + ": another folder: to prepare again, and why");
            var again = Files.Json.Deserialize<GameEntry>(Files.Json.Serialize(g)); again.Validate();
            need(again.staleBy == "folder" && again.shaderPlace == first,code + ": lost by a restart of the launcher");
            shell.ReportOutdated(new List<GameEntry>(),true,stale);
            need(shell.outdatedTitle == shell.T("folderChangedTitle") && shell.T("playNewFolder") != shell.T("playNewEngine"),code + ": the title of the notice: " + shell.outdatedTitle);
            shell.Stamp(g,here); g.shaders = "ready"; g.staleBy = null;
            need(g.shaderPlace != first && shell.Outdated(here).Count == 0,code + ": prepared in the new folder, and still to prepare");
        } finally { EngineFolderProbe = null; Environment.SetEnvironmentVariable(Off,kept); }
    }
}
}
