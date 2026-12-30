// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;

namespace Coroq {
internal static class SaveChecks {
    const string TitleId = "4F1A22C0", Config = "00000000-0000-0000-0000-00004f1a22c0";
    static void Need(bool ok,string what) { if (!ok) throw new InvalidOperationException("saves: " + what); }
    static string Refused(Action action) {
        try { action(); } catch (Problem p) { return p.Message; }
        return null;
    }
    static byte[] Data(string name,int length,byte fill) {
        var data = new byte[length];
        for (int i = 0x180; i < length; i++) data[i] = (byte)(fill + i);
        Encoding.ASCII.GetBytes("ASAV").CopyTo(data,0);
        BitConverter.GetBytes(2).CopyTo(data,4);
        Encoding.ASCII.GetBytes(name).CopyTo(data,0x128);
        return data;
    }
    static byte[] Header(int dataLength,string caption) {
        var header = new byte[296];
        BitConverter.GetBytes(6).CopyTo(header,0);
        BitConverter.GetBytes(dataLength).CopyTo(header,4);
        Encoding.Unicode.GetBytes(caption).CopyTo(header,0x24);
        return header;
    }
    internal static string Save(string provider,string name,string caption,int version,int length,byte fill) {
        string container = Path.Combine(provider,SaveFiles.Folder(name)), dir = Path.Combine(container,"v" + version);
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(Path.Combine(dir,"0"),Data(name,length,fill));
        File.WriteAllBytes(Path.Combine(dir,"1"),Header(length,caption));
        File.WriteAllBytes(Path.Combine(dir,"manifest"),SaveFiles.Manifest(name,name,new[]{SaveFiles.DataBlob,SaveFiles.HeaderBlob}));
        return container;
    }
    internal static string Story(string provider,string name,string caption,int version,byte fill,DateTime saved,double progress) {
        string container = Save(provider,name,caption,version,4096,fill), header = Path.Combine(container,"v" + version,"1");
        var bytes = File.ReadAllBytes(header);
        BitConverter.GetBytes((uint)new DateTimeOffset(saved).ToUnixTimeSeconds()).CopyTo(bytes,SaveFiles.SavedAt);
        BitConverter.GetBytes((uint)(progress * UInt32.MaxValue)).CopyTo(bytes,SaveFiles.ProgressAt);
        File.WriteAllBytes(header,bytes);
        foreach (string file in Directory.GetFiles(container,"*",SearchOption.AllDirectories)) File.SetLastWriteTimeUtc(file,saved);
        return container;
    }
    static string Older(string provider,string name,string caption,int length,byte fill) {
        string dir = Path.Combine(provider,SaveFiles.FileName(name));
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(Path.Combine(dir,SaveFiles.FileName(SaveFiles.DataBlob)),Data(name,length,fill));
        File.WriteAllBytes(Path.Combine(dir,SaveFiles.FileName(SaveFiles.HeaderBlob)),Header(length,caption));
        File.WriteAllText(Path.Combine(dir,".display"),name);
        return dir;
    }
    static string Contents(string folder) {
        return String.Join("\n",Directory.GetFiles(folder,"*",SearchOption.AllDirectories).OrderBy(f => f,StringComparer.Ordinal)
            .Select(f => f.Substring(folder.Length) + " " + Convert.ToBase64String(File.ReadAllBytes(f))));
    }
    static Dictionary<string,string> HandMade(string provider,string name) {
        string container = Path.Combine(provider,SaveFiles.Folder(name)), folder = Path.GetFileName(container), version = Directory.GetDirectories(container,"v*").Single();
        var made = new List<string>();
        Action<string,string> copy = (from,to) => {
            foreach (string file in Directory.GetFiles(from,"*",SearchOption.AllDirectories)) {
                string target = to + file.Substring(from.Length);
                Directory.CreateDirectory(Path.GetDirectoryName(target)); File.Copy(file,target);
            }
            made.Add(to);
        };
        copy(provider,provider + " - Copie");
        copy(container,container + " - Copie"); copy(container,Path.Combine(provider,"Copie de " + folder));
        copy(container,Path.Combine(provider,"Backup",folder)); copy(version,Path.Combine(provider,"Old","v91"));
        copy(version,Path.Combine(provider,"v90")); copy(version,Path.Combine(provider,"v90 - Copie"));
        string renamed = Older(provider,name,"By hand",1200,8); File.Delete(Path.Combine(renamed,".display")); made.Add(renamed);
        string broken = Path.Combine(provider,"Copie de " + SaveFiles.Folder("SARC0008"));
        Directory.CreateDirectory(Path.Combine(broken,"v1")); File.WriteAllBytes(Path.Combine(broken,"v1","manifest"),new byte[]{1,2}); made.Add(broken);
        return made.ToDictionary(f => f,Contents);
    }
    static string Provider(string data) { return Path.Combine(data,TitleId,"saves",SaveFiles.User,Config); }
    static byte[] Blob(string container,int index) {
        var version = Directory.GetDirectories(container,"v*").Single();
        return File.ReadAllBytes(Path.Combine(version,index.ToString()));
    }
    static SaveSlot Listed(Preferences p,string name) { return SaveFiles.List(p.ActiveData).SingleOrDefault(s => s.Name == name); }
    static Dictionary<string,byte[]> SnapshotFiles(string root,Snapshot snap) {
        string stage = Path.Combine(root,"inspect-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        Archives.Inspect(snap.Path,stage);
        return Directory.GetFiles(stage,"*",SearchOption.AllDirectories).ToDictionary(f => f.Substring(stage.Length + 1),File.ReadAllBytes,StringComparer.OrdinalIgnoreCase);
    }
    static readonly Func<bool> Free = () => false, Held = () => true;

    internal static void Run(string suite,string root,string home,Preferences p) {
        string history = Path.Combine(home,"snapshots");
        Need(Files.Names.Equals(Files.Full(p.ActiveData),Files.Full(p.data)) && Files.Within(Files.Full(p.data),Files.Full(root)),"the test's own data folder");
        p.recent = 50;
        Need(SaveFiles.Folder("SARC0000") == "SARC0000~f3a9b4e1a0576c96" && SaveFiles.Folder("Player") == "Player~333dc56ddffd8ea0","folder names as the engine's");
        Need(SaveFiles.FileName("Save Game Data") == "Save%20Game%20Data" && SaveFiles.Decode("Save%20Game%20Data") == "Save Game Data" &&
            SaveFiles.Decode("a.b") == null && SaveFiles.Decode("%2") == null,"older names");
        Need(SaveFiles.ValidName("SARC0000") && SaveFiles.ValidName("dir/a.b-c") && !SaveFiles.ValidName("../x") && !SaveFiles.ValidName("a..b") &&
            !SaveFiles.ValidName("a.") && !SaveFiles.ValidName(""),"name rules");
        string active = Provider(p.ActiveData);
        switch (suite) {
            case "saveImportFiles": ImportFiles(root,p,history,active); break;
            case "saveImportFolder": ImportFolder(root,p,history,active); Partly(root); Synced(root); break;
            case "saveDelete": Delete(root,p,history,active); break;
            case "saveRefuse": Refuse(root,p,history,active); Busy(root); break;
            case "saveZeroId": ZeroId(root,p,history); ZeroIdImport(root); break;
            case "saveDates": Dates(root,p,history); break;
            default: throw new ArgumentException(suite);
        }
    }
    static void ImportFiles(string root,Preferences p,string history,string active) {
        Save(active,"SARC0000","Harbor",3,4096,1);
        Need(Listed(p,"SARC0000") != null && Listed(p,"SARC0000").Caption == "Harbor" && Listed(p,"SARC0000").Size == 4096 + 296,"the list reads a save");
        var empty = new Preferences { data = Path.Combine(root,"empty-data"), cache = p.cache };
        string outside = Path.Combine(root,"export");
        string version = Path.Combine(Save(outside,"SARC0001","Night ferry",5,2048,2),"v5");
        var picked = new[]{"0","1","manifest"}.Select(f => Path.Combine(version,f)).ToArray();
        Need(Refused(() => SaveFiles.Plan(picked,false,empty.ActiveData)) == "saveNoTarget","no saves folder yet: said");
        var plan = SaveFiles.Plan(picked,false,p.ActiveData);
        Need(plan.Slots.Count == 1 && plan.Replaced.Count == 0 && plan.Slots[0].Key.Name == "SARC0001","a version's files planned");
        SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Free); plan.Discard();
        var one = Listed(p,"SARC0001");
        Need(one != null && one.Caption == "Night ferry" && Blob(one.Folder,0).SequenceEqual(Data("SARC0001",2048,2)),"a version's files imported");
        Need(Path.GetFileName(one.Folder) == SaveFiles.Folder("SARC0001") && Path.GetFileName(one.Version) == "v1","in the engine's layout");
        Need(Archives.History(history).Count(s => s.Info.reason == "beforeImport") == 1,"a snapshot before the import");
        string loose = Path.Combine(root,"loose"); Directory.CreateDirectory(loose);
        File.WriteAllBytes(Path.Combine(loose,"slot.dat"),Data("SARC0002",3000,3));
        File.WriteAllBytes(Path.Combine(loose,"slot.hdr"),Header(3000,"Coastal road"));
        plan = SaveFiles.Plan(new[]{Path.Combine(loose,"slot.dat"),Path.Combine(loose,"slot.hdr")},false,p.ActiveData);
        SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Free); plan.Discard();
        var two = Listed(p,"SARC0002");
        Need(two != null && two.Caption == "Coastal road" && two.Display == "SARC0002" &&
            two.Blobs.Select(b => b.Key).SequenceEqual(new[]{SaveFiles.DataBlob,SaveFiles.HeaderBlob}),"a manifest made again");
        var manifest = SaveFiles.ParseManifest(File.ReadAllBytes(Path.Combine(two.Version,"manifest")));
        Need(manifest.SequenceEqual(new[]{"SARC0002","SARC0002",SaveFiles.DataBlob,SaveFiles.HeaderBlob}),"the manifest written as the engine's");
        string zip = Path.Combine(root,"older.zip"), olderDir = Path.Combine(root,"older-src");
        string older = Older(olderDir,"SARC0000","Harbor (older)",5000,9);
        using (var disk = File.Create(zip))
        using (var archive = new ZipArchive(disk,ZipArchiveMode.Create))
            foreach (var file in Directory.GetFiles(older))
                using (var entry = archive.CreateEntry("SARC0000/" + Path.GetFileName(file)).Open()) { var bytes = File.ReadAllBytes(file); entry.Write(bytes,0,bytes.Length); }
        Need(!SaveFiles.IsSnapshot(zip),"an archive of saves is no snapshot");
        plan = SaveFiles.Plan(new[]{zip},false,p.ActiveData);
        Need(plan.Slots.Count == 1 && plan.Replaced.SequenceEqual(new[]{"Harbor"}),"the save here that is replaced, said first by its own name");
        string stage = plan.Stage;
        Need(Directory.Exists(stage),"the archive extracted apart");
        int before = Archives.History(history).Count;
        SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Free); plan.Discard();
        Need(!Directory.Exists(stage),"the extracted copy deleted");
        var replaced = Listed(p,"SARC0000");
        Need(replaced.Caption == "Harbor (older)" && Blob(replaced.Folder,0).SequenceEqual(Data("SARC0000",5000,9)),"replaced");
        var snap = Archives.History(history).First();
        Need(Archives.History(history).Count == before + 1 && snap.Info.reason == "beforeImport","a snapshot first");
        var kept = SnapshotFiles(root,snap);
        Need(kept.Any(f => f.Key.Contains(SaveFiles.Folder("SARC0000")) && f.Key.EndsWith("\\0") && f.Value.SequenceEqual(Data("SARC0000",4096,1))),"the replaced save in the snapshot");
        plan = SaveFiles.Plan(new[]{Path.Combine(loose,"slot.dat"),Path.Combine(loose,"slot.hdr")},false,p.ActiveData);
        Need(plan.Count == 0 && plan.Same == 1,"the same save twice: nothing to do");
        plan.Discard();
        Need(SaveFiles.IsSnapshot(snap.Path),"a snapshot archive recognised");

        string shared = Path.Combine(root,"shared.zip");
        var both = SaveFiles.List(p.ActiveData).Where(s => s.Name == "SARC0001" || s.Name == "SARC0002").ToList();
        int listed = SaveFiles.List(p.ActiveData).Count, copies = Archives.History(history).Count;
        SaveFiles.Export(both,p.ActiveData,shared);
        Need(both.Count == 2 && !SaveFiles.IsSnapshot(shared) && SaveFiles.List(p.ActiveData).Count == listed && Archives.History(history).Count == copies,"two saves exported, nothing here changed");
        var elsewhere = new Preferences { data = Path.Combine(root,"elsewhere-data"), cache = p.cache, recent = 50 };
        Save(Provider(elsewhere.ActiveData),"SARC0009","Here first",1,1024,7);
        plan = SaveFiles.Plan(new[]{shared},false,elsewhere.ActiveData);
        Need(plan.Slots.Count == 2 && plan.Replaced.Count == 0,"the export read as two saves");
        SaveFiles.Apply(plan,elsewhere.ActiveData,Path.Combine(root,"elsewhere-history"),"abc",elsewhere,Free); plan.Discard();
        foreach (var slot in both) {
            var back = Listed(elsewhere,slot.Name);
            Need(back != null && back.Caption == slot.Caption && Blob(back.Folder,0).SequenceEqual(Blob(slot.Folder,0)) && Blob(back.Folder,1).SequenceEqual(Blob(slot.Folder,1)),slot.Name + " imported elsewhere, the same bytes");
        }
        Need(Listed(elsewhere,"SARC0009") != null,"the save already there kept");

        DateTime written = File.GetLastWriteTimeUtc(snap.Path);
        Func<Snapshot> again = () => Archives.History(history).Single(s => Files.Names.Equals(s.Path,snap.Path));
        Archives.Relabel(snap.Path,"Before the storm");
        var named = again(); var inside = SnapshotFiles(root,named);
        Need(named.Info.label == "Before the storm" && named.Info.reason == snap.Info.reason && named.Time == snap.Time && File.GetLastWriteTimeUtc(snap.Path) == written,"a copy's name changed, its date and its reason kept");
        Need(inside.Count == kept.Count && kept.Where(f => Path.GetFileName(f.Key) != "manifest.json").All(f => inside[f.Key].SequenceEqual(f.Value)),"a copy's saves the same after a new name");
        Archives.Relabel(snap.Path,"");
        Need(again().Info.label == null,"a copy's name taken off");
        Console.WriteLine("saveImportFiles: a version's files, a data blob and its header (manifest made again), an archive of an older save replacing one (said first, copied), the same again: nothing; two saves exported and imported elsewhere; a copy named and unnamed");
    }
    static void ZeroId(string root,Preferences p,string history) {
        const string ZeroScid = "00000000-0000-0000-0000-000000000000", OwnScid = "00000000-0000-0000-0000-00007952987a";
        Func<string,string,string> provider = (under,title) => Path.Combine(under,title,"saves",SaveFiles.User,title == SaveFiles.ZeroTitle ? ZeroScid : OwnScid);
        Action<string,DateTime> age = (folder,at) => { foreach (var f in Directory.GetFiles(folder,"*",SearchOption.AllDirectories)) File.SetLastWriteTimeUtc(f,at); };
        string data = p.ActiveData, zero = Path.Combine(data,SaveFiles.ZeroTitle), own = Path.Combine(data,"7952987A");
        var past = DateTime.UtcNow.AddMinutes(-10);
        Save(provider(data,SaveFiles.ZeroTitle),"SARC0000","Story",3,4096,1);
        Save(provider(data,SaveFiles.ZeroTitle),"SARC0001","Older",2,4096,2);
        age(Path.Combine(zero,"saves"),past);
        int zeroFiles = Directory.GetFiles(zero,"*",SearchOption.AllDirectories).Length;
        Need(SaveFiles.List(data).Count == 2 && !SaveFiles.Superseded(zero),"the zero-id saves alone: listed");
        Save(provider(data,"7952987A"),"SARC0000","Story",3,4096,1);
        Save(provider(data,"7952987A"),"SARC0001","Older",2,4096,2);
        Need(SaveFiles.List(data).Count == 4 && !SaveFiles.Superseded(zero),"a copy without the engine's mark: both listed");
        string mark = Path.Combine(own,SaveFiles.ZeroCopied);
        File.WriteAllText(mark,"00000000\n2\n");
        var list = SaveFiles.List(data);
        Need(SaveFiles.Superseded(zero) && list.Count == 2 && list.All(s => Files.Within(Files.Full(s.Folder),Files.Full(own))),"after the copy: the title's saves only");
        var providers = SaveFiles.Providers(data);
        Need(providers.Count == 1 && Files.Names.Equals(Files.Full(providers[0]),Files.Full(provider(data,"7952987A"))),"imports go to the title's saves");
        Archives.Write(data,history,"abc","manual",null);
        var kept = SnapshotFiles(root,Archives.History(history).First());
        Need(kept.Keys.Any(k => k.Contains(SaveFiles.ZeroTitle + "\\saves")) && kept.Keys.Any(k => k.Contains(SaveFiles.ZeroCopied)),"a snapshot keeps every file");
        string other = Path.Combine(root,"zeroOther","data");
        Save(provider(other,SaveFiles.ZeroTitle),"SARC0002","Zero only",1,4096,3);
        Save(provider(other,"7952987A"),"SARC0003","Copied",1,4096,4);
        age(Path.Combine(other,SaveFiles.ZeroTitle),past);
        File.WriteAllText(Path.Combine(other,"7952987A",SaveFiles.ZeroCopied),"00000000\n1\n");
        foreach (var pick in new[]{ other, Path.GetDirectoryName(other) }) {
            var plan = SaveFiles.Plan(new[]{pick},true,data);
            Need(plan.Slots.Count == 1 && plan.Slots[0].Key.Name == "SARC0003" && plan.Slots[0].Key.Title == "7952987A","an import from a copied data folder takes the title's saves (" + pick + ")");
            plan.Discard();
        }
        foreach (var pick in new[]{ Path.Combine(other,SaveFiles.ZeroTitle), Path.Combine(other,SaveFiles.ZeroTitle,"saves"), provider(other,SaveFiles.ZeroTitle) })
            Need(Refused(() => SaveFiles.Plan(new[]{pick},true,data)) == "saveNoneFolder","the zero-id folder picked alone after its copy: nothing (" + pick + ")");
        var source = ForeignSaves.Read(other,data);
        Need(source != null && source.Slots == 1,"another install's copied saves counted once");
        string late = Directory.GetFiles(Path.Combine(zero,"saves"),"*",SearchOption.AllDirectories).First();
        File.SetLastWriteTimeUtc(late,DateTime.UtcNow.AddMinutes(1));
        Need(!SaveFiles.Superseded(zero) && SaveFiles.List(data).Count == 4,"a zero-id save written after the copy: both listed again");
        File.SetLastWriteTimeUtc(late,past);
        Need(SaveFiles.List(data).Count == 2,"back to the title's saves");
        string aside = Path.Combine(own,"saves.aside");
        Directory.Move(Path.Combine(own,"saves"),aside);
        Need(!SaveFiles.Superseded(zero) && SaveFiles.List(data).Count == 2 && SaveFiles.List(data).All(s => Files.Within(Files.Full(s.Folder),Files.Full(zero))),"no saves in the title's folder: the zero-id ones listed");
        Directory.Move(aside,Path.Combine(own,"saves"));
        Need(Directory.Exists(zero) && Directory.GetFiles(zero,"*",SearchOption.AllDirectories).Length == zeroFiles,"the zero-id folder never touched");
        Console.WriteLine("saveZeroId: after the engine's copy of 00000000, the saves list, the import target and folder imports take the title's saves only; a snapshot keeps both; a later zero-id save, or no saves in the title, shows them again; 00000000 never touched");
    }
    static void ZeroIdImport(string root) {
        const string Zeros = "00000000-0000-0000-0000-000000000000", Own = "00000000-0000-0000-0000-00007952987a", Game = "7952987A";
        Func<string,string,string,string> provider = (data,title,config) => Path.Combine(data,title,"saves",SaveFiles.User,config);
        int n = 0;
        foreach (string title in new[]{ SaveFiles.ZeroTitle,Game }) foreach (bool played in new[]{ true,false }) foreach (string game in new[]{ Game,null }) {
            string place = Path.Combine(root,"zero-import-" + n++), other = Path.Combine(place,"other","data"), here = Path.Combine(place,"data"), what = title + (played ? ", already played here" : "") + (game == null ? ", the game's id unknown" : "");
            Save(provider(other,title,Zeros),"SARC0000","Story",3,4096,1);
            string settings = Path.Combine(other,title,"storage","settings","settings.xml");
            Directory.CreateDirectory(Path.GetDirectoryName(settings)); File.WriteAllText(settings,"<theirs/>");
            if (played) Save(provider(here,Game,Own),"Player","Player",1,1024,2);
            var plan = SaveFiles.Plan(new[]{other},true,here,game);
            SaveFiles.Apply(plan,here,Path.Combine(place,"history"),"abc",new Preferences { data = here, cache = Path.Combine(place,"cache"), recent = 50 },Free);
            var story = SaveFiles.List(here).Single(s => s.Name == "SARC0000");
            bool blind = title == SaveFiles.ZeroTitle && !played && game == null;
            Need(story.Title == (blind ? SaveFiles.ZeroTitle : Game) && story.Config == (blind ? Zeros : Own),what + ": imported where the game does not look: " + story.Title + ", " + story.Config);
            Need(File.Exists(Path.Combine(here,blind ? SaveFiles.ZeroTitle : Game,"storage","settings","settings.xml")),what + ": the game's settings go with the saves");
            var again = ForeignSaves.Read(other,here,game);
            Need(again != null && again.Fresh == 0 && again.NewerHere == 0,what + ": offered again once imported");
        }
        string loose = Path.Combine(root,"zero-loose"), empty = Path.Combine(root,"zero-empty","data"); Directory.CreateDirectory(loose);
        File.WriteAllBytes(Path.Combine(loose,"slot.dat"),Data("SARC0002",3000,3)); File.WriteAllBytes(Path.Combine(loose,"slot.hdr"),Header(3000,"Coastal road"));
        Save(provider(empty,"1234ABCD","00000000-0000-0000-0000-00001234abcd"),"SARC0002","Another game",1,1024,5);
        var files = SaveFiles.Plan(new[]{Path.Combine(loose,"slot.dat"),Path.Combine(loose,"slot.hdr")},false,empty,Game);
        Need(files.Slots.Single().Value == Path.Combine(provider(empty,Game,Own),SaveFiles.Folder("SARC0002")),"loose files before the game's first save go where it will look, not beside those of another game");
        files.Discard();
        Console.WriteLine("saveZeroId: saves another program kept without the game's id are imported where the game looks for them, already played here or not; loose files too, before the game's first save");
    }
    static void ImportFolder(string root,Preferences p,string history,string active) {
        Save(active,"SARC0000","Mine",4,4096,1);
        var byHand = HandMade(active,"SARC0000");
        Need(SaveFiles.Providers(p.ActiveData).SequenceEqual(new[]{active}),"an import goes where the game reads its saves");
        string mine = Path.Combine(p.ActiveData,TitleId,"storage","settings","settings.xml");
        Directory.CreateDirectory(Path.GetDirectoryName(mine)); File.WriteAllText(mine,"<mine/>");
        string other = Path.Combine(root,"other","data"), title = Path.Combine(other,TitleId), provider = Provider(other);
        Save(provider,"SARC0000","Theirs",7,6000,4);
        Older(provider,"SARC0005","Old ferry",1500,5); HandMade(provider,"SARC0000");
        Save(Path.Combine(title,"saves.backup-20261206",SaveFiles.User,Config),"SARC0009","Backup",1,1000,6);
        Directory.CreateDirectory(Path.Combine(title,"storage","settings"));
        File.WriteAllText(Path.Combine(title,"storage","settings","settings.xml"),"<theirs/>");
        File.WriteAllText(Path.Combine(title,"settings.ini"),"[theirs]");
        Directory.CreateDirectory(Path.Combine(title,"temp")); File.WriteAllText(Path.Combine(title,"temp","cache.dat"),"temp");
        foreach (var pick in new[]{other,title,Path.Combine(title,"saves"),Path.GetDirectoryName(other)}) {
            var look = SaveFiles.Plan(new[]{pick},true,p.ActiveData);
            Need(look.Slots.Count == 2 && look.Slots.All(s => s.Key.Title == TitleId && s.Key.Config == Config),"found from " + pick);
            look.Discard();
        }
        string fresh = Path.Combine(root,"fresh-data");
        var offered = ForeignSaves.Read(other,fresh);
        Need(offered != null && offered.Slots == 2 && offered.Fresh == 2,"offered where no save is yet, whatever folders are beside the saves");
        var plan = SaveFiles.Plan(new[]{other},true,p.ActiveData);
        Need(plan.Storage.Count == 1 && plan.Replaced.Count == 2 && plan.Replaced.Contains("Mine") && plan.Replaced.Contains("settings.xml"),"what it replaces said");
        Need(plan.Stage == null,"a folder read where it is");
        Need(Refused(() => SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Held)) == "savesHeld" && File.ReadAllText(mine) == "<mine/>","held: nothing written");
        SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Free);
        var list = SaveFiles.List(p.ActiveData);
        Need(list.Count == 2 && list.Single(s => s.Name == "SARC0000").Caption == "Theirs" && list.Single(s => s.Name == "SARC0005").Caption == "Old ferry","the saves imported");
        Need(list.All(s => s.Version != null && Path.GetFileName(s.Folder) == SaveFiles.Folder(s.Name)),"the older save in the engine's layout");
        Need(byHand.All(f => Contents(f.Key) == f.Value),"folders made by hand beside the saves left whole by an import");
        Need(File.ReadAllText(mine) == "<theirs/>" && !File.Exists(Path.Combine(p.ActiveData,TitleId,"settings.ini")) &&
            !Directory.Exists(Path.Combine(p.ActiveData,TitleId,"temp")) && !list.Any(s => s.Name == "SARC0009"),"storage taken; settings, temporary files, copies left");
        var snap = Archives.History(history).First();
        Need(snap.Info.reason == "beforeImport" && SnapshotFiles(root,snap).Any(f => f.Key.EndsWith("settings.xml") && Encoding.UTF8.GetString(f.Value) == "<mine/>"),"a snapshot first");
        Need(!Directory.GetDirectories(Path.GetDirectoryName(Files.Full(p.ActiveData))).Any(d => d.EndsWith(".import")),"no stage left");
        Need(Refused(() => SaveFiles.Plan(new[]{p.ActiveData},true,p.ActiveData)) == "saveSameFolder" &&
            Refused(() => SaveFiles.Plan(new[]{Path.Combine(p.ActiveData,TitleId)},true,p.ActiveData)) == "saveSameFolder","the active folder refused");
        Console.WriteLine("saveImportFolder: a data folder (versioned and older saves, storage; no settings, copies or temporary files) from 4 levels, what it replaces said, held refused, snapshot first, the active folder refused; folders made by hand beside the saves neither imported nor touched");
    }
    static void Partly(string root) {
        string other = Path.Combine(root,"partly","data"), provider = Provider(other), here = Path.Combine(root,"partly-here","data");
        Save(provider,"SARC0000","Harbor",12,4096,1);
        File.Delete(Path.Combine(Save(provider,"SARC0000","Harbor, later",13,4096,2),"v13","0"));
        File.WriteAllBytes(Path.Combine(Save(provider,"SARC0001","Night ferry",3,4096,3),"v3","manifest"),new byte[0]);
        Save(provider,"SARC0002","Coastal road",3,4096,4);
        Need(SaveFiles.List(other).Select(s => s.Damaged ? s.Name + " damaged" : s.Caption).OrderBy(s => s,StringComparer.Ordinal).SequenceEqual(new[]{"Coastal road","Harbor","SARC0001 damaged"}),
            "the newest whole version of a save listed, as the game reads it");
        var offered = ForeignSaves.Read(other,here);
        Need(offered != null && offered.Slots == 2 && offered.Fresh == 2,"one unreadable save hides the good ones beside it");
        var prefs = new Preferences { data = here, cache = Path.Combine(root,"partly-cache"), recent = 50 };
        var plan = SaveFiles.Plan(new[]{other},true,here);
        Need(plan.Slots.Count == 2 && plan.Unread.Count == 1 && plan.Unread[0].Key == "SARC0001" && plan.Unread[0].Value.Message == "saveManifest","the good saves planned, the unreadable one named: " + plan.Slots.Count + ", " + plan.Unread.Count);
        SaveFiles.Apply(plan,here,Path.Combine(root,"partly-history"),"abc",prefs,Free);
        Need(SaveFiles.List(here).Select(s => s.Caption).OrderBy(s => s,StringComparer.Ordinal).SequenceEqual(new[]{"Coastal road","Harbor"}),"the good saves imported, a version cut short left for the one before it");
        Console.WriteLine("saveImportFolder: a folder with an unreadable save gives its good ones, and says which is left out; a version cut short gives the one before it");
    }
    static void Links(string folder,string store) {
        foreach (string dir in Directory.GetDirectories(folder,"*",SearchOption.AllDirectories).OrderByDescending(d => d.Length).ToList()) {
            string real = Path.Combine(Directory.CreateDirectory(store).FullName,Guid.NewGuid().ToString("N").Substring(0,8));
            Directory.Move(dir,real);
            Need(CliPromiseChecks.Junction(dir,real),"a folder staged as a synchronised one");
        }
    }
    static void Unlink(string folder) {
        foreach (string dir in Directory.GetDirectories(folder))
            if ((File.GetAttributes(dir) & FileAttributes.ReparsePoint) != 0) Directory.Delete(dir); else Unlink(dir);
    }
    static void Synced(string root) {
        string place = Path.Combine(root,"synced"), desk = Path.Combine(place,"Desktop"), other = Path.Combine(desk,"Program","data"), here = Path.Combine(place,"Documents","Coroq-data");
        Save(Provider(other),"SARC0000","Harbor",12,4096,1); Save(Provider(here),"SARC0002","Coastal road",3,4096,4); Save(Provider(here),"SARC0003","To delete",3,4096,5);
        Links(desk,Path.Combine(place,"real-desktop")); Links(here,Path.Combine(place,"real-here"));
        var prefs = new Preferences { data = here, cache = Path.Combine(place,"cache"), recent = 50 };
        string history = Path.Combine(place,"history");
        try {
            foreach (string dir in Directory.GetDirectories(desk)) Need(FolderPath.Linked(dir,File.GetAttributes(dir)),"a true link not seen as one: " + Path.GetFileName(dir));
            Need(!FolderPath.Linked(place,FileAttributes.Directory | FileAttributes.ReparsePoint),"a folder that OneDrive took, listed as a link, is taken for one");
            FolderPath.CloudProbe = path => false;
            Need(ForeignSaves.Candidates(new string[0],new[]{desk}).Count == 0 && Refused(() => SaveFiles.Plan(new[]{ Path.GetDirectoryName(other) },true,Path.Combine(place,"none","data"))) != null && SaveFiles.List(here).Count == 0,"true links are not followed");
            FolderPath.CloudProbe = path => Files.Within(path,desk) || Files.Within(path,here);
            Need(ForeignSaves.Candidates(new string[0],new[]{desk}).SequenceEqual(new[]{other},Files.Names),"a program on a synchronised desktop is not found");
            Need(SaveFiles.List(here).Select(s => s.Name).OrderBy(n => n,StringComparer.Ordinal).SequenceEqual(new[]{"SARC0002","SARC0003"}),"the saves of a synchronised folder are not listed");
            var plan = SaveFiles.Plan(new[]{ Path.GetDirectoryName(other) },true,here);
            SaveFiles.Apply(plan,here,history,"abc",prefs,Free);
            Need(SaveFiles.List(here).Count == 3 && Archives.History(history).Count == 1,"an import from a synchronised folder into another, with its copy first");
            SaveFiles.Delete(SaveFiles.List(here).Where(s => s.Name == "SARC0003").ToList(),here,history,"abc",prefs,Free);
            Need(SaveFiles.List(here).Select(s => s.Name).OrderBy(n => n,StringComparer.Ordinal).SequenceEqual(new[]{"SARC0000","SARC0002"}),"a save of a synchronised folder is not deleted");
            Need(!Directory.GetFileSystemEntries(Path.GetDirectoryName(here)).Any(e => e != here),"left beside the saves: " + String.Join(", ",Directory.GetFileSystemEntries(Path.GetDirectoryName(here)).Select(Path.GetFileName)));
        } finally { FolderPath.CloudProbe = null; Unlink(place); }
        Need(FolderPath.CloudItem(0x420,0x9000601a) && FolderPath.CloudItem(0x400420,0x9000101a) && !FolderPath.CloudItem(0x20,0x9000601a) && !FolderPath.CloudItem(0x420,0xa000000c) && !FolderPath.CloudItem(0x410,0xa0000003),"which files are synchronised ones and which are links");
        Need(ForeignSaves.OnlineOnly((FileAttributes)0x400420) && ForeignSaves.OnlineOnly((FileAttributes)0x1020) && !ForeignSaves.OnlineOnly((FileAttributes)0x80420),"which files are only online");
        Console.WriteLine("saveImportFolder: a synchronised folder found, listed, imported from and into, copied, and emptied of a save; true links still not followed");
    }
    static void Delete(string root,Preferences p,string history,string active) {
        Save(active,"SARC0000","Harbor",2,4096,1);
        Save(active,"SARC0001","Night ferry",2,2048,2);
        var gone = Listed(p,"SARC0001");
        Need(Refused(() => SaveFiles.Delete(new[]{gone},p.ActiveData,history,"abc",p,Held)) == "savesHeld" && Directory.Exists(gone.Folder) &&
            Archives.History(history).Count == 0,"held: nothing deleted, no snapshot");
        var stranger = new SaveSlot { Folder = Path.Combine(root,"elsewhere",SaveFiles.Folder("X")), Name = "X" };
        Directory.CreateDirectory(stranger.Folder);
        Need(Refused(() => SaveFiles.Delete(new[]{stranger},p.ActiveData,history,"abc",p,Free)) == "unsafePath" && Directory.Exists(stranger.Folder),"outside the data folder: refused");
        SaveFiles.Delete(new[]{gone},p.ActiveData,history,"abc",p,Free);
        Need(!Directory.Exists(gone.Folder) && Listed(p,"SARC0001") == null && Listed(p,"SARC0000") != null,"deleted, the other kept");
        var snap = Archives.History(history).Single();
        Need(snap.Info.reason == "beforeDelete","a snapshot before");
        Need(SnapshotFiles(root,snap).Any(f => f.Key.Contains(SaveFiles.Folder("SARC0001")) && f.Value.SequenceEqual(Data("SARC0001",2048,2))),"the deleted save in it");
        Archives.Restore(snap.Path,p,history,"abc");
        Need(Listed(p,"SARC0001") != null && Listed(p,"SARC0001").Caption == "Night ferry","back from the snapshot");
        string broken = Path.Combine(active,SaveFiles.Folder("SARC0007"),"v1"); Directory.CreateDirectory(broken);
        File.WriteAllBytes(Path.Combine(broken,"manifest"),new byte[]{1,2});
        var damaged = SaveFiles.List(p.ActiveData).Single(s => s.Damaged);
        Need(damaged.Name == "SARC0007","a damaged save listed by its name");
        SaveFiles.Delete(new[]{damaged},p.ActiveData,history,"abc",p,Free);
        Need(!SaveFiles.List(p.ActiveData).Any(s => s.Damaged),"and deleted");
        var byHand = HandMade(active,"SARC0000");
        var saves = SaveFiles.List(p.ActiveData);
        Need(saves.Select(s => s.Name).OrderBy(n => n,StringComparer.Ordinal).SequenceEqual(new[]{"SARC0000","SARC0001"}),"folders made by hand beside the saves are not listed: " + String.Join(", ",saves.Select(s => s.Folder)));
        foreach (string folder in byHand.Keys.Concat(new[]{active,Path.GetDirectoryName(active),Path.Combine(p.ActiveData,TitleId,"saves"),p.ActiveData}))
            Need(Refused(() => SaveFiles.Delete(new[]{new SaveSlot { Folder = folder, Name = "SARC0000" }},p.ActiveData,history,"abc",p,Free)) == "unsafePath",Path.GetFileName(folder) + ": deleted as a save");
        SaveFiles.Delete(saves,p.ActiveData,history,"abc",p,Free);
        Need(SaveFiles.List(p.ActiveData).Count == 0 && byHand.All(f => Contents(f.Key) == f.Value),"every save deleted, the folders made by hand left whole");
        Archives.Restore(Archives.History(history).First().Path,p,history,"abc");
        Need(SaveFiles.List(p.ActiveData).Count == 2 && byHand.All(f => Contents(f.Key) == f.Value),"both back from the snapshot, those folders too");
        Console.WriteLine("saveDelete: held and outside refused, a snapshot first holding the deleted save, restored from it; a damaged save listed and deleted; folders made by hand beside the saves never listed nor deleted");
    }
    static void Dates(string root,Preferences p,string history) {
        DateTime last = new DateTime(2026,12,21,20,43,55,DateTimeKind.Utc), old = new DateTime(2026,11,20,19,53,35,DateTimeKind.Utc);
        Action<string> twoSaves = data => { Story(Provider(data),"SARC0000","Harbor",3,1,last,0.42); Story(Provider(data),"SARC0015","Coastal road",7,2,old,0.07); };
        Action<string,string> kept = (data,how) => {
            var slots = SaveFiles.List(data);
            Need(String.Join(" ",slots.Select(s => s.Name)) == "SARC0000 SARC0015",how + ", the latest save is not the first: " + String.Join(" ",slots.Select(s => s.Name)));
            foreach (var slot in slots) foreach (string file in Directory.GetFiles(slot.Version ?? slot.Folder))
                Need(File.GetLastWriteTimeUtc(file) == slot.Saved,how + ", " + slot.Name + " of " + slot.Saved.Value.ToString("u") + " takes another date: " + File.GetLastWriteTimeUtc(file).ToString("u"));
        };
        string other = Path.Combine(root,"other","data"); twoSaves(other);
        var plan = SaveFiles.Plan(new[]{other},true,p.ActiveData);
        SaveFiles.Apply(plan,p.ActiveData,history,"abc",p,Free);
        kept(p.ActiveData,"imported");

        string copy = Archives.Write(p.ActiveData,history,"abc","manual",null);
        SaveFiles.Delete(SaveFiles.List(p.ActiveData),p.ActiveData,history,"abc",p,Free);
        Archives.Restore(copy,p,history,"abc");
        kept(p.ActiveData,"put back from a copy");

        var point = StartPoints.SaveOwn(root,p.ActiveData,"abc","Two saves",null,DateTime.UtcNow);
        var start = new PlayerProfile { id = "start", kind = PlayerProfiles.Start, folder = Path.Combine(root,"start") };
        StartPoints.Fill(point,point.Archive,start,p,null,"abc",Free);
        kept(PlayerProfiles.DataIn(start),"taken from a starting point");

        string moved = Path.Combine(root,"moved","data");
        Relocation.Move(p.ActiveData,moved,n => {},useNew => {});
        kept(moved,"moved");

        string local = Path.Combine(root,"former","Local"), home = Path.Combine(root,"former","Roaming"), former = Path.Combine(local,"Earlier","data"), today = FormerFolders.Today(local,"data");
        twoSaves(former);
        string notes = Path.Combine(today,"notes.txt");
        foreach (string file in new[]{ Path.Combine(former,TitleId,"storage","settings","s"),notes }) { Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllText(file,"x"); }
        var prefs = new Preferences { data = former, cache = Path.Combine(root,"former","cache") }; Directory.CreateDirectory(home); prefs.Write(home);
        string settingsText = File.ReadAllText(Path.Combine(former,TitleId,"storage","settings","s"));
        var done = FormerFolders.Run(prefs,home,local,() => false,(a,b) => false,f => 1L << 40,DateTime.UtcNow);
        Need(done.Count == 0 && Files.Names.Equals(prefs.data,former) && File.ReadAllText(Path.Combine(former,TitleId,"storage","settings","s")) == settingsText
            && File.ReadAllText(notes) == "x" && !Directory.EnumerateFileSystemEntries(local,FormerFolders.BackupPrefix + "*",SearchOption.TopDirectoryOnly).Any(),
            "Option A: FormerFolders.Run leaves the earlier folder, today's and the settings untouched");
        kept(former,"left in the folder of an earlier launcher");

        foreach (string file in Directory.GetFiles(SaveFiles.List(moved).Last().Version)) File.SetLastWriteTimeUtc(file,DateTime.UtcNow);
        Need(SaveFiles.List(moved).First().Name == "SARC0000","a save whose files took a later date is given as the latest one");
        Console.WriteLine("saveDates: imported, put back from a copy, taken from a starting point, moved, each save keeps its date and the latest one stays first; Option A leaves an earlier launcher's folder untouched");
    }
    static void Busy(string root) {
        string place = Path.Combine(root,"busy"), other = Path.Combine(place,"other","data"), here = Path.Combine(place,"data"), history = Path.Combine(place,"history");
        string theirs = Save(Provider(other),"SARC0000","Theirs",12,4096,1), mine = Save(Provider(here),"SARC0000","Mine",3,4096,4);
        var prefs = new Preferences { data = here, cache = Path.Combine(place,"cache"), recent = 50 };
        string said = null;
        Func<Func<bool>,Exception> tried = whether => {
            SaveImport plan = null;
            try { plan = SaveFiles.Plan(new[]{other},true,here); SaveFiles.Apply(plan,here,history,"abc",prefs,whether,line => said = line); return null; }
            catch (Exception e) { return e; }
            finally { if (plan != null) plan.Discard(); }
        };
        int tries = Updater.LockedRetries;
        Updater.LockedRetries = 2;
        try {
        foreach (string held in new[]{ "elsewhere, alone","elsewhere, written","here, alone","here, written","here, read" }) {
            string container = held.StartsWith("here",StringComparison.Ordinal) ? mine : theirs, file = Path.Combine(Directory.GetDirectories(container).Single(),"0"), what = held;
            Exception failure;
            using (new FileStream(file,FileMode.Open,held.EndsWith("read",StringComparison.Ordinal) ? FileAccess.Read : FileAccess.ReadWrite,held.EndsWith("alone",StringComparison.Ordinal) ? FileShare.None : FileShare.ReadWrite)) failure = tried(Free);
            Need(failure != null && Files.Busy(failure) && failure.Message.Contains("SARC0000~"),"a save held by another program " + what + ": " + failure);
            foreach (string code in Locale.Codes) { var words = new Locale(code); Need(words.Error(failure).StartsWith(words.T("fileBusy") + "\n",StringComparison.Ordinal),code + ": what to do is said"); }
            Need(SaveFiles.List(here).Single().Caption == "Mine" && Directory.GetFileSystemEntries(place).Length == (Directory.Exists(history) ? 3 : 2),"the save here kept, nothing left beside, " + what);
        }
        var read = new List<FileStream>();
        Func<string> stage = () => Directory.GetDirectories(place,".indica-*.import").SingleOrDefault(d => Directory.Exists(Path.Combine(d,"aside","0")));
        Action<string> hold = folder => read.Add(KeptVersionChecks.Hold(Directory.GetFiles(folder,"*",SearchOption.AllDirectories).First(),FileShare.ReadWrite | FileShare.Delete));
        Action letGo = delegate { foreach (var one in read) one.Dispose(); read.Clear(); };
        try {
            Updater.LockedRetries = tries;
            hold(mine);
            var soon = new System.Threading.Thread(delegate() { System.Threading.Thread.Sleep(700); letGo(); }) { IsBackground = true };
            var failed = tried(() => { if (soon.ThreadState.HasFlag(System.Threading.ThreadState.Unstarted)) soon.Start(); return false; });
            Need(failed == null && SaveFiles.List(here).Single().Caption == "Theirs","a save here read for a moment: waited for: " + failed);
            soon.Join();
            Files.RemoveTree(mine); Save(Provider(here),"SARC0000","Mine",3,4096,4);
            Updater.LockedRetries = 6;
            failed = tried(() => { if (stage() != null) hold(Path.Combine(stage(),"0")); return false; });
            Need(failed != null && Files.Busy(failed) && SaveFiles.List(here).Single().Caption == "Mine" && stage() == null && said == null,"the imported save read all along: the one here put back: " + failed);
            letGo();
            Updater.LockedRetries = 2;
            failed = tried(() => { if (stage() != null) { hold(Path.Combine(stage(),"0")); hold(Path.Combine(stage(),"aside","0")); } return false; });
            string kept = stage() == null ? null : Path.Combine(stage(),"aside");
            Need(failed != null && Files.Busy(failed) && kept != null && said != null && said.Contains(kept) && Directory.GetFiles(kept,"0",SearchOption.AllDirectories).Any(f => File.ReadAllBytes(f).SequenceEqual(Data("SARC0000",4096,4))),
                "both read all along: the one here kept, and the journal says where: " + (kept == null ? "deleted" : said ?? "nothing said"));
            letGo();
            Updater.LockedRetries = tries;
            Need(tried(Free) == null && SaveFiles.List(here).Single().Caption == "Theirs" && Directory.Exists(kept),"imported once the other program let go, and the one kept aside stays");
            Files.RemoveTree(Path.GetDirectoryName(kept));
        } finally { letGo(); }
        } finally { Updater.LockedRetries = tries; }
        Console.WriteLine("saveRefuse: a save held by another program, here or elsewhere: the player is told to close it, the save here stays as it was, or is kept aside and the journal says where");
    }
    static void Refuse(string root,Preferences p,string history,string active) {
        Save(active,"SARC0000","Harbor",2,4096,1);
        var before = SaveFiles.List(p.ActiveData).Single();
        string bad = Path.Combine(root,"bad"); Directory.CreateDirectory(bad);
        File.WriteAllText(Path.Combine(bad,"notes.txt"),"no save here");
        Need(Refused(() => SaveFiles.Plan(new[]{Path.Combine(bad,"notes.txt")},false,p.ActiveData)) == "saveNone","not a save");
        Func<string,Action<string>,string> broken = (name,spoil) => {
            string src = Path.Combine(root,"src-" + name);
            string container = Save(src,name,"x",1,2048,7);
            spoil(Path.Combine(container,"v1"));
            return Refused(() => SaveFiles.Plan(new[]{src},true,p.ActiveData));
        };
        Need(broken("SARC0011",v => { var d = File.ReadAllBytes(Path.Combine(v,"0")); d[0] = (byte)'X'; File.WriteAllBytes(Path.Combine(v,"0"),d); }) == "saveSignature","a wrong signature");
        Need(broken("SARC0012",v => File.WriteAllBytes(Path.Combine(v,"1"),Header(1000,"x"))) == "saveHeader","a header that disagrees");
        Need(broken("SARC0013",v => File.WriteAllBytes(Path.Combine(v,"manifest"),new byte[]{9,0,0,0,65})) == "saveManifest","an unreadable manifest");
        Need(broken("SARC0014",v => File.Delete(Path.Combine(v,"1"))) == "saveMissing","a missing blob");
        Need(broken("SARC0015",v => File.WriteAllBytes(Path.Combine(v,"manifest"),SaveFiles.Manifest("../escape","x",new[]{SaveFiles.DataBlob,SaveFiles.HeaderBlob}))) == "saveName","a bad name");
        File.WriteAllBytes(Path.Combine(bad,"lone.dat"),Data("SARC0016",2048,8));
        Need(Refused(() => SaveFiles.Plan(new[]{Path.Combine(bad,"lone.dat")},false,p.ActiveData)) == "saveHeader","a data blob alone");
        string zip = Path.Combine(root,"escape.zip");
        using (var disk = File.Create(zip))
        using (var archive = new ZipArchive(disk,ZipArchiveMode.Create))
        using (var w = new StreamWriter(archive.CreateEntry("../escaped.txt").Open())) w.Write("out");
        Need(Refused(() => SaveFiles.Plan(new[]{zip},false,p.ActiveData)) == "badArchive" && !File.Exists(Path.Combine(root,"escaped.txt")),"an archive escaping its folder");
        File.WriteAllText(Path.Combine(root,"corrupt.zip"),"PK\u0003\u0004 not an archive");
        Need(Refused(() => SaveFiles.Plan(new[]{Path.Combine(root,"corrupt.zip")},false,p.ActiveData)) == "badArchive","a broken archive");
        var after = SaveFiles.List(p.ActiveData).Single();
        Need(after.Time == before.Time && Blob(after.Folder,0).SequenceEqual(Data("SARC0000",4096,1)) && Archives.History(history).Count == 0,"nothing written");
        foreach (var code in Locale.Codes) {
            var locale = new Locale(code);
            foreach (var key in new[]{"saveNone","saveNoneFolder","saveSignature","saveHeader","saveManifest","saveMissing","saveName","saveTooLarge","saveTooMany","saveLinked",
                    "saveNoTarget","saveSameFolder","savesHeld","badArchive"}) {
                string line = locale.Error(new Problem(key,"SARC0011"));
                Need(line.Length > 0 && line.IndexOf('\n') < 0 && line.Length <= 120,code + " " + key + ": one line");
            }
            foreach (var key in new[]{"saveFiles","saveFilesEmpty","saveFilesElsewhere","saveDelete","saveImportFolder","saveFilesFilter","saveDamaged","saveDeleteBody",
                    "saveReplaceBody","saveReplace","saveImportedData","saveImportedSame","saveRefused","beforeDelete","beforeImport"})
                Need(!String.IsNullOrEmpty(locale.T(key)),code + " " + key);
            foreach (var key in new[]{"saveDeleteOne","saveDeleteMany","saveDeletedOne","saveDeletedMany","saveReplaceOne","saveReplaceMany","saveImportedOne","saveImportedMany","saveLeftOne","saveLeftMany"})
                Need(locale.T(key,"7").Contains("7"),code + " " + key + " says its count or name");
        }
        Console.WriteLine("saveRefuse: not a save, wrong signature, header, manifest, missing blob, bad name, a lone data blob, an escaping or broken archive: each refused in one line in 7 languages, nothing written");
    }
}
}
