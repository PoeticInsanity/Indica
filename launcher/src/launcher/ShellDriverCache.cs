// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    void DriverCacheAfterRun(GameEntry g) {
        if (demo) return;
        DriverCacheFilled();
        var before = prefs.driverCacheFiles ?? new List<string>();
        string folder = DriverCache.Folder;
        var known = DriverCache.Learn(before,new[]{ g != null ? Path.Combine(TitleHome(g),"capabilities.json") : null, Path.Combine(home,"capabilities.json") },
            n => DriverCache.SizeIn(folder,n),DriverCache.Cap(hardware != null ? hardware.ram : null));
        if (!known.SequenceEqual(before)) { prefs.driverCacheFiles = known; Guard(Persist); }
        DriverCacheTidy(false);
    }
    internal List<string> DriverCacheTidy(bool forced) { return DriverCacheTidy(forced,DriverCache.Folder); }
    internal List<string> DriverCacheTidy(bool forced,string folder) {
        var done = new List<string>();
        if (demo) return done;
        var known = prefs.driverCacheFiles ?? new List<string>();
        bool tiered = DriverCache.Tiered;
        long cap = DriverCache.Cap(hardware != null ? hardware.ram : null,tiered);
        bool capChanged = !tiered && prefs.driverCacheCap != cap;
        if ((EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any() || known.Count == 0) return done;
        Func<string,long> size = n => DriverCache.SizeIn(folder,n);
        var due = forced ? known.Where(n => size(n) > 0).ToList() : DriverCache.Due(known,size,cap,capChanged);
        bool all = FreeDriverCache(folder,due,forced ? ", by the player" : capChanged ? ", the cap changed to " + (cap >> 20) + " MB"
            : ", over the threshold of " + (cap >> 20) + " MB",done);
        if (forced) driverCacheUnsaid = false;
        SayDriverCache();
        if (all && prefs.driverCacheCap != cap) { prefs.driverCacheCap = cap; Guard(Persist); }
        return done;
    }
    internal List<string> DriverCacheNewKey(string folder) {
        var done = new List<string>();
        string key = ShaderKeys.Of(build,ShaderKeys.Nvidia);
        if (demo || !DriverCache.Tiered || key == null || prefs.driverCacheKey == key) return done;
        var known = prefs.driverCacheFiles ?? new List<string>();
        bool filledAgain = prefs.driverCacheKey != null && prefs.library.Any(g => g.preload)
            && !(EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any();
        if (filledAgain) FreeDriverCache(folder,known.Where(n => DriverCache.SizeIn(folder,n) > 0).ToList(),", the engine's shader cache key changed",done);
        prefs.driverCacheKey = key; Guard(Persist);
        return done;
    }
    void DriverCacheFilled() {
        if (!prefs.driverCacheEmptied) return;
        prefs.driverCacheEmptied = false; Guard(Persist);
    }
    bool driverCacheUnsaid;
    void SayDriverCache() {
        if (!driverCacheUnsaid || toastHost == null || pal == null || CliRun != null) return;
        driverCacheUnsaid = false;
        Toast(T("driverCacheEmptied"),T("driverCacheEmptiedBody"),"info");
    }
    bool FreeDriverCache(string folder,List<string> due,string why,List<string> done) {
        bool all = true;
        long given = 0;
        foreach (string name in due) {
            long bytes; string aside;
            var freeing = DriverCache.Free(folder,name,line => Diagnostics.LauncherLog(home,line),out bytes,out aside);
            if (freeing == DriverCache.Freeing.None) { all = false; continue; }
            done.Add(name);
            if (freeing == DriverCache.Freeing.Deleted) {
                given += bytes;
                Diagnostics.LauncherLog(home,"Driver cache: " + name + " (" + (bytes >> 20) + " MB, " + bytes + " bytes) deleted" + why);
                continue;
            }
            if (prefs.driverCacheAside == null) prefs.driverCacheAside = new Dictionary<string,string>();
            prefs.driverCacheAside[aside] = DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",System.Globalization.CultureInfo.InvariantCulture);
            Guard(Persist);
            Diagnostics.LauncherLog(home,"Driver cache: " + name + " renamed " + aside + why + ", deleted at the next start");
        }
        if (done.Count > 0) { driverCacheUnsaid = true; if (!prefs.driverCacheEmptied) { prefs.driverCacheEmptied = true; Guard(Persist); } }
        if (given > 0) Diagnostics.LauncherLog(home,"Driver cache: " + given + " bytes (" + (given >> 20) + " MB) given back");
        return all;
    }
    internal void DriverCachePrune() { DriverCachePrune(DriverCache.Folder); }
    internal void DriverCachePrune(string folder) {
        if (demo || playing || working) return;
        if ((EnginePidsProbe != null ? EnginePidsProbe() : Product.EnginePids()).Any()) return;
        int count;
        long freed = DriverCache.Purge(folder,prefs.driverCacheAside,line => Diagnostics.LauncherLog(home,line),out count);
        if (count == 0) return;
        Diagnostics.LauncherLog(home,"Driver cache: " + count + " file(s) set aside before deleted, " + freed + " bytes (" + (freed >> 20) + " MB) given back");
        Guard(Persist);
    }
    void DriverCacheRow(Panel list) {
        string word = T("driverCacheClear");
        var clear = RowButton(word,delegate {
            if (demo || working) return;
            if (SavesHeld()) { Toast(T("savesHeld"),null,"info"); return; }
            Ask(word.TrimEnd('\u2026'),T("confirmDriverCache"),T("delete"),delegate {
                var set = DriverCacheTidy(true);
                Toast(T(set.Count > 0 ? "driverCacheCleared" : SavesHeld() ? "savesHeld" : "driverCacheNone"),null,"info");
            },true);
        });
        WhilePlaying(clear);
        SettingLine(list,T("driverCache"),clear,T("driverCacheHint"));
    }
}
}
