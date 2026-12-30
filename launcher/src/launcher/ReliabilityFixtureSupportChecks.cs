// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
// Disposable, synthetic launcher-tree fixture for 0.4.0 reliability tests.
// Everything it creates lives below one unique folder under the caller's test
// root; it never reads or writes a live profile, save folder, installation or
// the real QoL/mod stores.
internal sealed class ReliabilityFixture : IDisposable {
    internal readonly string Root, Home, Local, Data, Cache, History, Install;
    internal readonly Preferences Prefs;
    bool disposed;

    internal ReliabilityFixture(string parent,string name) {
        if (String.IsNullOrEmpty(parent) || String.IsNullOrEmpty(name)) throw new ArgumentException("fixture parent/name");
        string parentFull = Files.Full(parent);
        Root = Path.Combine(parentFull,name);
        if (!Files.Within(Root,parentFull) || Files.Names.Equals(Root,parentFull)) throw new ArgumentException("fixture outside parent");
        if (Directory.Exists(Root)) Files.RemoveTree(Root);
        Home = Path.Combine(Root,"Roaming","Indica");
        Local = Path.Combine(Root,"Local");
        Data = Path.Combine(Root,"Data");
        Cache = Path.Combine(Root,"Cache");
        History = Path.Combine(Home,"snapshots");
        Install = Path.Combine(Root,"Install");
        Directory.CreateDirectory(Home);
        Directory.CreateDirectory(Local);
        Directory.CreateDirectory(Data);
        Directory.CreateDirectory(Cache);
        Directory.CreateDirectory(History);
        Directory.CreateDirectory(Install);
        Prefs = new Preferences { data = Data, cache = Cache, language = "en" };
        Prefs.Write(Home);
    }

    internal string SettingsFile { get { return Path.Combine(Home,"settings"); } }
    internal string PresetsFolder { get { return Path.Combine(Home,"presets"); } }
    internal string KeybindsFile { get { return Path.Combine(Home,"keybinds",KeybindProfiles.FileName); } }
    internal string QolStore { get { return Path.Combine(Local,"Indica","qol"); } }
    internal string ModsFolder { get { return Path.Combine(Local,"Indica","mods"); } }
    internal string SaveProvider { get { return Path.Combine(Data,"4F1A22C0","saves",SaveFiles.User,"00000000-0000-0000-0000-00004f1a22c0"); } }
    internal string Graphics(string gameKey) { return Path.Combine(Home,"games",gameKey,"graphics.json"); }
    internal string Overlay(string gameKey) { return Path.Combine(Home,"games",gameKey,"overlay.toml"); }

    internal string Resolve(string relative) {
        if (String.IsNullOrEmpty(relative) || Path.IsPathRooted(relative) || relative.IndexOf(':') >= 0) throw new ArgumentException("relative fixture path expected");
        string full = Path.GetFullPath(Path.Combine(Root,relative.Replace('/','\\')));
        if (!Files.Within(full,Root) || Files.Names.Equals(full,Root)) throw new ArgumentException("fixture path escapes root");
        return full;
    }

    internal string Confine(string path) {
        if (String.IsNullOrEmpty(path)) throw new ArgumentException("fixture path");
        string full = Path.GetFullPath(path);
        if (!Files.Within(full,Root) || Files.Names.Equals(full,Root)) throw new ArgumentException("path is outside the fixture: " + path);
        return full;
    }

    internal ReliabilityFixture Seed() {
        Prefs.library = new List<GameEntry>();
        Prefs.mods = new List<string> { "SyntheticMod.dll" };
        Prefs.scriptHooks = new List<string>();
        Prefs.Write(Home);
        const string game = "1111111111111111";
        WriteText(Graphics(game),"{\"upscaler\":\"dlss\",\"version\":1}\n");
        WriteText(Overlay(game),"[overlay]\nkey = \"Insert\"\n");
        WriteText(Path.Combine(PresetsFolder,"Fixture.json"),"{\"format\":\"coroq-preset\",\"version\":1,\"name\":\"Fixture\",\"settings\":{}}\n");
        WriteText(KeybindsFile,"{\"schema\":1,\"profiles\":[],\"my\":null}\n");
        WriteText(Path.Combine(QolStore,"state.json"),"{\"schema\":1,\"items\":[{\"id\":\"fairraces\",\"enabled\":true}]}\n");
        WriteText(Path.Combine(QolStore,"live","Synthetic.ini"),"enabled=1\n");
        WriteText(Path.Combine(QolStore,"parked","fairraces","FairRaces.ini"),"user=kept\n");
        WriteText(Path.Combine(QolStore,"native","Homestead","user-data.txt"),"owned=kept\n");
        WriteBytes(Path.Combine(QolStore,"native","homestead.dll"),new byte[]{ 1,2,3,4 });
        WriteText(Path.Combine(ModsFolder,"notes.txt"),"mods=1\n");
        WriteBytes(Path.Combine(ModsFolder,"SyntheticMod.dll"),new byte[]{ 0x4D,0x5A,1,2,3 });
        SaveChecks.Save(SaveProvider,"SARC0042","Synthetic Harbor",1,1024,9);
        return this;
    }

    internal void WriteText(string path,string text) {
        string full = Confine(path);
        Directory.CreateDirectory(Path.GetDirectoryName(full));
        File.WriteAllText(full,text,new UTF8Encoding(false));
    }

    internal void WriteBytes(string path,byte[] bytes) {
        string full = Confine(path);
        Directory.CreateDirectory(Path.GetDirectoryName(full));
        File.WriteAllBytes(full,bytes);
    }

    internal string ReadText(string path) { return File.ReadAllText(Confine(path),Encoding.UTF8); }

    internal string DigestText(string folder) { return ReliabilityFixture.Text(Digest(folder)); }

    internal SortedDictionary<string,string> Digest(string folder) {
        var result = new SortedDictionary<string,string>(StringComparer.OrdinalIgnoreCase);
        if (!Directory.Exists(folder)) return result;
        string root = Path.GetFullPath(folder).TrimEnd('\\');
        foreach (string file in Files.Tree(folder).Where(File.Exists)) {
            string rel = file.Substring(root.Length + 1).Replace('\\','/');
            using (var stream = File.OpenRead(file)) {
                long size = new FileInfo(file).Length;
                result[rel] = size.ToString(CultureInfo.InvariantCulture) + ":" + Files.Hash(stream);
            }
        }
        return result;
    }

    internal static string Text(SortedDictionary<string,string> digest) {
        if (digest == null) return "";
        return String.Join("\n",digest.Select(pair => pair.Key + "=" + pair.Value).ToArray());
    }

    internal static List<string> Differences(SortedDictionary<string,string> before,SortedDictionary<string,string> after) {
        var keys = new SortedSet<string>(StringComparer.OrdinalIgnoreCase);
        if (before != null) foreach (string key in before.Keys) keys.Add(key);
        if (after != null) foreach (string key in after.Keys) keys.Add(key);
        var changed = new List<string>();
        foreach (string key in keys) {
            string was = null, now = null;
            if (before != null) before.TryGetValue(key,out was);
            if (after != null) after.TryGetValue(key,out now);
            if (was == null || now == null || !String.Equals(was,now,StringComparison.Ordinal)) changed.Add(key);
        }
        return changed;
    }

    public void Dispose() {
        if (disposed) return;
        disposed = true;
        if (Directory.Exists(Root)) Files.RemoveTree(Root);
    }
}
}
