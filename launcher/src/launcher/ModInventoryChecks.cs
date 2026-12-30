// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;

namespace Coroq {
// Read-only synthetic checks for ModInventory: global and per-game ownMods
// lists, hooks/off-hooks, QoL native rows staying out of the Mods tab, conflict
// evaluation, and zero file/preference mutations.
internal static class ModInventoryChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("modInventory: " + what);
    }

    static string Sha(byte[] bytes) {
        using (var stream = new MemoryStream(bytes)) return Files.Hash(stream);
    }

    static ModInventoryItem Find(List<ModInventoryItem> rows,string id) {
        return rows.FirstOrDefault(r => String.Equals(r.Id,id,StringComparison.OrdinalIgnoreCase));
    }

    internal static void Run(string root) {
        Need(!String.IsNullOrEmpty(root) && Path.IsPathRooted(root),"test root is rooted");
        string parent = Path.Combine(root,"mod-inventory");
        Directory.CreateDirectory(parent);
        string oldManifest = Qol.ManifestOverride;
        Dictionary<string,QolBuiltInPin> oldPins = QolCatalog.TestPins;
        try {
            using (var fx = new ReliabilityFixture(parent,"case")) {
                Qol.ManifestOverride = fx.Resolve("qol/manifest.json");
                string h1 = fx.Resolve("hooks/hook1.dll");
                string h2 = fx.Resolve("hooks/hook2.dll");
                string h3 = fx.Resolve("hooks/hook3.dll");
                fx.WriteBytes(h1,new byte[]{ 1,2,3 });
                fx.WriteBytes(h2,new byte[]{ 4,5,6 });
                fx.WriteBytes(h3,new byte[]{ 7,8,9 });
                fx.WriteBytes(Path.Combine(fx.ModsFolder,"Alpha.dll"),new byte[]{ 0x4D,0x5A });
                fx.WriteBytes(Path.Combine(fx.ModsFolder,"Beta.dll"),new byte[]{ 0x4D,0x5A });
                fx.WriteBytes(Path.Combine(fx.ModsFolder,"Gamma.dll"),new byte[]{ 0x4D,0x5A });

                byte[] motelsDll = new byte[]{ 10,20,30,40 };
                byte[] homesteadDll = new byte[]{ 50,60,70,80 };
                byte[] dataA = new byte[]{ 1,1,1 };
                byte[] dataB = new byte[]{ 2,2 };
                string native = Path.Combine(fx.QolStore,"native");
                fx.WriteBytes(Path.Combine(native,Qol.MotelsDll),motelsDll);
                fx.WriteBytes(Path.Combine(native,Qol.HomesteadDll),homesteadDll);
                fx.WriteBytes(Path.Combine(native,Qol.HomesteadData,"data","a.bin"),dataA);
                fx.WriteBytes(Path.Combine(native,Qol.HomesteadData,"data","b.bin"),dataB);
                fx.WriteText(Path.Combine(fx.QolStore,Qol.StateFileName),
                    "{\"schema\":1,\"items\":[{\"id\":\"leonida_motels\",\"enabled\":true,\"version\":\"0.8.0\"},{\"id\":\"homestead\",\"enabled\":false}]}");

                QolCatalog.TestPins = new Dictionary<string,QolBuiltInPin>(Files.Names) {
                    { Qol.MotelsId, new QolBuiltInPin { Id = Qol.MotelsId, AssetSize = 10, AssetSha256 = Sha(new byte[]{ 9 }),
                        RuntimeDll = Qol.MotelsDll, RuntimeDllSize = motelsDll.Length, RuntimeDllSha256 = Sha(motelsDll) } },
                    { Qol.HomesteadId, new QolBuiltInPin { Id = Qol.HomesteadId, AssetSize = 10, AssetSha256 = Sha(new byte[]{ 8 }),
                        RuntimeDll = Qol.HomesteadDll, RuntimeDllSize = homesteadDll.Length, RuntimeDllSha256 = Sha(homesteadDll),
                        RuntimeDataDir = Qol.HomesteadData, RuntimeDataCount = 2, RuntimeDataBytes = dataA.Length + dataB.Length } }
                };
                QolCatalog.ResetCache();
                QolCatalog catalog = QolCatalog.Load();

                fx.Prefs.mods = new List<string> { "Alpha.dll","Beta.dll" };
                fx.Prefs.scriptHooks = new List<string> { h1 };
                fx.Prefs.scriptHooksOff = new List<string> { h2 };
                var globalGame = new GameEntry { title = "Fixture", ownMods = false };
                string prefsBefore = Files.Json.Serialize(fx.Prefs);
                string treeBefore = fx.DigestText(fx.Root);
                ModInventory global = ModInventory.Scan(fx.Prefs,globalGame,fx.Local,fx.QolStore,catalog);
                Need(fx.DigestText(fx.Root) == treeBefore,"global scan does not write or add files");
                Need(Files.Json.Serialize(fx.Prefs) == prefsBefore,"global scan leaves preferences untouched");
                Need(global.UserMods.Count == 3,"global scan lists three user mods");
                ModInventoryItem alpha = Find(global.UserMods,"Alpha.dll");
                ModInventoryItem beta = Find(global.UserMods,"Beta.dll");
                ModInventoryItem gamma = Find(global.UserMods,"Gamma.dll");
                Need(alpha != null && alpha.Enabled && alpha.Order == 1 && alpha.Source == ModInventory.SourceUserMod && alpha.Present && alpha.Path != null
                    && alpha.Kind == DllKind.Wrong,"Alpha is enabled first and classified read-only");
                Need(beta != null && beta.Enabled && beta.Order == 2,"Beta is enabled second");
                Need(gamma != null && !gamma.Enabled && gamma.Order == 0 && gamma.Present,"Gamma is discovered but disabled");
                Need(global.UserHooks.Count == 2,"global hooks include on and off lists");
                ModInventoryItem hook1 = Find(global.UserHooks,h1), hook2 = Find(global.UserHooks,h2);
                Need(hook1 != null && hook1.Enabled && hook1.ScriptHook && hook1.Kind == DllKind.Hook && hook1.Present,"hook1 is enabled");
                Need(hook2 != null && !hook2.Enabled && hook2.ScriptHook && hook2.Present,"hook2 is off");
                Need(global.UserMods.Count(r => r.Source == ModInventory.SourceQolNative) == 0 && global.ModsTabRows == global.UserMods,
                    "Mods tab rows contain only user mods");

                Need(global.QolNative.Count == 2,"QoL native inventory lists the two download-only rows only");
                ModInventoryItem motels = Find(global.QolNative,Qol.MotelsId);
                ModInventoryItem homestead = Find(global.QolNative,Qol.HomesteadId);
                Need(motels != null && homestead != null,"QoL native rows are present separately");
                Need(motels.Source == ModInventory.SourceQolNative && motels.Enabled && motels.Present && motels.Installed && motels.Healthy
                    && motels.Version == "0.8.0" && motels.ArchivePin != null && motels.RuntimePin != null,"Motels native row is enabled, installed and healthy");
                Need(homestead.Source == ModInventory.SourceQolNative && !homestead.Enabled && homestead.Present && homestead.Installed && homestead.Healthy
                    && homestead.Version == "0.4.1","Homestead native row is disabled, installed and healthy");
                Need(Find(global.UserMods,Qol.MotelsId) == null && Find(global.UserMods,Qol.HomesteadId) == null
                    && global.UserMods.All(r => r.Source != ModInventory.SourceQolNative),"QoL native rows never appear in Mods tab rows");

                var ownNull = new GameEntry { title = "Own", ownMods = true, mods = null, scriptHooks = null, scriptHooksOff = null };
                string treeBeforeOwn = fx.DigestText(fx.Root);
                ModInventory ownEmpty = ModInventory.Scan(fx.Prefs,ownNull,fx.Local,fx.QolStore,catalog);
                Need(fx.DigestText(fx.Root) == treeBeforeOwn,"ownMods null scan does not write files");
                Need(ownNull.mods == null && ownNull.scriptHooks == null && ownNull.scriptHooksOff == null,"ownMods null lists are not lazily initialized");
                Need(ownEmpty.UserMods.Count == 3 && ownEmpty.UserMods.All(r => !r.Enabled),"ownMods with null lists enables no global mods");
                Need(ownEmpty.UserHooks.Count == 0,"ownMods with null hook lists exposes no global hooks");

                var ownGame = new GameEntry { title = "Own2", ownMods = true, mods = new List<string> { "Gamma.dll" },
                    scriptHooks = new List<string> { h3 }, scriptHooksOff = new List<string> { h1 } };
                string ownPrefsBefore = Files.Json.Serialize(fx.Prefs);
                ModInventory own = ModInventory.Scan(fx.Prefs,ownGame,fx.Local,fx.QolStore,catalog);
                Need(Files.Json.Serialize(fx.Prefs) == ownPrefsBefore,"per-game scan does not mutate global preferences");
                Need(ownGame.mods.SequenceEqual(new[]{ "Gamma.dll" }) && ownGame.scriptHooks.SequenceEqual(new[]{ h3 })
                    && ownGame.scriptHooksOff.SequenceEqual(new[]{ h1 }),"per-game lists are not mutated");
                ModInventoryItem ownGamma = Find(own.UserMods,"Gamma.dll"), ownAlpha = Find(own.UserMods,"Alpha.dll");
                Need(ownGamma != null && ownGamma.Enabled && ownGamma.Order == 1,"ownMods list enables its mod");
                Need(ownAlpha != null && !ownAlpha.Enabled,"global mods are not enabled under ownMods");
                ModInventoryItem ownHook3 = Find(own.UserHooks,h3), ownHook1 = Find(own.UserHooks,h1), ownHook2 = Find(own.UserHooks,h2);
                Need(ownHook3 != null && ownHook3.Enabled && ownHook1 != null && !ownHook1.Enabled && ownHook2 == null,
                    "ownMods hooks use per-game on/off lists only");

                // Conflict evaluation follows effective ownMods lists and never mutates them.
                fx.WriteBytes(Path.Combine(fx.ModsFolder,"Motels.dll"),new byte[]{ 0x4D,0x5A });
                fx.WriteText(Path.Combine(fx.QolStore,"state.json"),
                    "{\"schema\":1,\"items\":[{\"id\":\"leonida_motels\",\"enabled\":true,\"version\":\"0.8.0\"},{\"id\":\"homestead\",\"enabled\":false}]}");
                var conflictGame = new GameEntry { ownMods = true, mods = new List<string> { "motels.dll" },
                    scriptHooks = new List<string> { Path.Combine(fx.QolStore,"native","custom.dll") }, scriptHooksOff = new List<string>() };
                var conflictPrefs = new Preferences { mods = new List<string> { "homestead.dll" }, scriptHooks = new List<string> { h3 }, scriptHooksOff = new List<string>() };
                string conflictPrefsBefore = Files.Json.Serialize(conflictPrefs);
                ModInventory conflictInv = ModInventory.Scan(conflictPrefs,conflictGame,fx.Local,fx.QolStore,catalog);
                List<ModConflict> motelsConflicts = conflictInv.ConflictsFor(Qol.MotelsId,conflictPrefs,conflictGame);
                Need(motelsConflicts.Any(c => c.OtherSource == ModInventory.SourceUserMod && c.OtherName == "motels.dll"),"ownMods motels basename conflicts with Motels");
                Need(motelsConflicts.Any(c => c.OtherSource == ModInventory.SourceUserHook && c.OtherName.EndsWith("custom.dll",StringComparison.OrdinalIgnoreCase)),
                    "hook inside QoL store conflicts with Motels");
                List<ModConflict> homesteadConflicts = conflictInv.ConflictsFor(Qol.HomesteadId,conflictPrefs,conflictGame);
                Need(homesteadConflicts.All(c => c.OtherName != "homestead.dll"),"ownMods ignores global mod list for conflicts");
                Need(conflictInv.ConflictsFor(QolRows.Homestead,conflictPrefs,conflictGame).Any(c => c.OtherSource == ModInventory.SourceUserHook),
                    "state id aliases resolve to native rows");
                conflictGame.ownMods = false;
                List<ModConflict> globalConflicts = conflictInv.ConflictsFor(Qol.HomesteadId,conflictPrefs,conflictGame);
                Need(globalConflicts.Any(c => c.OtherSource == ModInventory.SourceUserMod && c.OtherName == "homestead.dll"),
                    "global mods list conflicts apply when ownMods is off");
                Need(conflictInv.ConflictsFor(Qol.MotelsId,conflictPrefs,conflictGame).Count == 0,"global hooks do not conflict with Motels");
                Dictionary<string,List<ModConflict>> map = conflictInv.ConflictMap(conflictPrefs,conflictGame,catalog);
                Need(map.ContainsKey(Qol.HomesteadId) && map[Qol.HomesteadId].Count > 0 && !map.ContainsKey(Qol.MotelsId),
                    "conflict map contains only rows with conflicts");
                Need(Files.Json.Serialize(conflictPrefs) == conflictPrefsBefore && conflictPrefs.mods.SequenceEqual(new[]{ "homestead.dll" }),
                    "conflict evaluation leaves preferences untouched");
                Need(conflictInv.UserMods.Any(r => String.Equals(r.Id,"Motels.dll",StringComparison.OrdinalIgnoreCase) && r.Source == ModInventory.SourceUserMod)
                    && conflictInv.QolNative.Any(r => r.Id == Qol.MotelsId && r.Source == ModInventory.SourceQolNative)
                    && conflictInv.ModsTabRows.All(r => r.Source != ModInventory.SourceQolNative),
                    "user Motels.dll stays a user row while the QoL native row stays separate");
                var liveGame = new GameEntry { ownMods = true, mods = new List<string>(), scriptHooks = new List<string> { fx.Resolve("hooks/ViceHook.dll") },
                    scriptHooksOff = new List<string>() };
                fx.WriteBytes(fx.Resolve("hooks/ViceHook.dll"),new byte[]{ 1 });
                var liveInv = ModInventory.Scan(conflictPrefs,liveGame,fx.Local,fx.QolStore,catalog);
                Need(liveInv.ConflictsFor(Qol.FairRacesId,conflictPrefs,liveGame).Any(c => c.OtherName.EndsWith("ViceHook.dll",StringComparison.OrdinalIgnoreCase)),
                    "live row conflicts with loader basename from effective hooks");

                // Partial marker makes the Homestead native row unhealthy but still installed.
                fx.WriteText(Path.Combine(fx.QolStore,".partial-homestead"),"partial");
                ModInventory partialInv = ModInventory.Scan(conflictPrefs,globalGame,fx.Local,fx.QolStore,catalog);
                ModInventoryItem partialHomestead = Find(partialInv.QolNative,Qol.HomesteadId);
                Need(partialHomestead != null && partialHomestead.Installed && partialHomestead.Present && !partialHomestead.Healthy,
                    "partial marker is reported as unhealthy without mutating anything");
                fx.Prefs.mods = new List<string> { "Alpha.dll","Beta.dll" };
                fx.Prefs.scriptHooks = new List<string> { h1 };
                fx.Prefs.scriptHooksOff = new List<string> { h2 };
            }
        } finally {
            Qol.ManifestOverride = oldManifest;
            QolCatalog.TestPins = oldPins;
            QolCatalog.ResetCache();
        }
        Console.WriteLine("modInventory: global/per-game mods and hooks, QoL native separation, conflicts and zero mutations checked");
    }
}
}
