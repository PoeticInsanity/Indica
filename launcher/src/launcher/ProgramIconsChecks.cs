// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class ProgramIconsChecks {
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("programIcons: " + what); };
        string folder = Directory.CreateDirectory(Path.Combine(root,"program-icons")).FullName;
        foreach (string name in new[]{ "Coroq.exe", "coroq-desktop.exe", "changelog.json" }) File.WriteAllText(Path.Combine(folder,name),"");
        var told = new List<string>();
        ProgramIcons.Recorder = told.Add;
        try {
            ProgramIcons.DrawAgain(folder);
            need(told.OrderBy(n => n,StringComparer.Ordinal).SequenceEqual(new[]{ "Coroq.exe", "coroq-desktop.exe" }),"the programs of the folder: " + String.Join(", ",told));
            told.Clear(); ProgramIcons.DrawAgain(Path.Combine(folder,"none"));
            need(told.Count == 0,"a folder that is not there");
            Shell.ProgramIconsChecks(root,told,need);
        } finally { ProgramIcons.Recorder = null; }
        ProgramIcons.Tell(new[]{ Path.Combine(folder,"none.exe") });
        Console.WriteLine("programIcons: Windows is asked for the icons of our programs again at the first start after an update, and at no other start");
    }
}
internal sealed partial class Shell {
    internal static void ProgramIconsChecks(string root,List<string> told,Action<bool,string> need) {
        UiContext();
        foreach (var pair in new Dictionary<string,bool> { {"1.0.0",true}, {Product.Version,false}, {"",false} }) {
            string home = Directory.CreateDirectory(Path.Combine(root,"program-icons-" + pair.Key)).FullName;
            told.Clear();
            var shell = new Shell(home,new Preferences { onboarded = true, language = "en", lastVersion = pair.Key.Length == 0 ? null : pair.Key },false);
            need(told.Count > 0 == pair.Value && (told.Count == 0 || told.Contains("coroq-desktop.exe",StringComparer.OrdinalIgnoreCase)),
                "from " + (pair.Key.Length == 0 ? "no version" : pair.Key) + ": " + String.Join(", ",told));
        }
    }
}
}
