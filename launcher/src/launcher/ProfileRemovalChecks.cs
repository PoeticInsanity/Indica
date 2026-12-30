// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

namespace Coroq {
internal static class ProfileRemovalChecks {
    const string Title = "4F1A22C0", Config = "00000000-0000-0000-0000-00004f1a22c0", Player = "0123456789ab";
    static readonly string[] Real = new[]{ Environment.SpecialFolder.ApplicationData,Environment.SpecialFolder.LocalApplicationData }
        .Select(f => Path.Combine(Environment.GetFolderPath(f),ProductNames.Product)).ToArray();
    static string scene = "start";
    static int scenes;
    static readonly List<string> links = new List<string>();

    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("profileRemoval (" + scene + "): " + what); }
    static bool IsReal(string path) { return Real.Any(real => Files.Within(path,real) || Files.Within(real,path)); }
    static Dictionary<string,string> State(string folder,string without = null) {
        return Directory.GetFiles(folder,"*",SearchOption.AllDirectories).Select(f => f.Substring(folder.Length + 1)).Where(f => without == null || !f.StartsWith(without + "\\",StringComparison.OrdinalIgnoreCase))
            .ToDictionary(f => f,f => Convert.ToBase64String(File.ReadAllBytes(Path.Combine(folder,f))),StringComparer.OrdinalIgnoreCase);
    }
    static bool Same(Dictionary<string,string> a,Dictionary<string,string> b) { return a.Count == b.Count && a.All(p => b.ContainsKey(p.Key) && b[p.Key] == p.Value); }
    static bool Junction(string link,string target) { if (!CliPromiseChecks.Junction(link,target)) return false; links.Add(link); return true; }
    static void Tidy(string root) {
        foreach (string link in links.Where(Directory.Exists)) Directory.Delete(link);
        links.Clear();
        foreach (string file in Directory.GetFiles(root,"*",SearchOption.AllDirectories)) File.SetAttributes(file,FileAttributes.Normal);
    }
    static long Size(string folder) { return Directory.GetFiles(folder,"*",SearchOption.AllDirectories).Sum(f => new FileInfo(f).Length); }
    static void Put(string file,int size) {
        Directory.CreateDirectory(Path.GetDirectoryName(file));
        File.WriteAllBytes(file,Enumerable.Range(0,size).Select(i => (byte)(i * 7 + file.Length)).ToArray());
    }

    sealed class Pc {
        internal readonly string Root, Roaming, Local, Home, Near, Bin, Games;
        internal readonly List<string> Sent = new List<string>();
        internal string Refuses;
        internal Pc(string root,string name) {
            scene = name;
            Root = Path.Combine(root,"\u00e9 " + ++scenes); Roaming = Path.Combine(Root,"R"); Local = Path.Combine(Root,"L"); Bin = Path.Combine(Root,"bin"); Games = Path.Combine(Root,"Jeux");
            Home = Path.Combine(Roaming,ProductNames.Product); Near = Path.Combine(Local,ProductNames.Product);
            foreach (string path in new[]{ Home,Near }) Need(!IsReal(path) && Files.Within(path,Root),"aims at the real folders of this computer");
        }
        internal string Data { get { return Path.Combine(Near,"data"); } }
        internal string Cache { get { return Path.Combine(Near,"cache"); } }
        internal string Own { get { return Path.Combine(Near,"profiles",Player); } }
        internal static string Saves(string data,params string[] names) {
            foreach (string name in names) SaveChecks.Save(Path.Combine(data,Title,"saves",SaveFiles.User,Config),name,"Partie " + name,1,1200,(byte)name[7]);
            return data;
        }
        internal void Settings(Dictionary<string,object> value) { File.WriteAllText(Path.Combine(Home,"settings"),new JavaScriptSerializer().Serialize(value)); }
        internal Dictionary<string,object> Usual() {
            return new Dictionary<string,object> { {"data",Data}, {"cache",Cache}, {"saveCopy",Path.Combine(Root,"Copies")}, {"library",new[]{ new Dictionary<string,object> { {"path",Path.Combine(Games,"Un jeu","game.exe")} } }},
                {"profiles",new[]{ new Dictionary<string,object> { {"id",Player}, {"folder",Own} } }} };
        }
        internal Pc Fill() {
            foreach (string file in new[]{ "graphics.json","launcher.log",@"agent\backups\1.json",@"presets\Le mien.json",@"snapshots\1.zip",@"profiles\" + Player + @"\graphics.json" }) Put(Path.Combine(Home,file),300);
            foreach (string file in new[]{ "notice.json",".indica-moved",@"mods\hud.dll",@"fonts\a.ttf",@"updates\1.zip",@"settings\note",@"data-save-copies\" + Title + @"\1.zip",@"profiles\" + Player + @"\snapshots\2.zip",
                KelvaroqImport.StageName + @"\a",ProductNames.Marker + Player + @"\b",FormerFolders.BackupPrefix + @"1\c" }) Put(Path.Combine(Near,file),700);
            Put(Path.Combine(Cache,@"ab\cd\1.bin"),5000); Put(Path.Combine(Cache,"pipelines.bin"),9000);
            File.SetAttributes(Path.Combine(Cache,"pipelines.bin"),FileAttributes.ReadOnly);
            Saves(Data,"SARC0001","SARC0002","SARC0003"); Saves(Path.Combine(Own,"data"),"SARC0004","SARC0005");
            Put(Path.Combine(Games,"Un jeu","game.exe"),400); Put(Path.Combine(Root,"Copies","1.zip"),400);
            Settings(Usual());
            return this;
        }
        internal ProfileRemoval Look(bool busy = false) { return ProfileRemoval.Look(Roaming,Local,() => busy); }
        internal string Take(string item) {
            Need(!IsReal(item) && Files.Within(item,Root),"sends a real folder of this computer: " + item);
            Sent.Add(item);
            if (Refuses != null) return Refuses;
            Directory.CreateDirectory(Bin);
            Directory.Move(item,Path.Combine(Bin,Sent.Count.ToString()));
            return null;
        }
        internal string Kept(ProfileRemoval found) { return String.Join(" ",found.Left.Select(k => k.Reason + ":" + k.Path.Substring(Root.Length + 1)).OrderBy(k => k,StringComparer.Ordinal)); }
    }

    static void Everything(string root) {
        var pc = new Pc(root,"everything").Fill();
        var home = State(pc.Home); var near = State(pc.Near,"cache"); var games = State(pc.Games); var copies = State(Path.Combine(pc.Root,"Copies"));
        long cache = Size(pc.Cache), all = Size(pc.Home) + Size(pc.Near);
        var found = pc.Look();
        Need(!found.Held && !found.Nothing && found.Left.Count == 0,"all of it is ours: " + pc.Kept(found));
        Need(found.Saves == 5 && SaveFiles.List(pc.Data).Count == 3 && SaveFiles.List(Path.Combine(pc.Own,"data")).Count == 2,"as many saves as the launcher lists: " + found.Saves);
        Need(found.CacheBytes == cache && found.Bytes == all - cache,"the sizes: " + found.Bytes + " and " + found.CacheBytes);
        Need(Same(State(pc.Home),home) && pc.Sent.Count == 0,"looking changes nothing");
        found.Run(() => false,pc.Take);
        Need(found.Outcome == "uninstalledRemoved" && found.Left.Count == 0 && !Directory.Exists(pc.Home) && !Directory.Exists(pc.Near),"nothing of ours is left: " + pc.Kept(found));
        Need(pc.Sent.Count == 2 && Same(State(Path.Combine(pc.Bin,"1")),home) && Same(State(Path.Combine(pc.Bin,"2")),near),"both folders in the bin in one piece, without the cache");
        Need(Same(State(pc.Games),games) && Same(State(Path.Combine(pc.Root,"Copies")),copies),"the games and the player's copies");
    }
    static void Nothing(string root) {
        var pc = new Pc(root,"nothing");
        var found = pc.Look();
        found.Run(() => false,pc.Take);
        Need(found.Nothing && found.Outcome == null && pc.Sent.Count == 0,"no folder at all");
        Directory.CreateDirectory(pc.Home); Directory.CreateDirectory(Path.Combine(pc.Near));
        found = pc.Look();
        Need(found.Nothing,"two empty folders");
        found.Run(() => false,pc.Take);
        Need(pc.Sent.Count == 0 && !Directory.Exists(pc.Home) && !Directory.Exists(pc.Near) && found.Left.Count == 0,"empty folders do not go through the bin");
    }
    static void Refused(string root) {
        var pc = new Pc(root,"the bin refuses").Fill();
        var home = State(pc.Home); var near = State(pc.Near,"cache");
        pc.Refuses = RecycleBin.NoBin;
        var found = pc.Look();
        found.Run(() => false,pc.Take);
        Need(found.Outcome == "uninstalledLeft" && pc.Kept(found) == @"Bin:L\Indica Bin:R\Indica","said: " + pc.Kept(found));
        pc.Refuses = "0x80270028"; found = pc.Look(); found.Run(() => false,pc.Take);
        Need(pc.Kept(found) == @"Use:L\Indica Use:R\Indica","another reason is another word: " + pc.Kept(found));
        Need(Same(State(pc.Home),home) && Same(State(pc.Near),near) && SaveFiles.List(pc.Data).Count == 3,"settings and saves whole, where they were");
    }
    static void Links(string root) {
        var pc = new Pc(root,"links").Fill();
        string skins = Path.Combine(pc.Root,"Skins"), store = Path.Combine(pc.Root,"Store"), cache = Path.Combine(pc.Near,"cache-2");
        Put(Path.Combine(skins,"a.dds"),900); Put(Path.Combine(store,"b.bin"),900);
        if (!Junction(Path.Combine(pc.Near,"mods","skins"),skins) || !Junction(cache,store)) { Console.WriteLine("profileRemoval: no junction made here (mklink /J): those cases not run"); return; }
        var outside = State(skins); var stored = State(store); var mods = State(Path.Combine(pc.Near,"mods"));
        var found = pc.Look();
        string kept = @"Chosen:L\Indica\cache-2 Chosen:L\Indica\mods";
        Need(pc.Kept(found) == kept && found.Saves == 5,"a folder with a link stays: " + pc.Kept(found));
        found.Run(() => false,pc.Take);
        Need(pc.Kept(found) == kept && String.Join(" ",Directory.GetFileSystemEntries(pc.Near).Select(Path.GetFileName).OrderBy(n => n,StringComparer.Ordinal)) == "cache-2 mods","and nothing else: " + pc.Kept(found));
        Need(Same(State(skins),outside) && Same(State(store),stored) && Same(State(Path.Combine(pc.Near,"mods")),mods),"behind the links nothing changes");
        Need(!Directory.Exists(pc.Home) && pc.Sent.Contains(pc.Home) && pc.Sent.Contains(pc.Data),"the rest goes");

        foreach (bool parent in new[]{ false,true }) {
            pc = new Pc(root,parent ? "the profile behind a link" : "our folder behind a link").Fill();
            string link = parent ? pc.Local : pc.Near, away = Path.Combine(pc.Root,"Ailleurs");
            Directory.Move(link,away);
            Need(Junction(link,away),"a junction");
            var real = State(away);
            found = pc.Look();
            found.Run(() => false,pc.Take);
            Need(pc.Kept(found) == @"Chosen:L\Indica" && Same(State(away),real) && pc.Sent.Single() == pc.Home,"stays whole: " + pc.Kept(found));
        }
    }
    static void Chosen(string root) {
        var pc = new Pc(root,"folders of the player").Fill();
        string data = Pc.Saves(Path.Combine(pc.Games,"Indica-data"),"SARC0006","SARC0007"), cache = Path.Combine(pc.Root,"Indica-cache"), own = Path.Combine(pc.Games,"Indica-profiles",Player), game = Path.Combine(pc.Near,"mods","Un autre","game.exe"),
            videos = Path.Combine(pc.Near,"Mes vid\u00e9os");
        Put(Path.Combine(cache,"1.bin"),900); Pc.Saves(Path.Combine(own,"data"),"SARC0008"); Put(game,900); Put(Path.Combine(videos,"1.mp4"),900);
        var settings = pc.Usual();
        settings["data"] = data; settings["cache"] = cache + "\\"; settings["saveCopy"] = Path.Combine(pc.Home,"presets","copies");
        settings["library"] = new[]{ new Dictionary<string,object> { {"path",game} } }; settings["profiles"] = new[]{ new Dictionary<string,object> { {"id",Player}, {"folder",own} } };
        pc.Settings(settings);
        var outside = State(pc.Games); var stored = State(cache); var mods = State(Path.Combine(pc.Near,"mods")); var filmed = State(videos); var presets = State(Path.Combine(pc.Home,"presets"));
        var found = pc.Look();
        string kept = @"Chosen:Indica-cache Chosen:Jeux\Indica-data Chosen:Jeux\Indica-profiles\" + Player + @" Chosen:L\Indica\Mes vid" + "\u00e9" + @"os Chosen:L\Indica\mods Chosen:R\Indica\presets";
        Need(pc.Kept(found) == kept && found.Saves == 5,"they are named: " + pc.Kept(found) + ", " + found.Saves + " saves");
        found.Run(() => false,pc.Take);
        Need(found.Outcome == "uninstalledPartly" && pc.Kept(found) == kept && Same(State(pc.Games),outside) && Same(State(cache),stored) && Same(State(Path.Combine(pc.Near,"mods")),mods) && Same(State(videos),filmed) &&
            Same(State(Path.Combine(pc.Home,"presets")),presets),"and none of them is touched");
        Need(Directory.GetFileSystemEntries(pc.Near).Length == 2 && Directory.GetFileSystemEntries(pc.Home).Length == 1 && pc.Sent.All(item => !Files.Within(item,pc.Games)),"the rest goes");
    }
    static void SavesInACache(string root) {
        foreach (bool said in new[]{ true,false }) {
            var pc = new Pc(root,said ? "saves in a folder named cache, by choice" : "saves in a folder named cache").Fill();
            Pc.Saves(pc.Cache,"SARC0006","SARC0007");
            var settings = pc.Usual();
            if (said) settings["data"] = pc.Cache;
            pc.Settings(settings);
            var cache = State(pc.Cache);
            var found = pc.Look();
            Need(found.Saves == (said ? 5 : 7) && found.CacheBytes == 0,"never counted as a cache: " + found.Saves + " saves, " + found.CacheBytes + " bytes");
            found.Run(() => false,pc.Take);
            if (said) Need(pc.Kept(found) == @"Chosen:L\Indica\cache" && Same(State(pc.Cache),cache),"it stays: " + pc.Kept(found));
            else Need(found.Left.Count == 0 && Same(State(Path.Combine(pc.Bin,"2","cache")),cache),"it goes to the bin with the rest: " + pc.Kept(found));
        }
    }
    static void Untouched(string root) {
        var pc = new Pc(root,"in use, or not readable").Fill();
        var home = State(pc.Home); var near = State(pc.Near);
        Action<ProfileRemoval,string> need = (found,what) => {
            found.Run(() => false,pc.Take);
            Need(found.Held && !found.Nothing && pc.Sent.Count == 0 && Same(State(pc.Near),near),what);
        };
        need(pc.Look(true),"a game or another copy is open");
        var late = pc.Look();
        late.Run(() => true,pc.Take);
        need(late,"one was opened after the question");
        Need(Same(State(pc.Home),home),"the settings too");
        string file = Path.Combine(pc.Home,"settings");
        foreach (string text in new[]{ "","null","[1]","{\"data\":\"" }) { File.WriteAllText(file,text); need(pc.Look(),"settings that cannot be read: " + text); }
        pc.Settings(pc.Usual());
        using (File.Open(file,FileMode.Open,FileAccess.Read,FileShare.None)) need(pc.Look(),"settings another program holds");
        string second = Path.Combine(pc.Near,"settings","settings");
        File.WriteAllText(second,"{"); near = State(pc.Near); need(pc.Look(),"the settings of the other place");
    }
    static void InUse(string root) {
        var pc = new Pc(root,"a cache in use").Fill();
        var cache = State(pc.Cache);
        ProfileRemoval found;
        using (File.Open(Path.Combine(pc.Cache,"pipelines.bin"),FileMode.Open,FileAccess.Read,FileShare.None)) {
            found = pc.Look();
            found.Run(() => false,pc.Take);
        }
        Need(pc.Kept(found) == @"Use:L\Indica\cache" && Same(State(pc.Cache),cache) && Directory.GetFileSystemEntries(pc.Near).Length == 1,"it stays whole, alone: " + pc.Kept(found));
        found = pc.Look();
        found.Run(() => false,pc.Take);
        Need(found.Left.Count == 0 && !Directory.Exists(pc.Near),"it goes the next time");
    }
    static void Bin(string root) {
        scene = "the Recycle Bin";
        const int Kept = 0x282, Gone = 0x202;
        var guardian = new RecycleBin.Guardian();
        Need(guardian.PreDeleteItem(Kept,IntPtr.Zero) == 0 && !guardian.Refused,"what Windows can keep");
        Need(guardian.PreDeleteItem(Gone,IntPtr.Zero) < 0 && guardian.Refused && guardian.PreDeleteItem(Kept,IntPtr.Zero) < 0,"what it would delete for good is stopped, and all that follows");
        string nowhere = RecycleBin.Put(Path.Combine(root,"nowhere"));
        Need(nowhere != null && nowhere != RecycleBin.NoBin,"a folder that is not there is not said to be in the bin: " + nowhere);
    }

    internal static void Run(string root) {
        Need(Real.All(IsReal) && IsReal(Path.Combine(Real[0],"settings")) && IsReal(Path.GetDirectoryName(Real[1])) && !IsReal(root),"the guard against the real folders");
        try { Everything(root); Nothing(root); Refused(root); Links(root); Chosen(root); SavesInACache(root); Untouched(root); InUse(root); Bin(root); }
        finally { Tidy(root); }
        Console.WriteLine("profileRemoval: " + scenes + " profiles: settings and saves to the Recycle Bin or left whole, the cache erased, never a link followed nor a folder the player chose, nothing while Coroq is open: OK");
    }
}
}
