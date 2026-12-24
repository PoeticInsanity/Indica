// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace Coroq {
internal static class KelvaroqImportChecks {
    const string Suite = "kelvaroqImport";
    static readonly string[] Legacy = { "Coroq", "Kelvaroq", "VODKA" };
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException(Suite + ": " + what); }
    static void Put(string path,string text) { Directory.CreateDirectory(Path.GetDirectoryName(path)); File.WriteAllText(path,text); }
    static string Digest(string file) {
        using (var sha = SHA256.Create())
        using (var stream = File.OpenRead(file))
            return String.Concat(sha.ComputeHash(stream).Select(b => b.ToString("x2")));
    }
    static string Print(string root) {
        if (!Directory.Exists(root)) return "<none>";
        var lines = new List<string>();
        foreach (string folder in Directory.GetDirectories(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase))
            lines.Add("D " + folder.Substring(root.Length));
        foreach (string file in Directory.GetFiles(root,"*",SearchOption.AllDirectories).OrderBy(p => p,StringComparer.OrdinalIgnoreCase)) {
            var info = new FileInfo(file);
            lines.Add("F " + file.Substring(root.Length) + "|" + info.Length + "|" + info.LastWriteTimeUtc.Ticks + "|" + Digest(file));
        }
        return String.Join("\n",lines);
    }
    static void Seed(string folder,string label) {
        Put(Path.Combine(folder,"settings"),"{\"schema_version\":2,\"library\":[{\"title\":\"" + label + "\"}]}");
        Put(Path.Combine(folder,"graphics.json"),"{\"format\":\"coroq-graphics\",\"version\":1,\"product\":\"coroq\"}");
        Put(Path.Combine(folder,"games","b.json"),"{\"format\": \"kelvaroq-graphics\",\"version\":1,\"product\":\"kelvaroq\"}");
        Put(Path.Combine(folder,"data","7952987A","saves","SARC0000~0","v1","slot"),"save-" + label);
        Put(Path.Combine(folder,"cache","series-x","pipelines","created-pipelines.bin"),"VICPSOS1" + label);
        Put(Path.Combine(folder,"cache","cache-key.txt"),new string('a',64) + "\n");
    }
    internal static void Run(string root) {
        string decoy = Path.Combine(root,"decoy"), roaming = Path.Combine(decoy,"Roaming"), local = Path.Combine(decoy,"Local");
        foreach (string place in new[]{ roaming, local })
            foreach (string name in Legacy) Seed(Path.Combine(place,name),name);
        Put(Path.Combine(roaming,"Coroq","session.lock"),"");
        Put(Path.Combine(local,"Kelvaroq","updates","update.json"),"{}");
        string before = Print(decoy);
        KelvaroqImport.Imported = true; KelvaroqImport.Library = true; KelvaroqImport.Elsewhere = true; KelvaroqImport.SavesKept = 7;
        KelvaroqImport.Stopped = true; KelvaroqImport.Trouble = new Problem("kelvaroqImportPartly",1,"x"); KelvaroqImport.Said.Add("stale");
        KelvaroqImport.Playing = () => false;
        KelvaroqImport.Run(roaming,local);
        Need(!KelvaroqImport.Imported && !KelvaroqImport.Library && !KelvaroqImport.Elsewhere && KelvaroqImport.SavesKept == 0 && !KelvaroqImport.Stopped
            && KelvaroqImport.Trouble == null && KelvaroqImport.Said.Count == 0,"Run clears the state and says nothing");
        Need(Print(decoy) == before,"Run leaves the Coroq, Kelvaroq and VODKA folders untouched");
        Need(!Directory.Exists(Path.Combine(roaming,"Indica")) && !Directory.Exists(Path.Combine(local,"Indica")),"no Indica folder is created by the inert import");
        string probe = Path.Combine(local,"Kelvaroq","games","b.json"), raw = File.ReadAllText(probe);
        Need(!KelvaroqImport.Ours(probe) && File.ReadAllText(probe) == raw,"Ours never rewrites a file in place");
        foreach (string name in Legacy) {
            string path = Path.Combine(local,name,"cache");
            Need(KelvaroqImport.Repoint(path,local,roaming) == path,"Repoint keeps " + name + " paths unchanged");
            Need(Leftovers.Spared(name) && Leftovers.Spared(name.ToUpperInvariant()),name + " is spared by cleanup");
        }
        Need(Leftovers.Spared(ProductNames.Product) && !Leftovers.Spared("Earlier"),"Indica is spared and other folders are not");
        Need(KelvaroqImport.Repoint(null,local,roaming) == null,"Repoint keeps null");
        Need(FormerFolders.Run(new Preferences(),Path.Combine(roaming,"Indica"),local,() => false,(a,b) => true,p => 1L << 40,DateTime.UtcNow).Count == 0
            && Print(decoy) == before,"FormerFolders.Run is inert");
        var leftovers = Leftovers.Find(new[]{ local,roaming }, new string[0], null);
        Need(leftovers.Count == 0,"Leftovers never offers Coroq, Kelvaroq or VODKA folders");
        Need(ForeignSaves.Named(roaming).Count == 0,"no foreign-save lookup reads Kelvaroq settings");
        Need(ForeignSaves.Candidates(new[]{ local,roaming }, new string[0]).Count == 0,"the foreign-save scan skips legacy folders");
        Need(Print(decoy) == before,"reads and scans leave every decoy byte and timestamp unchanged");
        string home = Path.Combine(root,"home","Indica"); Directory.CreateDirectory(home);
        string legacyCache = Path.Combine(local,"Kelvaroq","cache"), legacyData = Path.Combine(local,"Coroq","data");
        Put(Path.Combine(home,"settings"),"{\"schema_version\":2,\"cache\":\"" + legacyCache.Replace("\\","\\\\") + "\",\"data\":\"" + legacyData.Replace("\\","\\\\") + "\"}");
        var prefs = Preferences.Load(home);
        Need(Files.Names.Equals(prefs.cache,legacyCache) && Files.Names.Equals(prefs.data,legacyData),"Preferences.Load does not repoint legacy paths");
        Need(Print(decoy) == before,"Preferences.Load leaves every decoy untouched");
        foreach (string code in Locale.Codes) {
            var words = new Locale(code);
            Need(words.T("kelvaroqImportTitle").Contains(KelvaroqImport.Tool) && words.T("kelvaroqImport").Length > 0 && !words.T("kelvaroqImport").Contains(KelvaroqImport.Tool),code + ": the import notice");
            Need(new[]{ new Problem("kelvaroqImportOpen"),new Problem("kelvaroqImportPartly",3,"a.json"),new Problem("kelvaroqImportNoRoom","C:",900,100),new Problem("kelvaroqImportFailed","x") }
                .All(p => words.Error(p).Length > 20 && !words.Error(p).Contains("{")),code + ": what the import says");
        }
        Console.WriteLine(Suite + ": Option A: the Kelvaroq import is inert; Coroq, Kelvaroq and VODKA folders are never read, copied, repacked, repointed or offered for cleanup; locale texts kept");
    }
}
}
