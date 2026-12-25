// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal enum RepairPhase { Unknown, Checking, Sound, Damaged, Fetching, Waiting, Replacing, Done, Failed }
internal enum RepairSource { Unknown, Asking, Found, Absent, Unreachable }

internal sealed class RepairState {
    internal RepairPhase Phase;
    internal RepairSource Source;
    internal IList<string> Missing = new string[0], Changed = new string[0], Replaced = new string[0];
    internal double? Percent;
    internal long Bytes;
    internal bool Restart;
    internal Problem Reason;
    internal string Why;

    internal bool Broken { get { return Missing.Count + Changed.Count > 0; } }
    internal bool Busy { get { return Phase == RepairPhase.Checking || Phase == RepairPhase.Fetching || Phase == RepairPhase.Waiting || Phase == RepairPhase.Replacing; } }
    internal bool CanRepair { get { return Broken && !Busy && Source == RepairSource.Found; } }
    internal RepairState Copy() { return (RepairState)MemberwiseClone(); }
}

internal sealed class PackageList {
    internal const int MaxText = 1 << 20;
    static readonly Regex Hex = new Regex(@"\A[0-9a-f]{64}\z");
    internal readonly List<string> Names = new List<string>();
    readonly Dictionary<string,string> sums = new Dictionary<string,string>(Files.Names);

    internal string Sum(string name) { string sha; return sums.TryGetValue(name,out sha) ? sha : null; }
    internal bool Complete { get { return Names.Contains(UpdateManifest.FileList) && Names.All(n => n == UpdateManifest.FileList || Sum(n) != null); } }

    internal static PackageList Parse(byte[] body) {
        try { return Parse(new UTF8Encoding(false,true).GetString(body).TrimStart('\uFEFF')); } catch (DecoderFallbackException) { return null; }
    }
    internal static PackageList Parse(string text) {
        IDictionary<string,object> doc;
        try { doc = Files.Json.DeserializeObject(text) as IDictionary<string,object>; }
        catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) return null; throw; }
        object files, hashes;
        if (doc == null || !doc.TryGetValue("files",out files) || !(files is IList)) return null;
        var list = new PackageList();
        var seen = new HashSet<string>(Files.Names);
        foreach (var item in (IList)files) {
            var name = item as string;
            if (name == null || !UpdateManifest.SafePath(name) || !seen.Add(name)) return null;
            list.Names.Add(name);
        }
        var given = doc.TryGetValue("sha256",out hashes) ? hashes as IDictionary<string,object> : null;
        if (given != null) foreach (var pair in given) {
            var sha = pair.Value as string;
            if (sha != null && Hex.IsMatch(sha) && seen.Contains(pair.Key)) list.sums[pair.Key] = sha;
        }
        return list;
    }
    internal static PackageList In(string install) {
        try {
            var file = new FileInfo(Path.Combine(install,UpdateManifest.FileList));
            return file.Exists && file.Length <= MaxText ? Parse(File.ReadAllText(file.FullName,Encoding.UTF8)) : null;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    internal static PackageList In(ZipArchiveEntry entry) {
        if (entry == null || entry.Length > MaxText) return null;
        using (var reader = new StreamReader(entry.Open(),new UTF8Encoding(false,true))) {
            try { return Parse(reader.ReadToEnd()); } catch (DecoderFallbackException) { return null; }
        }
    }
}

internal sealed class FileRepair {
    internal const string IncomingName = ".indica-repair", AsideName = ".indica-backup-repair", FolderName = "repair";
    const long Margin = 64L << 20;

    sealed class Shipped { internal string Name, Sha; internal long Size = -1; }
    sealed class Fresh { internal string Name, Sha; }

    internal string Install, Version, Channel;
    internal UpdateStore Store;
    internal UpdateSource Source;
    internal long Most = UpdateFeed.MostPackage;
    SignedFeed repairFeed;
    internal Action<RepairState> Said = s => {};
    internal Func<bool> Stop = () => false, Begin = () => true;
    internal Action<string> Log = line => {};
    internal Func<string,long> Free = FormerFolders.Free;
    internal Func<string,bool> CanWrite = Updater.Writable;
    internal int Pause = 500;

    readonly RepairState state = new RepairState();
    readonly Dictionary<string,string> read = new Dictionary<string,string>(Files.Names);
    HashSet<string> own;

    string Tag { get { return "v" + Version; } }
    string Package { get { return UpdateFeed.PackageName(Version); } }
    string At(string name) { return Path.Combine(Install,name); }
    string Incoming { get { return Path.Combine(Install,IncomingName); } }
    string Aside { get { return Path.Combine(Install,AsideName); } }
    string Downloads { get { return Path.Combine(Store.Root,FolderName); } }

    void Say(RepairPhase phase,double? percent = null) {
        state.Phase = phase; state.Percent = percent;
        Said(state.Copy());
    }
    RepairState Failed(string key,params object[] args) {
        state.Reason = new Problem(key,args);
        Log("not done: " + key + (args.Length > 0 ? " (" + String.Join(", ",args.Select(a => Convert.ToString(a,CultureInfo.InvariantCulture))) + ")" : ""));
        Say(RepairPhase.Failed);
        return state;
    }

    RepairState Look() {
        var shipped = Expected();
        if (shipped.Count == 0) return Failed("repairUnlisted");
        Compare(shipped);
        if (Stop()) return Stopped();
        if (state.Broken) {
            if (!CanWrite(Install)) state.Reason = new Problem("repairUnwritable");
            else if (Ask() != null) Weigh();
        }
        Say(state.Broken ? RepairPhase.Damaged : RepairPhase.Sound);
        return state;
    }
    void Weigh() {
        if (repairFeed == null) { state.Source = RepairSource.Absent; state.Reason = new Problem("repairAbsent"); return; }
        state.Source = RepairSource.Found; state.Reason = null; state.Bytes = repairFeed.PayloadSize;
        Log("Indica " + IndicaUpdate.Display(repairFeed.Version) + " signed payload: " + repairFeed.PayloadSize + " bytes");
    }

    RepairState Stopped() {
        Log("stopped by the player");
        Say(state.Broken ? RepairPhase.Damaged : RepairPhase.Unknown);
        return state;
    }
    internal RepairState Check() { return Try(Look); }
    internal RepairState Run() {
        try { return Try(Mend); }
        finally { Recover(Install); }
    }
    RepairState Try(Func<RepairState> act) {
        try { return act(); }
        catch (UpdateHttp.Failure e) {
            if (e.Kind == "stopped") return Stopped();
            Log("the download stopped (" + e.Kind + ", " + e.Message + ")");
            if (e.Kind == "size" || e.Kind == "hash" || e.Kind == "place" || e.Kind == "redirect") return Failed("repairRefused");
            state.Source = Answered(e);
            return Failed(SourceKey(state.Source));
        }
        catch (Problem e) { return Failed(e.Message == "updatePackage" ? "repairRefused" : e.Message,e.Args); }
        catch (Updater.LockedFile e) { return Failed("repairLocked",e.File); }
        catch (InvalidDataException) { return Failed("repairRefused"); }
        catch (Exception e) {
            if (!Diagnostics.Unavailable(e)) throw;
            return Failed("repairFailed",Files.Reason(e));
        }
    }

    RepairState Mend() {
        var shipped = Expected();
        if (shipped.Count == 0) return Failed("repairUnlisted");
        Compare(shipped);
        if (Stop()) return Stopped();
        if (!state.Broken && shipped.All(f => f.Sha != null || Files.Names.Equals(f.Name,UpdateManifest.FileList))) { Say(RepairPhase.Sound); return state; }
        if (!CanWrite(Install)) return Failed("repairUnwritable");
        var feed = Ask();
        if (state.Source != RepairSource.Found || feed == null) return Failed(SourceKey(state.Source));
        string zip = Fetch(feed);
        var fresh = Bring(zip);
        if (Stop()) return Stopped();
        if (fresh.Count == 0) {
            state.Missing = state.Changed = new string[0];
            Drop(Downloads);
            Say(RepairPhase.Sound);
            return state;
        }
        if (!Begin()) {
            Say(RepairPhase.Waiting);
            do {
                Thread.Sleep(Pause);
                if (Stop()) return Stopped();
            } while (!Begin());
        }
        Say(RepairPhase.Replacing);
        var done = new List<string>();
        try {
            foreach (var f in fresh) { Swap(f.Name); done.Add(f.Name); state.Restart |= Own(f.Name); }
        } finally { state.Replaced = done; }
        Log(done.Count + " file(s) replaced: " + String.Join(", ",done));
        foreach (var f in fresh) if (Read(f.Name) != f.Sha) return Failed("repairFailed",f.Name);
        string left = state.Missing.Concat(state.Changed).FirstOrDefault(name => !done.Contains(name,Files.Names));
        if (left != null) return Failed("repairFailed",left);
        state.Missing = state.Changed = new string[0];
        Drop(Downloads);
        Say(RepairPhase.Done);
        return state;
    }

    List<Shipped> Expected() {
        Say(RepairPhase.Checking);
        var files = new SortedDictionary<string,Shipped>(Files.Names);
        var list = PackageList.In(Install);
        own = list == null ? null : new HashSet<string>(list.Names,Files.Names);
        if (list != null) foreach (string name in list.Names) files[name] = new Shipped { Name = UpdateManifest.Local(name), Sha = list.Sum(name) };
        string text = KeptVersion.Channel(KeptVersion.InstalledPath(Store),Version);
        if (text != null) foreach (var f in UpdateManifest.Open(text,Version).files) {
            Shipped known;
            if (!files.TryGetValue(f.path,out known)) files[f.path] = known = new Shipped { Name = UpdateManifest.Local(f.path) };
            if (known.Sha == null) { known.Sha = f.sha256; known.Size = f.size; }
        }
        return files.Values.ToList();
    }

    void Compare(List<Shipped> shipped) {
        var missing = new List<string>();
        var changed = new List<string>();
        for (int i = 0; i < shipped.Count && !Stop(); i++) {
            var f = shipped[i];
            var file = new FileInfo(At(f.Name));
            if (!file.Exists) missing.Add(f.Name);
            else if (f.Sha == null ? file.Length == 0 && !Blank(f.Name) : (f.Size >= 0 && file.Length != f.Size) || Read(f.Name) != f.Sha) changed.Add(f.Name);
            if (i % 16 == 15) Say(RepairPhase.Checking,(double)(i + 1) / shipped.Count);
        }
        state.Missing = missing; state.Changed = changed;
        Log("files compared: " + shipped.Count + ", missing " + missing.Count + ", changed " + changed.Count
            + (state.Broken ? " (" + String.Join(", ",missing.Concat(changed).Take(20)) + ")" : ""));
    }
    static bool Blank(string name) { return Files.Names.Equals(Path.GetExtension(name),".py"); }
    string Read(string name) {
        try { return read[name] = Updater.HashFile(At(name)); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }

    SignedFeed Ask() {
        repairFeed = null;
        state.Source = RepairSource.Asking;
        Said(state.Copy());
        if (Source == null) { state.Source = RepairSource.Unreachable; state.Reason = new Problem("repairUnreachable"); return null; }
        string channel = String.IsNullOrEmpty(Channel) ? IndicaUpdate.DefaultChannel(Version) : Channel;
        try {
            if (!Source.AcceptsChannel(channel)) { state.Source = RepairSource.Absent; state.Reason = new Problem("repairAbsent"); Log("the configured source is not the Indica " + channel + " feed"); return null; }
            byte[] body = UpdateHttp.GetFeed(Source.FeedUri(channel),IndicaUpdate.MaxFeedBytes);
            SignedFeed feed; Problem problem; string why;
            if (!IndicaUpdate.Read(body,Source,channel,out feed,out problem,out why)) {
                state.Source = RepairSource.Absent; state.Reason = problem ?? new Problem("updateUntrusted");
                Log("the Indica update feed was refused: " + why);
                return null;
            }
            if (feed.Version != Version) {
                state.Source = RepairSource.Absent; state.Reason = new Problem("repairAbsent");
                Log("the signed Indica " + channel + " feed offers Indica " + IndicaUpdate.Display(feed.Version) + ", not Indica " + IndicaUpdate.Display(Version));
                return null;
            }
            repairFeed = feed; state.Source = RepairSource.Found; state.Reason = null;
            Log("Indica " + IndicaUpdate.Display(Version) + " signed payload found on the " + channel + " feed");
            return feed;
        } catch (UpdateHttp.Failure e) {
            state.Source = Answered(e);
            state.Reason = new Problem(SourceKey(state.Source));
            Log("the Indica " + channel + " update feed: " + state.Source.ToString().ToLowerInvariant() + " (" + e.Kind + ", " + e.Message + ")");
            return null;
        }
    }
    static RepairSource Answered(UpdateHttp.Failure e) {
        return e.Kind == "status" && (e.Status == 401 || e.Status == 403 || e.Status == 404) ? RepairSource.Absent : RepairSource.Unreachable;
    }
    static string SourceKey(RepairSource source) { return source == RepairSource.Absent ? "repairAbsent" : "repairUnreachable"; }

    string Fetch(SignedFeed feed) {
        Files.NoLinks(Downloads);
        Directory.CreateDirectory(Downloads);
        string zip = Path.Combine(Downloads,IndicaUpdate.PayloadAsset);
        if (File.Exists(zip)) File.Delete(zip);
        Say(RepairPhase.Fetching,0);
        UpdateHttp.Download(Source,feed,zip,Most,(got,size) => {
            double? percent = size > 0 ? Math.Floor(100.0 * got / size) / 100 : (double?)null;
            state.Bytes = Math.Max(0,size);
            if (percent != state.Percent) Say(RepairPhase.Fetching,percent);
        },Stop);
        Log(IndicaUpdate.PayloadAsset + " of Indica " + IndicaUpdate.Display(feed.Version) + " downloaded and checked");
        return zip;
    }
    void Room(string folder,long bytes) {
        long free = Free(folder);
        if (free >= 0 && free < bytes + Margin) throw NoRoom(folder,bytes);
    }
    Problem NoRoom(string folder,long bytes) {
        return new Problem("repairNoRoom",FormerFolders.Drive(folder),(bytes + Margin + (1 << 20) - 1) >> 20,Math.Max(0,Free(folder)) >> 20);
    }

    List<Fresh> Bring(string zip) {
        Files.NoLinks(Incoming);
        Files.RemoveTree(Incoming);
        Say(RepairPhase.Checking,0);
        using (var stream = File.OpenRead(zip))
        using (var archive = new ZipArchive(stream,ZipArchiveMode.Read)) {
            var entries = new Dictionary<string,ZipArchiveEntry>(Files.Names);
            long total = 0;
            foreach (var entry in archive.Entries) {
                if (entry.FullName.EndsWith("/",StringComparison.Ordinal)) continue;
                if (!UpdateManifest.SafePath(entry.FullName) || entries.ContainsKey(entry.FullName) || entries.Count >= UpdateManifest.MostFiles ||
                    entry.Length < 0 || entry.Length > UpdateManifest.MostFile) throw new Problem("repairRefused");
                entries[entry.FullName] = entry;
                total += entry.Length;
            }
            ZipArchiveEntry inventory;
            entries.TryGetValue(UpdateManifest.FileList,out inventory);
            var list = PackageList.In(inventory);
            if (total > UpdateManifest.MostTotal || list == null || inventory.FullName != UpdateManifest.FileList ||
                list.Names.Count != entries.Count || !list.Names.All(entries.ContainsKey)) throw new Problem("repairRefused");
            var fresh = new List<Fresh>();
            var broken = new List<ZipArchiveEntry>();
            int seen = 0;
            foreach (var entry in entries.Values) {
                if (Stop()) return fresh;
                if (Mine(entry.FullName) && !Same(entry,list.Sum(entry.FullName))) broken.Add(entry);
                if (++seen % 16 == 0) Say(RepairPhase.Checking,(double)seen / entries.Count);
            }
            long bytes = broken.Sum(e => e.Length);
            Room(Install,bytes);
            foreach (var entry in broken.OrderBy(e => Own(UpdateManifest.Local(e.FullName)) ? 1 : 0)) {
                string name = UpdateManifest.Local(entry.FullName), target = Path.Combine(Incoming,name), want = list.Sum(entry.FullName);
                Directory.CreateDirectory(Path.GetDirectoryName(target));
                string sha;
                try { sha = UpdateFeed.Copy(entry,target); }
                catch (IOException e) { if (!Files.DiskFull(e)) throw; throw NoRoom(Install,bytes); }
                Files.Settle(target);
                if ((want != null && sha != want) || Updater.HashFile(target) != sha) throw new Problem("repairRefused");
                fresh.Add(new Fresh { Name = name, Sha = sha });
            }
            return fresh;
        }
    }
    bool Mine(string name) { return own == null || (own.Contains(name) && !Files.Names.Equals(name,UpdateManifest.FileList)); }
    bool Same(ZipArchiveEntry entry,string want) {
        string name = UpdateManifest.Local(entry.FullName), mine;
        var file = new FileInfo(At(name));
        if (!file.Exists || file.Length != entry.Length) return false;
        if (!read.TryGetValue(name,out mine)) mine = Read(name);
        return mine != null && mine == (want ?? UpdateFeed.Copy(entry,null));
    }

    void Swap(string name) {
        var one = new[]{ name };
        FileSwap.Forward(Install,Aside,Incoming,File.Exists(At(name)) ? one : new string[0],one);
    }
    static bool Own(string name) {
        string kind = Path.GetExtension(name);
        return Path.GetFileName(name) == name && (ProductNames.IsLauncher(name) || Files.Names.Equals(kind,".dll"));
    }

    static void Drop(string folder) {
        try { Files.NoLinks(folder); Files.RemoveTree(folder); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }

    internal static int Recover(string install) {
        string aside = Path.Combine(install,AsideName);
        int back = 0;
        try {
            foreach (string old in Files.Tree(aside).Where(f => File.Exists(f) && !FileSwap.Unfinished(f)).ToList()) {
                string at = Path.Combine(install,old.Substring(aside.Length + 1));
                if (File.Exists(at)) continue;
                Directory.CreateDirectory(Path.GetDirectoryName(at));
                File.Move(old,at);
                back++;
            }
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return back; }
        Drop(aside);
        Drop(Path.Combine(install,IncomingName));
        return back;
    }
}
}
