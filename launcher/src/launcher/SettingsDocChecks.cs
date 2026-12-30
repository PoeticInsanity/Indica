// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed partial class Shell {
    internal static void SettingsDocChecks(string home) {
        const string S = "settingsDoc";
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException(S + ": " + what); };
        string docs = GuideFolder();
        need(docs != null,"docs\\settings.md and docs\\settings.fr.md found beside the program or in the tree");
        var keys = ((Dictionary<string,object>)SettingsContractChecks.Contract()["keys"]).Keys.Where(k => !MenuMap.KeptBack.ContainsKey(k)).ToList();
        need(keys.Count > 30,"the contract's keys");
        foreach (string name in new[]{"settings.md","settings.fr.md"}) {
            string page = File.ReadAllText(Path.Combine(docs,name));
            need(page.StartsWith("# ",StringComparison.Ordinal),name + " starts with its title");
            var lacking = keys.Where(k => page.IndexOf("`" + k + "`",StringComparison.Ordinal) < 0).ToList();
            need(lacking.Count == 0,name + " lacks " + String.Join(", ",lacking));
            var early = MenuMap.KeptBack.Keys.Where(k => page.IndexOf("`" + k + "`",StringComparison.Ordinal) >= 0).ToList();
            need(early.Count == 0,name + " tells of what is not shown yet: " + String.Join(", ",early));
        }
        string package = Path.Combine(home,"settingsDoc-package"), inside = Path.Combine(package,"docs");
        Directory.CreateDirectory(inside);
        need(Mods.Guide(package,"en","settings") == null && Mods.Guide(null,"fr","settings") == null,"none in a build folder");
        File.WriteAllText(Path.Combine(inside,"settings.md"),"# Coroq settings files\n");
        need(Mods.Guide(package,"fr","settings") == Path.Combine(inside,"settings.md") && Mods.Guide(package,"en","settings") == Path.Combine(inside,"settings.md"),"English when the French is missing");
        File.WriteAllText(Path.Combine(inside,"settings.fr.md"),"# Fichiers de paramètres de Coroq\n");
        need(Mods.Guide(package,"fr","settings") == Path.Combine(inside,"settings.fr.md") && Mods.Guide(package,"de","settings") == Path.Combine(inside,"settings.md"),"French in French");
        need(Mods.Guide(package,"en") == null,"the mods guide is another file");
        Console.WriteLine("settingsDoc: every key of the contract in both pages of the guide, the guide found like the mods guide, English when a language has none");
    }
    internal static string GuideFolder() {
        var starts = new List<string> { Product.Base, Environment.CurrentDirectory };
        foreach (string start in starts) {
            for (var dir = start == null ? null : new DirectoryInfo(start); dir != null; dir = dir.Parent) {
                string docs = Path.Combine(dir.FullName,"docs");
                if (File.Exists(Path.Combine(docs,"settings.md")) && File.Exists(Path.Combine(docs,"settings.fr.md"))) return docs;
            }
        }
        return null;
    }
}
}
