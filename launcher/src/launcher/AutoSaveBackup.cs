// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
// Bounded automatic save backups at safe session boundaries. Archives owns
// snapshot creation, verification, history and restore; SaveSnapshots owns
// the shared recovery manifest contract. A new snapshot is staged in a hidden
// directory beside the history, verified, published by rename, verified again,
// and only then may older automatic copies be pruned. Any failure leaves old
// known-good copies untouched and removes the staged partial work.
internal static class AutoSaveBackup {
    internal const int Keep = 5, StaleStageLimit = 8, StaleStageEntries = 64;
    internal const string ActiveFile = ".active";
    internal static readonly TimeSpan StaleStageAge = TimeSpan.FromHours(24);
    internal static readonly string[] Reasons = { "beforeLaunch", "afterExit" };
    internal static Action<string> Step;
    static void Seam(string name) { var action = Step; if (action != null) action(name); }
    static Problem PinsUnreadable() { return new Problem("pinsUnreadable"); }
    internal static bool Automatic(string reason) { return String.Equals(reason,"beforeLaunch",StringComparison.Ordinal) || String.Equals(reason,"afterExit",StringComparison.Ordinal); }

    internal static bool StageName(string name) {
        const string prefix = ".auto-";
        if (String.IsNullOrEmpty(name) || name.Length != prefix.Length + 32 || !name.StartsWith(prefix,StringComparison.Ordinal)) return false;
        for (int i = prefix.Length; i < name.Length; i++) {
            char c = name[i];
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        }
        return true;
    }

    static void KeepMarker(string stage) {
        try {
            if (!Directory.Exists(stage)) return;
            string marker = Path.Combine(stage,ActiveFile);
            if (!File.Exists(marker)) File.WriteAllText(marker,"1");
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
    }

    // Remove only stale hidden automatic-backup stages directly under history.
    // Current stages hold an exclusive .active lease; a locked lease, a recent
    // markerless folder, a reparse/link, too many entries or any cleanup error
    // is preserved. Valid snapshot files at history root are never candidates.
    internal static int SweepStaleStages(string history) {
        int removed = 0;
        if (String.IsNullOrEmpty(history)) return 0;
        string historyFull;
        try { historyFull = Files.Full(history); } catch (Problem) { return 0; }
        try {
            if (!Directory.Exists(historyFull)) return 0;
            Files.NoLinks(historyFull);
            int examined = 0;
            foreach (string path in Directory.EnumerateDirectories(historyFull,".auto-*",SearchOption.TopDirectoryOnly)) {
                try {
                    string full;
                    try { full = Files.Full(path); } catch (Problem) { continue; }
                    if (!Files.Names.Equals(Path.GetDirectoryName(full),historyFull)) continue;
                    if (!StageName(Path.GetFileName(full))) continue;
                    FileAttributes attributes;
                    try { attributes = File.GetAttributes(full); }
                    catch (Exception e) {
                        if (e is IOException || e is UnauthorizedAccessException) continue;
                        throw;
                    }
                    if ((attributes & FileAttributes.Directory) == 0 || FolderPath.Linked(full,attributes)) continue;
                    try { Files.NoLinks(full); } catch (Problem) { continue; }
                    if (examined++ >= StaleStageLimit) break;
                    string activePath = Path.Combine(full,ActiveFile);
                    FileStream active = null;
                    bool hasMarker = File.Exists(activePath);
                    if (hasMarker) {
                        try { active = new FileStream(activePath,FileMode.Open,FileAccess.ReadWrite,FileShare.None); }
                        catch (Exception e) {
                            if (e is OutOfMemoryException) throw;
                            if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) continue;
                            throw;
                        }
                    } else {
                        DateTime written;
                        try { written = Directory.GetLastWriteTimeUtc(full); }
                        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException) continue; throw; }
                        if (DateTime.UtcNow - written < StaleStageAge) continue;
                    }
                    try {
                        bool safe = true;
                        int entries = 0;
                        try {
                            foreach (string entry in Files.Tree(full)) {
                                if (++entries > StaleStageEntries || Directory.Exists(entry)) { safe = false; break; }
                            }
                        } catch (Problem) { safe = false; }
                        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) safe = false; else throw; }
                        if (!safe) continue;
                    } finally {
                        if (active != null) try { active.Dispose(); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                    }
                    try { Files.RemoveTree(full); removed++; }
                    catch (Exception e) { if (e is OutOfMemoryException) throw; KeepMarker(full); }
                } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            }
        } catch (Exception e) { if (e is OutOfMemoryException) throw; }
        return removed;
    }

    internal static string Backup(Preferences prefs,string history,string build,string reason,Func<bool> held = null) {
        if (prefs == null) throw new ArgumentNullException("prefs");
        if (String.IsNullOrEmpty(history)) throw new ArgumentException("history");
        if (String.IsNullOrEmpty(build)) throw new ArgumentException("build");
        if (!Automatic(reason)) throw new ArgumentException("automatic reason");
        if (held != null && held()) return null;
        string data = prefs.ActiveData;
        SweepStaleStages(history);
        if (Archives.Unchanged(data,history)) return null;
        string stage = Path.Combine(history,".auto-" + Guid.NewGuid().ToString("N"));
        FileStream active = null;
        try {
            Directory.CreateDirectory(stage);
            active = new FileStream(Path.Combine(stage,ActiveFile),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None);
            active.WriteByte(1); active.Flush();
            Seam("write");
            string staged = Archives.Write(data,stage,build,reason,null);
            Seam("verify");
            var source = new SaveSnapshots(prefs,history,build);
            source.Inspect(staged);
            if (held != null && held()) return null;
            string final = Path.Combine(history,Path.GetFileName(staged));
            if (File.Exists(final))
                final = Path.Combine(history,DateTime.UtcNow.ToString("yyyyMMdd-HHmmss-fffffff",CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N") + ".zip");
            Seam("rename");
            File.Move(staged,final);
            try { source.Inspect(final); }
            catch {
                try { if (File.Exists(final)) File.Delete(final); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
                throw;
            }
            if (held != null && held()) return final;
            Seam("prune");
            Archives.Prune(history,prefs);
            PruneAutomatic(history,final,Keep);
            return final;
        } finally {
            if (active != null) try { active.Dispose(); } catch (Exception e) { if (e is OutOfMemoryException) throw; }
            try { if (Directory.Exists(stage)) Files.RemoveTree(stage); }
            catch (Exception e) {
                if (e is OutOfMemoryException || !(e is IOException || e is UnauthorizedAccessException)) throw;
                KeepMarker(stage);
            }
        }
    }

    static HashSet<string> ReadPins(string history) {
        var pins = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string file = Path.Combine(history,Archives.PinsFile);
        if (!File.Exists(file)) return pins;
        List<string> names;
        try {
            if (new FileInfo(file).Length > (1 << 20)) throw PinsUnreadable();
            names = Files.Json.Deserialize<List<string>>(File.ReadAllText(file));
        } catch (Exception e) {
            if (e is OutOfMemoryException || e is Problem) throw;
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException) throw PinsUnreadable();
            throw;
        }
        if (names == null) throw PinsUnreadable();
        foreach (string name in names)
            if (name != null && name.EndsWith(".zip",StringComparison.OrdinalIgnoreCase) && name.IndexOfAny(new[]{ '\\','/' }) < 0) pins.Add(name);
        return pins;
    }

    static void PruneAutomatic(string history,string newest,int keep) {
        var pins = ReadPins(history);
        var valid = Archives.History(history).Where(s => !s.Damaged && s.Info != null && Automatic(s.Info.reason) && String.IsNullOrEmpty(s.Info.label)).ToList();
        string newestName = Path.GetFileName(newest);
        var ordered = new List<Snapshot>();
        var fresh = valid.FirstOrDefault(s => Files.Names.Equals(Path.GetFileName(s.Path),newestName));
        if (fresh != null) ordered.Add(fresh);
        ordered.AddRange(valid.Where(s => !Files.Names.Equals(Path.GetFileName(s.Path),newestName)));
        var remove = new List<string>();
        int kept = 0;
        foreach (var snapshot in ordered) {
            string name = Path.GetFileName(snapshot.Path);
            if (fresh == snapshot || pins.Contains(name)) continue;
            if (kept < keep - (fresh == null ? 0 : 1)) { kept++; continue; }
            remove.Add(snapshot.Path);
        }
        for (int i = remove.Count - 1; i >= 0; i--) File.Delete(remove[i]);
    }
}
}
