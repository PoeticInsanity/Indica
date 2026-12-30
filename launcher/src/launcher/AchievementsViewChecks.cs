// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;

namespace Coroq {
// Synthetic, disposable temp-dir checks for the frozen read-only achievements
// view writer (schema v1). Covers schema/field limits, strict UTC, completion
// derivation 53/54 vs 54/54 (including unknown dates), profile isolation
// A/B/default, missing/corrupt/recovered/unsupported/refused stores without
// store mutation, malformed/unknown snapshot ids, deterministic atomic writes,
// no duplicate writes/mtime preservation, opt-out exact-file removal, trigger
// wiring (Install/Sync/ConfigureLaunch/Pump/watcher), quiet sync preservation,
// and direct --play view-before-engine-start with launch env preserved.
internal static class AchievementsViewChecks {
    const string Title = AchievementsModel.TitleId;
    static int cases;

    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("achievementsView: " + what);
    }

    static ReliabilityFixture Fixture(string parent,string name) {
        return new ReliabilityFixture(parent,name + "-" + (++cases).ToString(CultureInfo.InvariantCulture));
    }

    static DateTime At(int second) {
        return new DateTime(2026,12,28,9,0,10,DateTimeKind.Utc).AddSeconds(second);
    }

    static string Quote(string text) {
        return Files.Json.Serialize(text);
    }

    static string ViewPath(string home,Preferences prefs) {
        return Path.Combine(AchievementsBridge.DirFor(home,prefs),AchievementsView.FileName);
    }

    static string BridgeDir(string home,Preferences prefs) {
        return AchievementsBridge.DirFor(home,prefs);
    }

    static string StorePathOf(string home,Preferences prefs) {
        return AchievementsStore.PathFor(home,prefs);
    }

    static void WriteBytes(string path,byte[] bytes) {
        Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllBytes(path,bytes);
    }

    static void WriteText(string path,string text) {
        WriteBytes(path,new UTF8Encoding(false).GetBytes(text));
    }

    static string ReadText(string path) {
        return new UTF8Encoding(false,true).GetString(File.ReadAllBytes(path));
    }

    static byte[] ReadBytes(string path) {
        return File.ReadAllBytes(path);
    }

    static string HashFile(string path) {
        using (var stream = File.OpenRead(path)) return Files.Hash(stream);
    }

    static int IntOf(object value) {
        return Convert.ToInt32(value,CultureInfo.InvariantCulture);
    }

    static Dictionary<string,object> ReadJson(string path) {
        return Files.Json.Deserialize<Dictionary<string,object>>(ReadText(path));
    }

    static Dictionary<string,object> TryReadJson(string path) {
        try {
            if (!File.Exists(path)) return null;
            return ReadJson(path);
        } catch (Exception) {
            return null;
        }
    }

    static bool NoControl(string text) {
        if (text == null) return false;
        for (int i = 0; i < text.Length; i++) if (Char.IsControl(text[i])) return false;
        return true;
    }

    // Independent UTC validator for the checks (not calling AchievementsView).
    static bool Utc(string text) {
        if (text == null || text.Length < 20 || text.Length > 28) return false;
        if (text[4] != '-' || text[7] != '-' || text[10] != 'T' || text[13] != ':' || text[16] != ':') return false;
        int digitsEnd;
        if (text.Length == 20) {
            if (text[19] != 'Z') return false;
            digitsEnd = 19;
        } else {
            int fraction = text.Length - 21;
            if (fraction < 1 || fraction > 7) return false;
            if (text[19] != '.' || text[text.Length - 1] != 'Z') return false;
            for (int i = 20; i < text.Length - 1; i++) if (text[i] < '0' || text[i] > '9') return false;
            digitsEnd = 19;
        }
        for (int i = 0; i < digitsEnd; i++) {
            if (i == 4 || i == 7 || i == 10 || i == 13 || i == 16) continue;
            if (text[i] < '0' || text[i] > '9') return false;
        }
        int year = Int32.Parse(text.Substring(0,4),CultureInfo.InvariantCulture);
        int month = Int32.Parse(text.Substring(5,2),CultureInfo.InvariantCulture);
        int day = Int32.Parse(text.Substring(8,2),CultureInfo.InvariantCulture);
        int hour = Int32.Parse(text.Substring(11,2),CultureInfo.InvariantCulture);
        int minute = Int32.Parse(text.Substring(14,2),CultureInfo.InvariantCulture);
        int second = Int32.Parse(text.Substring(17,2),CultureInfo.InvariantCulture);
        if (year < 1 || year > 9999 || month < 1 || month > 12 || hour > 23 || minute > 59 || second > 59) return false;
        int[] days = { 31,28,31,30,31,30,31,31,30,31,30,31 };
        int most = days[month - 1];
        if (month == 2 && ((year % 4 == 0 && year % 100 != 0) || year % 400 == 0)) most = 29;
        return day >= 1 && day <= most;
    }

    static string EntryValue(int percent,string unlocked = null,int revision = 1,string lastObserved = null) {
        return "{\"percent\":" + percent.ToString(CultureInfo.InvariantCulture)
            + ",\"unlocked_at_utc\":" + (unlocked == null ? "null" : Quote(unlocked))
            + ",\"last_observed_at_utc\":" + (lastObserved == null ? "null" : Quote(lastObserved))
            + ",\"revision\":" + revision.ToString(CultureInfo.InvariantCulture) + "}";
    }

    static string StoreText(string profileId,string updated,Dictionary<int,string> entries,bool seeded = true,string quietStart = null) {
        var parts = new List<string>();
        var ids = new List<int>(entries.Keys);
        ids.Sort();
        foreach (int id in ids) parts.Add(Quote(id.ToString(CultureInfo.InvariantCulture)) + ":" + entries[id]);
        return "{\"schema\":1,\"title_id\":" + Quote(Title) + ",\"profile_id\":" + Quote(profileId)
            + ",\"updated_at_utc\":" + (updated == null ? "null" : Quote(updated))
            + ",\"seeded_quiet_import\":" + (seeded ? "true" : "false")
            + ",\"quiet_window_started_at_utc\":" + (quietStart == null ? "null" : Quote(quietStart))
            + ",\"entries\":{" + String.Join(",",parts.ToArray()) + "}}";
    }

    static void WriteStore(string path,string profileId,string updated,Dictionary<int,string> entries,bool seeded = true) {
        WriteText(path,StoreText(profileId,updated,entries,seeded));
    }

    static AchievementSnapshot Snap(string profileId = "default",string updated = "2026-12-28T12:00:00Z") {
        return new AchievementSnapshot {
            TitleId = Title,
            ProfileId = profileId,
            UpdatedAtUtc = updated,
            Status = AchievementStoreStatus.Ok,
            Health = AchievementStoreHealth.Healthy
        };
    }

    static string PendingJson(string session,long sequence,int achievement,int percent,string observed) {
        string seq = sequence.ToString(CultureInfo.InvariantCulture);
        return "{\"schema\":1,\"event_id\":" + Quote(session + "-" + seq) + ",\"session_id\":" + Quote(session)
            + ",\"title_id\":" + Quote(Title) + ",\"achievement_id\":" + achievement.ToString(CultureInfo.InvariantCulture)
            + ",\"percent\":" + percent.ToString(CultureInfo.InvariantCulture)
            + ",\"observed_at_utc\":" + Quote(observed) + ",\"sequence\":" + seq
            + ",\"source\":" + Quote(AchievementsModel.SourceEngineLocal) + "}";
    }

    static string WritePending(string bridge,string name,string json) {
        string pending = Path.Combine(bridge,"pending");
        Directory.CreateDirectory(pending);
        string path = Path.Combine(pending,name);
        WriteText(path,json);
        return path;
    }

    static void NeedNoTemp(string folder,string what) {
        if (!Directory.Exists(folder)) return;
        string[] left = Directory.GetFiles(folder,".indica-*");
        Need(left.Length == 0,what + ": no temp files remain (" + left.Length + ")");
    }

    static void WaitFor(Func<bool> condition,int timeoutMs,string what) {
        var clock = Stopwatch.StartNew();
        while (clock.ElapsedMilliseconds < timeoutMs) {
            bool ok = false;
            try { ok = condition(); }
            catch (Exception) { ok = false; }
            if (ok) return;
            Thread.Sleep(20);
        }
        bool final = false;
        try { final = condition(); }
        catch (Exception) { final = false; }
        Need(final,what + " (waited " + timeoutMs + " ms)");
    }

    static bool TryJunction(string link,string target) {
        try {
            var start = new ProcessStartInfo("cmd.exe","/c mklink /J \"" + link + "\" \"" + target + "\"") {
                UseShellExecute = false,CreateNoWindow = true,RedirectStandardOutput = true,RedirectStandardError = true
            };
            using (var child = Process.Start(start)) {
                if (child == null) return false;
                child.WaitForExit(5000);
                return child.ExitCode == 0 && Directory.Exists(link);
            }
        } catch (Exception) {
            return false;
        }
    }

    static void NeedEntry(Dictionary<string,object> doc,int id,int percent,string unlocked) {
        Dictionary<string,object> entries = (Dictionary<string,object>)doc["entries"];
        string key = id.ToString(CultureInfo.InvariantCulture);
        Need(entries.ContainsKey(key),"entry " + key + " exists");
        Dictionary<string,object> entry = (Dictionary<string,object>)entries[key];
        Need(IntOf(entry["percent"]) == percent,"entry " + key + " percent is " + percent);
        if (unlocked == null) {
            Need(entry["unlocked_at_utc"] == null,"entry " + key + " has no unlock date");
        } else {
            Need(String.Equals(entry["unlocked_at_utc"] as string,unlocked,StringComparison.Ordinal),"entry " + key + " unlock date is " + unlocked);
        }
    }

    static void NeedNoEntry(Dictionary<string,object> doc,int id) {
        Dictionary<string,object> entries = (Dictionary<string,object>)doc["entries"];
        Need(!entries.ContainsKey(id.ToString(CultureInfo.InvariantCulture)),"entry " + id + " is absent");
    }

    static void NeedProfile(Dictionary<string,object> doc,string profileId,string profileName) {
        Need(String.Equals(doc["profile_id"] as string,profileId,StringComparison.Ordinal),"profile_id is " + profileId);
        Need(String.Equals(doc["profile_name"] as string,profileName,StringComparison.Ordinal),"profile_name is " + profileName);
    }

    static Dictionary<string,object> NeedValidView(string path,string expectedProfileId,string expectedProfileName,bool expectedWarning,
            int expectedCompleted,bool expectedUnlocked,string expectedCompletionDate) {
        Need(File.Exists(path),"view file exists: " + path);
        return NeedValidViewBytes(ReadBytes(path),expectedProfileId,expectedProfileName,expectedWarning,expectedCompleted,expectedUnlocked,expectedCompletionDate);
    }

    static Dictionary<string,object> NeedValidViewBytes(byte[] bytes,string expectedProfileId,string expectedProfileName,bool expectedWarning,
            int expectedCompleted,bool expectedUnlocked,string expectedCompletionDate) {
        Need(bytes != null && bytes.Length > 0,"view bytes exist");
        Need(bytes.Length <= AchievementsView.MaxBytes,"view is <= 524288 bytes (" + bytes.Length + ")");
        Need(!(bytes.Length >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF),"view has no UTF-8 BOM");
        string text;
        try { text = new UTF8Encoding(false,true).GetString(bytes); }
        catch (Exception) { Need(false,"view is strict UTF-8"); return null; }
        Need(text.Length > 0 && text[0] == '{',"view is a JSON object");
        Need(StrictJson.IsObject(text),"view is strict JSON");
        Dictionary<string,object> doc = Files.Json.Deserialize<Dictionary<string,object>>(text);
        Need(doc != null,"view parses as an object");
        string[] topKeys = { "schema","title_id","profile_id","profile_name","updated_at_utc","warning","catalog","entries","completion" };
        Need(doc.Count == topKeys.Length,"view has exactly the schema v1 fields");
        int orderCursor = 0;
        foreach (string key in topKeys) {
            Need(doc.ContainsKey(key),"view has field " + key);
            string token = "\"" + key + "\":";
            int at = text.IndexOf(token,orderCursor,StringComparison.Ordinal);
            Need(at >= 0,"view top-level field order includes " + key);
            orderCursor = at + token.Length;
        }
        Need(doc["schema"] is int && IntOf(doc["schema"]) == 1,"schema is integer 1");
        Need(String.Equals(doc["title_id"] as string,Title,StringComparison.Ordinal),"title_id is 7952987A");
        string profileId = doc["profile_id"] as string;
        Need(profileId != null && profileId.Length >= 1 && profileId.Length <= 64 && NoControl(profileId),"profile_id is non-empty <=64 without controls");
        string profileName = doc["profile_name"] as string;
        Need(profileName != null && profileName.Length <= 64 && NoControl(profileName),"profile_name is <=64 without controls");
        Need(String.Equals(profileName,profileName.Trim(),StringComparison.Ordinal),"profile_name is trimmed");
        if (expectedProfileId != null) NeedProfile(doc,expectedProfileId,expectedProfileName);
        if (doc["updated_at_utc"] != null) {
            string updated = doc["updated_at_utc"] as string;
            Need(updated != null && Utc(updated),"updated_at_utc is valid UTC or null");
        }
        object warningValue = doc["warning"];
        Need(warningValue is bool,"warning is boolean");
        bool warning = (bool)warningValue;
        if (expectedWarning != (warning)) Need(false,"warning is " + expectedWarning + " (was " + warning + ")");

        IList catalog = doc["catalog"] as IList;
        Need(catalog != null && catalog.Count == 54,"catalog has exactly 54 definitions");
        string catalogPrefix = "\"catalog\":[{\"id\":1,\"name\":";
        Need(text.IndexOf(catalogPrefix,StringComparison.Ordinal) >= 0,"catalog starts with id 1 and stable field order");
        int priorId = 0;
        for (int i = 0; i < catalog.Count; i++) {
            Dictionary<string,object> def = catalog[i] as Dictionary<string,object>;
            Need(def != null,"catalog item is an object");
            Need(def.Count == 5 && def.ContainsKey("id") && def.ContainsKey("name") && def.ContainsKey("description")
                && def.ContainsKey("target") && def.ContainsKey("hidden"),"catalog item has exactly 5 fields");
            int id = IntOf(def["id"]);
            Need(id == i + 1 && id > priorId && id >= 1 && id <= 54,"catalog ids are sorted unique 1..54");
            priorId = id;
            string name = def["name"] as string;
            Need(name != null && name.Length >= 1 && name.Length <= 128 && name.Trim().Length > 0 && NoControl(name),"catalog name bounds/trim/no controls");
            string description = def["description"] as string;
            Need(description != null && description.Length >= 1 && description.Length <= 256 && description.Trim().Length > 0 && NoControl(description),
                "catalog description bounds/trim/no controls");
            Need(IntOf(def["target"]) == 100,"catalog target is 100");
            Need(def["hidden"] is bool,"catalog hidden is boolean");
        }

        Dictionary<string,object> entries = doc["entries"] as Dictionary<string,object>;
        Need(entries != null,"entries is an object");
        var present = new List<int>();
        foreach (KeyValuePair<string,object> pair in entries) {
            int id;
            Need(Int32.TryParse(pair.Key,NumberStyles.None,CultureInfo.InvariantCulture,out id)
                && pair.Key == id.ToString(CultureInfo.InvariantCulture) && id >= 1 && id <= 54,"entry key is canonical catalog id");
            Need(!present.Contains(id),"entry key is unique");
            present.Add(id);
            Dictionary<string,object> entry = pair.Value as Dictionary<string,object>;
            Need(entry != null && entry.Count == 2 && entry.ContainsKey("percent") && entry.ContainsKey("unlocked_at_utc"),
                "entry has exactly percent and unlocked_at_utc");
            Need(entry["percent"] is int,"entry percent is integer");
            int percent = IntOf(entry["percent"]);
            Need(percent >= 0 && percent <= 100,"entry percent is 0..100");
            if (entry["unlocked_at_utc"] != null) {
                string date = entry["unlocked_at_utc"] as string;
                Need(date != null && Utc(date),"entry unlocked_at_utc is valid UTC or null");
            }
        }
        present.Sort();
        int entryCursor = text.IndexOf("\"entries\":{",StringComparison.Ordinal);
        Need(entryCursor >= 0,"entries object exists");
        entryCursor += 11;
        int completedFromEntries = 0;
        foreach (int id in present) {
            string token = "\"" + id.ToString(CultureInfo.InvariantCulture) + "\":{\"percent\":";
            int at = text.IndexOf(token,entryCursor,StringComparison.Ordinal);
            Need(at >= 0,"entries are sorted by id with stable field order (" + id + ")");
            entryCursor = at + token.Length;
            Dictionary<string,object> entry = (Dictionary<string,object>)entries[id.ToString(CultureInfo.InvariantCulture)];
            if (IntOf(entry["percent"]) == 100) completedFromEntries++;
        }

        Dictionary<string,object> completion = doc["completion"] as Dictionary<string,object>;
        Need(completion != null,"completion is an object");
        string[] completionKeys = { "id","name","description","target","derived","counted_in_base","unlocked","completed_base_count","total_base_count","unlocked_at_utc" };
        Need(completion.Count == completionKeys.Length,"completion has exactly 10 fields");
        int completionCursor = text.IndexOf("\"completion\":{",StringComparison.Ordinal);
        Need(completionCursor >= 0,"completion object exists");
        completionCursor += 14;
        foreach (string key in completionKeys) {
            Need(completion.ContainsKey(key),"completion has field " + key);
            string token = "\"" + key + "\":";
            int at = text.IndexOf(token,completionCursor,StringComparison.Ordinal);
            Need(at >= 0,"completion field order includes " + key);
            completionCursor = at + token.Length;
        }
        Need(IntOf(completion["id"]) == 1000,"completion id is 1000");
        string cname = completion["name"] as string;
        Need(cname != null && cname.Length >= 1 && cname.Length <= 128 && cname.Trim().Length > 0 && NoControl(cname),"completion name bounds");
        string cdesc = completion["description"] as string;
        Need(cdesc != null && cdesc.Length >= 1 && cdesc.Length <= 256 && cdesc.Trim().Length > 0 && NoControl(cdesc),"completion description bounds");
        Need(IntOf(completion["target"]) == 54,"completion target is 54");
        Need(completion["derived"] is bool && (bool)completion["derived"],"completion derived is true");
        Need(completion["counted_in_base"] is bool && !(bool)completion["counted_in_base"],"completion counted_in_base is false");
        Need(completion["unlocked"] is bool,"completion unlocked is boolean");
        bool unlocked = (bool)completion["unlocked"];
        int completed = IntOf(completion["completed_base_count"]);
        Need(completed >= 0 && completed <= 54,"completion completed_base_count is 0..54");
        Need(IntOf(completion["total_base_count"]) == 54,"completion total_base_count is 54");
        Need(completed == completedFromEntries,"completion completed_base_count equals entries at 100%");
        Need(unlocked == (completed == 54),"completion unlocked equals (completed == 54)");
        object completionDateValue = completion["unlocked_at_utc"];
        if (!unlocked) {
            Need(completionDateValue == null,"locked completion has null date");
        } else if (completionDateValue != null) {
            string cdate = completionDateValue as string;
            Need(cdate != null && Utc(cdate),"unlocked completion date is null or valid UTC");
        }
        if (expectedCompleted >= 0) {
            Need(completed == expectedCompleted,"completion completed_base_count is " + expectedCompleted);
            Need(unlocked == expectedUnlocked,"completion unlocked is " + expectedUnlocked);
            if (expectedCompletionDate == null) {
                Need(completionDateValue == null,"completion unlocked_at_utc is null");
            } else {
                Need(String.Equals(completionDateValue as string,expectedCompletionDate,StringComparison.Ordinal),
                    "completion unlocked_at_utc is " + expectedCompletionDate);
            }
        }
        return doc;
    }

    internal static void Run(string root) {
        string parent = Path.Combine(root,"achievements-view");
        Directory.CreateDirectory(parent);
        string savedStorage = Environment.GetEnvironmentVariable("COROQ_LAUNCHER_STORAGE");
        string savedGate = Environment.GetEnvironmentVariable(AchievementsUiHost.GateVariable);
        string savedHeadless = Environment.GetEnvironmentVariable("COROQ_TEST_HEADLESS");
        Func<IAchievementsUiCatalog> savedCatalog = AchievementsUiHost.CatalogProvider;
        Func<IAchievementsUiSnapshot> savedSnapshot = AchievementsUiHost.SnapshotProvider;
        Action<string> savedStep = AchievementsView.Step;
        Func<ProcessStartInfo,int> savedProbe = HeadlessPlay.EngineProbe;
        Action<JournalSession> savedJournalProbe = HeadlessPlay.JournalProbe;
        Action<string,GraphicsSettings,DateTime> savedPresenceStarted = HeadlessPlay.PresenceStarted;
        Action savedPresenceEnded = HeadlessPlay.PresenceEnded;
        AchievementsView.Step = null;
        try {
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE","1");
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS","1");
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            UtcChecks();
            MissingAndHealthy(parent);
            CorruptAndRefused(parent);
            ProfilesAndNames(parent);
            EntriesAndCompletion(parent);
            MalformedSnapshotAndCatalog(parent);
            AtomicAndDuplicates(parent);
            OptOutRemoval(parent);
            GateSyncAndInstall(parent);
            PumpAndWatcher(parent);
            QuietSyncPreserved(parent);
            LaunchAndDirectPlay(parent);
            Console.WriteLine("achievementsView: deterministic schema-v1 view (54 catalog targets 100, canonical entries, derived 1000 completion 53/54 vs 54/54 incl unknown dates, strict UTC); profile A/B/default isolation and name cleaning; missing/corrupt/recovered/unsupported/refused stores read-only without store mutation; malformed/unknown ids skipped with warning; atomic temp+flush+publish with seam failures/cache+existing-byte no-duplicate writes and mtime preserved; opt-out exact view.json removal preserving store/pending/acks; Install/Sync/ConfigureLaunch/Pump/watcher triggers; quiet sync and launch env/direct --play view-before-engine preserved: PASS");
        } finally {
            AchievementsIntegration.StopWatch();
            AchievementsView.Step = savedStep;
            HeadlessPlay.EngineProbe = savedProbe;
            HeadlessPlay.JournalProbe = savedJournalProbe;
            HeadlessPlay.PresenceStarted = savedPresenceStarted;
            HeadlessPlay.PresenceEnded = savedPresenceEnded;
            AchievementsUiHost.CatalogProvider = savedCatalog;
            AchievementsUiHost.SnapshotProvider = savedSnapshot;
            Environment.SetEnvironmentVariable("COROQ_LAUNCHER_STORAGE",savedStorage);
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,savedGate);
            Environment.SetEnvironmentVariable("COROQ_TEST_HEADLESS",savedHeadless);
        }
    }

    static void UtcChecks() {
        string[] valid = {
            "2026-12-28T12:00:00Z",
            "2026-12-28T12:00:00.5Z",
            "2026-12-28T12:00:00.1234567Z",
            "2024-02-29T23:59:59Z",
            "2000-02-29T00:00:00.0000001Z",
            "0001-01-01T00:00:00Z",
            "9999-12-31T23:59:59.9999999Z"
        };
        foreach (string text in valid) Need(AchievementsView.IsValidUtc(text) && Utc(text),"valid UTC accepted: " + text);
        string[] invalid = {
            null,
            "",
            "not-a-date",
            "2026-12-28T12:00:00",
            "2026-12-28T12:00:00z",
            "2026-12-28t12:00:00Z",
            "2026-12-28 12:00:00Z",
            "2026-12-28T12:00:00+00:00",
            "2026-12-28T12:00:00ZZ",
            " 2026-12-28T12:00:00Z",
            "2026-12-28T12:00:00Z ",
            "2026-12-28T12:00:00Z\n",
            "2026-12-28T12:00:00.Z",
            "2026-12-28T12:00:00.12345678Z",
            "2026-12-28T12:00:00,5Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-12-00T00:00:00Z",
            "2026-12-32T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2025-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-12-28T24:00:00Z",
            "2026-12-28T12:60:00Z",
            "2026-12-28T12:00:60Z",
            "2026-12-28T12:00:00." + new string('1',8) + "Z",
            "2026-12-28T12:00:00.1\u0662Z",
            "12/28/2026 12:00:00Z",
            "2026-12-28T12:00:00.5"
        };
        foreach (string text in invalid) Need(!AchievementsView.IsValidUtc(text) && !Utc(text),"invalid UTC rejected: " + (text ?? "<null>"));

        var snapshot = Snap();
        snapshot.UpdatedAtUtc = "2026-13-40T25:61:61Z";
        snapshot.Entries[1] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28 12:00:00Z",Revision = 1 };
        bool warning;
        string error;
        byte[] bytes = AchievementsView.BuildBytes(snapshot,AchievementsCatalogProvider.Create(),"default","",out warning,out error);
        Need(bytes != null && warning && error == null,"invalid snapshot timestamps are omitted and warn");
        Dictionary<string,object> doc = NeedValidViewBytes(bytes,"default","",true,1,false,null);
        Need(doc["updated_at_utc"] == null,"invalid updated_at_utc is exported as null");
        NeedEntry(doc,1,100,null);

        snapshot = Snap();
        snapshot.UpdatedAtUtc = "2024-02-29T23:59:59.1234567Z";
        snapshot.Entries[1] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2024-02-29T23:59:59.1234567Z",Revision = 1 };
        bytes = AchievementsView.BuildBytes(snapshot,AchievementsCatalogProvider.Create(),"default","",out warning,out error);
        Need(bytes != null && !warning,"valid strict UTC snapshot timestamps export without warning");
        doc = NeedValidViewBytes(bytes,"default","",false,1,false,null);
        NeedEntry(doc,1,100,"2024-02-29T23:59:59.1234567Z");
        Need(String.Equals(doc["updated_at_utc"] as string,"2024-02-29T23:59:59.1234567Z",StringComparison.Ordinal),"valid fractional updated_at_utc preserved");
    }

    static void MissingAndHealthy(string parent) {
        using (var fx = Fixture(parent,"missing")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string view = ViewPath(fx.Home,fx.Prefs);
            Need(String.Equals(view,Path.Combine(fx.Data,"achievements-bridge","view.json"),StringComparison.OrdinalIgnoreCase),"default view path is <ActiveData>\\achievements-bridge\\view.json");
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && !result.Unchanged && !result.Warning && result.Error == null,"missing store exports a written clean empty view");
            Dictionary<string,object> doc = NeedValidView(view,"default","",false,0,false,null);
            Need(doc["updated_at_utc"] == null,"missing store updated_at_utc is null");
            Need(doc["warning"] is bool && !(bool)doc["warning"],"missing store warning is false");
            Need(((Dictionary<string,object>)doc["entries"]).Count == 0,"missing store exports empty entries, never fake progress");
            IList catalog = (IList)doc["catalog"];
            Dictionary<string,object> first = (Dictionary<string,object>)catalog[0];
            Dictionary<string,object> gold = (Dictionary<string,object>)catalog[12];
            Dictionary<string,object> last = (Dictionary<string,object>)catalog[53];
            Need(String.Equals(first["name"] as string,"Keys Arrival",StringComparison.Ordinal)
                && String.Equals(first["description"] as string,"Complete the opening story sequence in Leonida.",StringComparison.Ordinal)
                && (bool)first["hidden"] && IntOf(first["target"]) == 100,"catalog first row matches audited text with target 100");
            Need(String.Equals(gold["name"] as string,"State Champion",StringComparison.Ordinal) && !(bool)gold["hidden"],"catalog row 13 hidden flag");
            Need(String.Equals(last["name"] as string,"Scooter Duo",StringComparison.Ordinal) && !(bool)last["hidden"],"catalog row 54 matches audited text");
            AchievementCatalog provider = AchievementsCatalogProvider.Create();
            Need(provider.Achievements[0].Target == 1 && provider.Achievements[53].Target == 10,"provider catalog keeps audited source targets");
            Need(!Directory.Exists(Path.Combine(fx.Home,"achievements")) && !File.Exists(StorePathOf(fx.Home,fx.Prefs)),"missing store load/export creates no store folder or file");
            string text = ReadText(view);
            Need(!text.Contains("revision") && !text.Contains("last_observed_at_utc") && !text.Contains("seeded_quiet_import")
                && !text.Contains("quiet_window_started_at_utc") && !text.Contains("session_id") && !text.Contains("acks") && !text.Contains("pending"),
                "view contains no store internals, acks, events or session ids");
            Need(!text.Contains(fx.Root) && !text.Contains(fx.Home) && !text.Contains(fx.Data),"view contains no filesystem paths");

            DateTime old = new DateTime(2020,1,2,3,4,5,DateTimeKind.Utc);
            File.SetLastWriteTimeUtc(view,old);
            byte[] before = ReadBytes(view);
            AchievementsViewResult again = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(again.Unchanged && !again.Written && again.Error == null,"repeated export with identical bytes does not rewrite");
            Need(File.GetLastWriteTimeUtc(view) == old && ReadBytes(view).SequenceEqual(before),"repeated export leaves mtime and bytes untouched");
            NeedNoTemp(Path.GetDirectoryName(view),"repeated export");
        }

        using (var fx = Fixture(parent,"healthy")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            var entries = new Dictionary<int,string>();
            entries[1] = EntryValue(25,null,3,"2026-12-28T11:00:00Z");
            entries[2] = EntryValue(100,"2026-12-28T12:00:00.5Z",2,"2026-12-28T12:00:00.5Z");
            entries[54] = EntryValue(100,null,5,"2026-12-28T12:01:00Z");
            string store = StorePathOf(fx.Home,fx.Prefs);
            WriteStore(store,"default","2026-12-28T12:02:00Z",entries,true);
            byte[] storeBytes = ReadBytes(store);
            DateTime storeMtime = File.GetLastWriteTimeUtc(store);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && !result.Warning && result.Error == null,"healthy store exports clean view");
            string view = ViewPath(fx.Home,fx.Prefs);
            Dictionary<string,object> doc = NeedValidView(view,"default","",false,2,false,null);
            Need(String.Equals(doc["updated_at_utc"] as string,"2026-12-28T12:02:00Z",StringComparison.Ordinal),"snapshot updated_at_utc exported");
            Need(((Dictionary<string,object>)doc["entries"]).Count == 3,"only stored entries are exported");
            NeedEntry(doc,1,25,null);
            NeedEntry(doc,2,100,"2026-12-28T12:00:00.5Z");
            NeedEntry(doc,54,100,null);
            Need(ReadBytes(store).SequenceEqual(storeBytes) && File.GetLastWriteTimeUtc(store) == storeMtime,"export leaves store bytes and mtime untouched");
            string folder = Path.GetDirectoryName(store);
            Need(Directory.GetFiles(folder).Length == 1,"export creates no corrupt/previous/temp store files");
        }
    }

    static void CorruptAndRefused(string parent) {
        using (var fx = Fixture(parent,"corrupt")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string store = StorePathOf(fx.Home,fx.Prefs);
            string folder = Path.GetDirectoryName(store);
            string[] malformed = {
                "not json at all",
                "{\"schema\":1,\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"0000000000000000\",\"profile_id\":\"default\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"other\",\"entries\":{}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"55\":{\"percent\":50,\"revision\":1}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":101,\"revision\":1}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":50,\"revision\":1,\"unlocked_at_utc\":\"2026-12-28T12:00:00Z\"}}}",
                "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":100,\"revision\":1,\"unlocked_at_utc\":\"bad-date\"}}}"
            };
            int index = 0;
            foreach (string bad in malformed) {
                WriteText(store,bad);
                byte[] bytes = ReadBytes(store);
                DateTime mtime = File.GetLastWriteTimeUtc(store);
                AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
                Need(result.Written || result.Unchanged,"corrupt store case " + index + " still exports a valid view");
                Need(result.Warning && result.Error == null,"corrupt store case " + index + " sets warning");
                Dictionary<string,object> doc = NeedValidView(ViewPath(fx.Home,fx.Prefs),"default","",true,0,false,null);
                Need(((Dictionary<string,object>)doc["entries"]).Count == 0,"corrupt store case " + index + " exports no entries");
                Need(doc["updated_at_utc"] == null,"corrupt store case " + index + " has null updated_at_utc");
                Need(ReadBytes(store).SequenceEqual(bytes) && File.GetLastWriteTimeUtc(store) == mtime,"corrupt store case " + index + " leaves primary bytes/mtime untouched");
                string[] files = Directory.GetFiles(folder);
                Need(files.Length == 1 && String.Equals(Path.GetFileName(files[0]),"achievements.json",StringComparison.OrdinalIgnoreCase),
                    "corrupt store case " + index + " creates no corrupt-copy sibling");
                index++;
            }
            // Non-UTF-8 primary bytes are also read-only refused.
            byte[] nonUtf8 = new byte[] { 0x7B,0xFF,0xFE,0x7D };
            WriteBytes(store,nonUtf8);
            AchievementsViewResult badUtf = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(badUtf.Warning && ReadBytes(store).SequenceEqual(nonUtf8) && Directory.GetFiles(folder).Length == 1,"non-UTF-8 primary stays untouched without corrupt copy");
        }

        using (var fx = Fixture(parent,"recovered")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string store = StorePathOf(fx.Home,fx.Prefs);
            string folder = Path.GetDirectoryName(store);
            string previous = Path.Combine(folder,"achievements.previous.json");
            var prevEntries = new Dictionary<int,string>();
            prevEntries[1] = EntryValue(50,null,2,"2026-12-27T10:00:00Z");
            WriteStore(previous,"default","2026-12-27T10:00:00Z",prevEntries,true);
            byte[] previousBytes = ReadBytes(previous);
            string corrupt = "{\"schema\":1,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{ BROKEN";
            WriteText(store,corrupt);
            byte[] corruptBytes = ReadBytes(store);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && !result.Warning && result.Error == null,"corrupt primary with valid previous exports recovered snapshot without warning");
            Dictionary<string,object> doc = NeedValidView(ViewPath(fx.Home,fx.Prefs),"default","",false,0,false,null);
            Need(String.Equals(doc["updated_at_utc"] as string,"2026-12-27T10:00:00Z",StringComparison.Ordinal),"recovered snapshot keeps previous updated_at_utc");
            NeedEntry(doc,1,50,null);
            Need(ReadBytes(store).SequenceEqual(corruptBytes) && ReadBytes(previous).SequenceEqual(previousBytes),"recovery read leaves primary and previous bytes untouched");
            Need(Directory.GetFiles(folder).Length == 2,"recovery read creates no corrupt-copy or temp sibling");
        }

        using (var fx = Fixture(parent,"unsupported")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string store = StorePathOf(fx.Home,fx.Prefs);
            string folder = Path.GetDirectoryName(store);
            string previous = Path.Combine(folder,"achievements.previous.json");
            var prevEntries = new Dictionary<int,string>();
            prevEntries[1] = EntryValue(100,"2026-12-27T10:00:00Z");
            WriteStore(previous,"default","2026-12-27T10:00:00Z",prevEntries,true);
            string future = "{\"schema\":2,\"title_id\":\"7952987A\",\"profile_id\":\"default\",\"entries\":{\"1\":{\"percent\":100,\"revision\":1}}}";
            WriteText(store,future);
            byte[] previousBytes = ReadBytes(previous);
            byte[] futureBytes = ReadBytes(store);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && result.Warning && result.Error == null,"unsupported schema exports warning view");
            Dictionary<string,object> doc = NeedValidView(ViewPath(fx.Home,fx.Prefs),"default","",true,0,false,null);
            Need(((Dictionary<string,object>)doc["entries"]).Count == 0,"unsupported schema exports no previous entries");
            Need(doc["updated_at_utc"] == null,"unsupported schema has null updated_at_utc");
            Need(ReadBytes(store).SequenceEqual(futureBytes) && ReadBytes(previous).SequenceEqual(previousBytes),"unsupported primary/previous untouched; newer schema never overwritten");
            Need(Directory.GetFiles(folder).Length == 2,"unsupported schema creates no corrupt-copy sibling");
        }

        using (var fx = Fixture(parent,"refused-folder-file")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string folder = Path.Combine(fx.Home,"achievements");
            WriteText(folder,"this path is a file, not a folder");
            byte[] before = ReadBytes(folder);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && result.Warning && result.Error == null,"refused store folder exports warning view");
            Dictionary<string,object> doc = NeedValidView(ViewPath(fx.Home,fx.Prefs),"default","",true,0,false,null);
            Need(((Dictionary<string,object>)doc["entries"]).Count == 0,"refused store folder exports empty entries");
            Need(ReadBytes(folder).SequenceEqual(before),"refused store folder file untouched");
        }

        using (var fx = Fixture(parent,"unsafe-paths")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            var relative = new Preferences { data = "relative-data",cache = Path.Combine(fx.Root,"cache2") };
            AchievementsViewResult rel = AchievementsView.Update(fx.Home,relative);
            Need(!rel.Written && rel.Error != null,"relative data path is refused without throwing");
            AchievementsViewResult nullPrefs = AchievementsView.Update(fx.Home,null);
            Need(!nullPrefs.Written && nullPrefs.Skipped,"null prefs is skipped without throwing");
            var unsafeActive = new Preferences { data = fx.Data,cache = fx.Cache };
            unsafeActive.profiles = new List<PlayerProfile> {
                new PlayerProfile { id = "aaaaaaaaaaaa",name = "Unsafe",kind = PlayerProfiles.Player,folder = "",created = 1 }
            };
            unsafeActive.profile = "aaaaaaaaaaaa";
            AchievementsViewResult active = AchievementsView.Update(fx.Home,unsafeActive);
            Need(!active.Written && active.Error != null,"active profile with missing folder is refused without throwing");

            // Bridge folder path is a file: refuse to write, keep the file.
            string bridge = BridgeDir(fx.Home,fx.Prefs);
            WriteText(bridge,"bridge path is a file");
            byte[] bridgeBytes = ReadBytes(bridge);
            AchievementsViewResult fileBlocked = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(!fileBlocked.Written && fileBlocked.Error != null,"bridge folder path file is refused without throwing");
            Need(File.Exists(bridge) && ReadBytes(bridge).SequenceEqual(bridgeBytes) && !File.Exists(ViewPath(fx.Home,fx.Prefs)),"blocked bridge file untouched and no view written");
            File.Delete(bridge);

            // view.json path is a directory: refuse to write/delete, keep directory.
            string view = ViewPath(fx.Home,fx.Prefs);
            Directory.CreateDirectory(view);
            AchievementsViewResult dirBlocked = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(!dirBlocked.Written && dirBlocked.Error != null && Directory.Exists(view),"view path directory is refused without throwing");
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
            fx.Prefs.achievementsOff = true;
            AchievementsViewResult dirRemove = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(!dirRemove.Removed && dirRemove.Error != null && Directory.Exists(view),"opt-out removal never deletes a directory at view.json path");
            fx.Prefs.achievementsOff = false;
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            Directory.Delete(view);
        }

        using (var fx = Fixture(parent,"reparse-bridge")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string target = Path.Combine(fx.Root,"junction-target");
            Directory.CreateDirectory(target);
            string bridge = BridgeDir(fx.Home,fx.Prefs);
            if (TryJunction(bridge,target)) {
                try {
                    AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
                    Need(!result.Written && result.Error != null,"reparse bridge folder is refused without throwing");
                    Need(!File.Exists(Path.Combine(target,"view.json")),"reparse bridge target receives no view file");
                    Need(Directory.Exists(bridge) && (File.GetAttributes(bridge) & FileAttributes.ReparsePoint) != 0,"reparse bridge link remains untouched");
                    Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
                    fx.Prefs.achievementsOff = true;
                    AchievementsViewResult disabled = AchievementsView.Update(fx.Home,fx.Prefs);
                    Need(!disabled.Written && !disabled.Removed,"disabled update never writes through a reparse bridge folder");
                    Need(!File.Exists(Path.Combine(target,"view.json")),"disabled update creates nothing in reparse target");
                } finally {
                    fx.Prefs.achievementsOff = false;
                    Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                    try { Directory.Delete(bridge); } catch (Exception) {}
                }
            }
        }
    }

    static void ProfilesAndNames(string parent) {
        using (var fx = Fixture(parent,"profiles")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Alice",PlayerProfiles.Player,null,null,At(0));
            var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Bob",PlayerProfiles.Player,null,null,At(0));
            Need(one != null && two != null && one.id != two.id,"two synthetic profiles created");

            fx.Prefs.profile = one.id;
            string storeOne = StorePathOf(fx.Home,fx.Prefs);
            string viewOne = ViewPath(fx.Home,fx.Prefs);
            Need(String.Equals(storeOne,Path.Combine(one.folder,"achievements","achievements.json"),StringComparison.OrdinalIgnoreCase),"profile A store path under profile folder");
            Need(String.Equals(viewOne,Path.Combine(PlayerProfiles.DataIn(one),"achievements-bridge","view.json"),StringComparison.OrdinalIgnoreCase),"profile A view path under profile data");
            var mapOne = new Dictionary<int,string>();
            mapOne[1] = EntryValue(25);
            WriteStore(storeOne,one.id,"2026-12-28T10:00:00Z",mapOne,true);
            AchievementsViewResult r1 = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(r1.Written && !r1.Warning,"profile A view written cleanly (written=" + r1.Written + ", unchanged=" + r1.Unchanged
                + ", warning=" + r1.Warning + ", error=" + (r1.Error ?? "<null>") + ", path=" + (r1.Path ?? "<null>") + ")");
            Dictionary<string,object> docOne = NeedValidView(viewOne,one.id,"Alice",false,0,false,null);
            NeedEntry(docOne,1,25,null);
            byte[] bytesOne = ReadBytes(viewOne);
            DateTime mtimeOne = File.GetLastWriteTimeUtc(viewOne);
            string viewB = Path.Combine(PlayerProfiles.DataIn(two),"achievements-bridge","view.json");
            string viewDefault = Path.Combine(fx.Data,"achievements-bridge","view.json");
            Need(!File.Exists(viewB) && !File.Exists(viewDefault),"profile A export creates no B or default view");

            fx.Prefs.profile = two.id;
            string storeTwo = StorePathOf(fx.Home,fx.Prefs);
            string viewTwo = ViewPath(fx.Home,fx.Prefs);
            Need(String.Equals(viewTwo,viewB,StringComparison.OrdinalIgnoreCase),"profile B view path under profile B data");
            var mapTwo = new Dictionary<int,string>();
            mapTwo[2] = EntryValue(100,"2026-12-28T13:00:00Z");
            WriteStore(storeTwo,two.id,"2026-12-28T13:01:00Z",mapTwo,true);
            AchievementsViewResult r2 = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(r2.Written && !r2.Warning,"profile B view written cleanly");
            Dictionary<string,object> docTwo = NeedValidView(viewTwo,two.id,"Bob",false,1,false,null);
            NeedEntry(docTwo,2,100,"2026-12-28T13:00:00Z");
            NeedNoEntry(docTwo,1);
            string textTwo = ReadText(viewTwo);
            Need(!textTwo.Contains(one.id) && !textTwo.Contains("Alice"),"profile B view contains no profile A identity");
            Need(ReadBytes(viewOne).SequenceEqual(bytesOne) && File.GetLastWriteTimeUtc(viewOne) == mtimeOne,"profile B export leaves profile A view untouched");
            byte[] bytesTwo = ReadBytes(viewTwo);
            DateTime mtimeTwo = File.GetLastWriteTimeUtc(viewTwo);

            fx.Prefs.profile = null;
            string viewDefaultPath = ViewPath(fx.Home,fx.Prefs);
            Need(String.Equals(viewDefaultPath,viewDefault,StringComparison.OrdinalIgnoreCase),"default profile view path uses prefs data");
            AchievementsViewResult rDefaultMissing = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(rDefaultMissing.Written && !rDefaultMissing.Warning,"default missing store exports clean empty view");
            Dictionary<string,object> docDefaultMissing = NeedValidView(viewDefault,"default","",false,0,false,null);
            Need(((Dictionary<string,object>)docDefaultMissing["entries"]).Count == 0,"default missing store never shows profile A/B progress");
            string storeDefault = StorePathOf(fx.Home,fx.Prefs);
            Need(String.Equals(storeDefault,Path.Combine(fx.Home,"achievements","achievements.json"),StringComparison.OrdinalIgnoreCase),"default store path under home");
            var mapDefault = new Dictionary<int,string>();
            mapDefault[3] = EntryValue(50);
            WriteStore(storeDefault,"default","2026-12-28T14:00:00Z",mapDefault,true);
            AchievementsViewResult rDefault = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(rDefault.Written && !rDefault.Warning,"default store view written");
            Dictionary<string,object> docDefault = NeedValidView(viewDefault,"default","",false,0,false,null);
            NeedEntry(docDefault,3,50,null);
            Need(!ReadText(viewDefault).Contains(one.id) && !ReadText(viewDefault).Contains(two.id),"default view contains no custom profile ids");
            Need(ReadBytes(viewOne).SequenceEqual(bytesOne) && File.GetLastWriteTimeUtc(viewOne) == mtimeOne
                && ReadBytes(viewTwo).SequenceEqual(bytesTwo) && File.GetLastWriteTimeUtc(viewTwo) == mtimeTwo,"default export leaves A/B views untouched");

            fx.Prefs.profile = one.id;
            AchievementsViewResult backOne = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(backOne.Unchanged && !backOne.Written && backOne.Error == null,"returning to unchanged profile A hits no-duplicate export");
            Need(ReadBytes(viewOne).SequenceEqual(bytesOne) && File.GetLastWriteTimeUtc(viewOne) == mtimeOne,"profile A view bytes/mtime untouched on switch back");

            // Profile display name cleaning: controls removed, trimmed, <=64 chars.
            one.name = "\u0001  Alice" + new string('x',80) + "  \u007F";
            AchievementsViewResult named = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(named.Written && !named.Warning,"renamed profile kind exports cleaned name");
            string expectedName = ("Alice" + new string('x',80)).Substring(0,64);
            Dictionary<string,object> docNamed = NeedValidView(viewOne,one.id,expectedName,false,0,false,null);
            NeedEntry(docNamed,1,25,null);
            Need(expectedName.Length == 64 && NoControl(expectedName) && expectedName == expectedName.Trim(),"cleaned profile name <=64 trimmed no controls");
            // Surrogate-safe limit: a 63-char prefix plus a non-BMP pair must not leave a lone high surrogate.
            one.name = new string('a',63) + "\U0001F600tail";
            AchievementsViewResult pairNamed = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(pairNamed.Written && !pairNamed.Warning,"non-BMP profile name exports cleanly");
            string expectedPair = new string('a',63);
            Dictionary<string,object> docPair = NeedValidView(viewOne,one.id,expectedPair,false,0,false,null);
            string pairText = ReadText(viewOne);
            Need(pairText.IndexOf("\\ud83d",StringComparison.OrdinalIgnoreCase) < 0 && pairText.IndexOf("\\ude00",StringComparison.OrdinalIgnoreCase) < 0,
                "limited profile name keeps no lone surrogate escape");
            // Lone surrogates from a malformed profile name are dropped, not serialized.
            one.name = "\uD83D" + "Grace" + "\uDE00";
            AchievementsViewResult loneNamed = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(loneNamed.Written && !loneNamed.Warning,"lone-surrogate profile name exports cleanly");
            NeedValidView(viewOne,one.id,"Grace",false,0,false,null);
            one.name = "Alice";
        }
    }

    static void EntriesAndCompletion(string parent) {
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        bool warning;
        string error;

        AchievementSnapshot snap = Snap();
        for (int id = 1; id <= 53; id++) {
            snap.Entries[id] = new AchievementEntry {
                Percent = 100,
                UnlockedAtUtc = new DateTime(2026,12,28,12,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                Revision = 1
            };
        }
        snap.Entries[54] = new AchievementEntry { Percent = 99,UnlockedAtUtc = null,Revision = 2 };
        byte[] bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && !warning && error == null,"53/54 snapshot is valid and unwarned");
        Dictionary<string,object> doc = NeedValidViewBytes(bytes,"default","",false,53,false,null);
        NeedEntry(doc,54,99,null);
        NeedEntry(doc,1,100,"2026-12-28T12:01:00Z");

        snap = Snap();
        for (int id = 1; id <= 54; id++) {
            snap.Entries[id] = new AchievementEntry {
                Percent = 100,
                UnlockedAtUtc = id == 54
                    ? "2026-12-28T13:00:00.5Z"
                    : new DateTime(2026,12,28,12,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                Revision = 1
            };
        }
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && !warning,"54/54 dated snapshot is valid and unwarned");
        doc = NeedValidViewBytes(bytes,"default","",false,54,true,"2026-12-28T13:00:00.5Z");
        NeedEntry(doc,54,100,"2026-12-28T13:00:00.5Z");
        NeedEntry(doc,1,100,"2026-12-28T12:01:00Z");

        // 54/54 with one missing date: unlocked with unknown (null) date, never invented.
        snap = Snap();
        for (int id = 1; id <= 54; id++) {
            snap.Entries[id] = new AchievementEntry {
                Percent = 100,
                UnlockedAtUtc = id == 17 ? null : new DateTime(2026,12,28,12,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                Revision = 1
            };
        }
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && !warning,"54/54 with unknown base date exports without warning");
        doc = NeedValidViewBytes(bytes,"default","",false,54,true,null);
        NeedEntry(doc,17,100,null);

        // 54/54 with one invalid date: unlocked with unknown date and warning.
        snap = Snap();
        for (int id = 1; id <= 54; id++) {
            snap.Entries[id] = new AchievementEntry {
                Percent = 100,
                UnlockedAtUtc = id == 9 ? "not-a-date" : new DateTime(2026,12,28,12,0,0,DateTimeKind.Utc).AddMinutes(id).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture),
                Revision = 1
            };
        }
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"54/54 with invalid base date warns and drops invalid date");
        doc = NeedValidViewBytes(bytes,"default","",true,54,true,null);
        NeedEntry(doc,9,100,null);

        // 54/54 plus unknown id 55/1000: unknown skipped, warning true, completion unlocked from base only.
        snap = Snap();
        for (int id = 1; id <= 54; id++) {
            snap.Entries[id] = new AchievementEntry {
                Percent = 100,
                UnlockedAtUtc = id == 54 ? "2026-12-28T13:00:00Z" : "2026-12-28T12:00:00Z",
                Revision = 1
            };
        }
        snap.Entries[55] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T20:00:00Z",Revision = 1 };
        snap.Entries[1000] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T21:00:00Z",Revision = 1 };
        snap.Entries[999] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T21:00:00Z",Revision = 1 };
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"54/54 plus unknown ids skips unknown ids and warns");
        doc = NeedValidViewBytes(bytes,"default","",true,54,true,"2026-12-28T13:00:00Z");
        NeedNoEntry(doc,55);
        NeedNoEntry(doc,999);
        NeedNoEntry(doc,1000);
        Need(((Dictionary<string,object>)doc["entries"]).Count == 54,"unknown ids are not counted in base entries");

        // 53/54 plus unknown id 55 at 100%: still locked at 53, warning true.
        snap = Snap();
        for (int id = 1; id <= 53; id++) {
            snap.Entries[id] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        }
        snap.Entries[54] = new AchievementEntry { Percent = 50,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[55] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"53/54 plus unknown 100% warns");
        doc = NeedValidViewBytes(bytes,"default","",true,53,false,null);
        NeedNoEntry(doc,55);
        NeedEntry(doc,54,50,null);

        // Store-backed quiet all-54 unknown dates: unlocked with unknown date, read-only.
        using (var fx = Fixture(parent,"all54-unknown")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            var map = new Dictionary<int,string>();
            for (int id = 1; id <= 54; id++) map[id] = EntryValue(100,null,1,"2026-12-28T12:00:00Z");
            string store = StorePathOf(fx.Home,fx.Prefs);
            WriteStore(store,"default","2026-12-28T12:00:00Z",map,false);
            byte[] storeBytes = ReadBytes(store);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(result.Written && !result.Warning && result.Error == null,"store quiet 54/54 exports cleanly");
            Dictionary<string,object> quietDoc = NeedValidView(ViewPath(fx.Home,fx.Prefs),"default","",false,54,true,null);
            Need(((Dictionary<string,object>)quietDoc["entries"]).Count == 54 && ((Dictionary<string,object>)quietDoc["entries"]).Values.Cast<Dictionary<string,object>>().All(e => e["unlocked_at_utc"] == null),
                "all 54 quiet completions export percent 100 with null dates");
            Need(ReadBytes(store).SequenceEqual(storeBytes),"store-backed all-54 export leaves store untouched");
        }
    }

    static void MalformedSnapshotAndCatalog(string parent) {
        AchievementCatalog catalog = AchievementsCatalogProvider.Create();
        bool warning;
        string error;

        var snap = Snap();
        snap.Entries[1] = new AchievementEntry { Percent = 25,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[2] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        snap.Entries[3] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "bad-date",Revision = 1 };
        snap.Entries[4] = new AchievementEntry { Percent = 40,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        snap.Entries[5] = new AchievementEntry { Percent = 150,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[6] = new AchievementEntry { Percent = -1,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[7] = null;
        snap.Entries[8] = new AchievementEntry { Percent = 100,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[54] = new AchievementEntry { Percent = 0,UnlockedAtUtc = null,Revision = 1 };
        snap.Entries[55] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        snap.Entries[1000] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        snap.UpdatedAtUtc = "2026-12-28T12:05:00Z";
        byte[] bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning && error == null,"malformed/unknown snapshot entries are skipped with warning");
        Dictionary<string,object> doc = NeedValidViewBytes(bytes,"default","",true,3,false,null);
        NeedEntry(doc,1,25,null);
        NeedEntry(doc,2,100,"2026-12-28T12:00:00Z");
        NeedEntry(doc,3,100,null);
        NeedEntry(doc,4,40,null);
        NeedEntry(doc,8,100,null);
        NeedEntry(doc,54,0,null);
        NeedNoEntry(doc,5);
        NeedNoEntry(doc,6);
        NeedNoEntry(doc,7);
        NeedNoEntry(doc,55);
        NeedNoEntry(doc,1000);
        Need(((Dictionary<string,object>)doc["entries"]).Keys.SequenceEqual(new[] { "1","2","3","4","8","54" }),"entries keys are sorted canonical catalog ids only");
        Need(!ReadTextFromBytes(bytes).Contains("\"revision\""),"malformed snapshot export carries no revision field");

        // Snapshot health -> warning.
        snap = Snap();
        snap.Health = AchievementStoreHealth.Corrupt;
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"corrupt snapshot health warns");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        foreach (AchievementStoreHealth unhealthy in new[] { AchievementStoreHealth.Corrupt,AchievementStoreHealth.Unsupported,AchievementStoreHealth.Refused }) {
            snap = Snap();
            snap.Health = unhealthy;
            bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
            Need(bytes != null && warning,"unhealthy snapshot " + unhealthy + " warns");
        }
        foreach (AchievementStoreHealth healthy in new[] { AchievementStoreHealth.Empty,AchievementStoreHealth.Healthy,AchievementStoreHealth.Recovered }) {
            snap = Snap();
            snap.Health = healthy;
            bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
            Need(bytes != null && !warning,"healthy snapshot " + healthy + " does not warn");
        }

        // Null snapshot / null entries / mismatched snapshot profile / wrong title.
        bytes = AchievementsView.BuildBytes(null,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"null snapshot exports warning empty view");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        snap = Snap();
        snap.Entries = null;
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"null entries exports warning empty view");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        snap = Snap("other");
        snap.Entries[1] = new AchievementEntry { Percent = 100,UnlockedAtUtc = null,Revision = 1 };
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"mismatched snapshot profile id warns and uses resolved profile id");
        NeedValidViewBytes(bytes,"default","",true,1,false,null);
        snap = Snap();
        snap.TitleId = "DEADBEEF";
        snap.Entries[1] = new AchievementEntry { Percent = 100,UnlockedAtUtc = "2026-12-28T12:00:00Z",Revision = 1 };
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        Need(bytes != null && warning,"wrong snapshot title warns and keeps completion consistent with entries");
        NeedValidViewBytes(bytes,"default","",true,1,false,null);

        // Profile id/name sanitizing.
        snap = Snap();
        bytes = AchievementsView.BuildBytes(snap,catalog,"","",out warning,out error);
        Need(bytes != null && warning,"empty profile id falls back to default and warns");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        bytes = AchievementsView.BuildBytes(snap,catalog,new string('p',65),"",out warning,out error);
        Need(bytes != null && warning,"overlong profile id falls back to default and warns");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        bytes = AchievementsView.BuildBytes(snap,catalog,"bad\u0001id","",out warning,out error);
        Need(bytes != null && warning,"control profile id falls back to default and warns");
        NeedValidViewBytes(bytes,"default","",true,0,false,null);
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","  \u0001Name " + new string('y',80) + "  ",out warning,out error);
        Need(bytes != null && !warning,"default profile name is always empty");
        NeedValidViewBytes(bytes,"default","",false,0,false,null);
        snap = Snap("aaaaaaaaaaaa");
        bytes = AchievementsView.BuildBytes(snap,catalog,"aaaaaaaaaaaa","  \u0001Name " + new string('y',80) + "  ",out warning,out error);
        Need(bytes != null && !warning,"custom profile name is cleaned without warning");
        string cleaned = ("Name " + new string('y',80)).Substring(0,64).TrimEnd();
        NeedValidViewBytes(bytes,"aaaaaaaaaaaa",cleaned,false,0,false,null);

        // Catalog validation and deterministic ordering.
        snap = Snap();
        bytes = AchievementsView.BuildBytes(snap,null,"default","",out warning,out error);
        Need(bytes == null && error != null,"null catalog is refused");
        AchievementCatalog shortCatalog = AchievementsCatalogProvider.Create();
        shortCatalog.Achievements.RemoveAt(53);
        bytes = AchievementsView.BuildBytes(snap,shortCatalog,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog with 53 definitions is refused");
        AchievementCatalog dupCatalog = AchievementsCatalogProvider.Create();
        dupCatalog.Achievements[53].Id = 1;
        bytes = AchievementsView.BuildBytes(snap,dupCatalog,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog with duplicate id is refused");
        AchievementCatalog thousandCatalog = AchievementsCatalogProvider.Create();
        thousandCatalog.Achievements[53].Id = 1000;
        bytes = AchievementsView.BuildBytes(snap,thousandCatalog,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog with id 1000 is refused");
        AchievementCatalog wrongSchema = AchievementsCatalogProvider.Create();
        wrongSchema.Schema = 2;
        bytes = AchievementsView.BuildBytes(snap,wrongSchema,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog with wrong schema is refused");
        AchievementCatalog wrongTitle = AchievementsCatalogProvider.Create();
        wrongTitle.TitleId = "DEADBEEF";
        bytes = AchievementsView.BuildBytes(snap,wrongTitle,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog with wrong title is refused");

        AchievementCatalog blankName = AchievementsCatalogProvider.Create();
        blankName.Achievements[0].Name = "   ";
        bytes = AchievementsView.BuildBytes(snap,blankName,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog blank name is refused");
        AchievementCatalog longName = AchievementsCatalogProvider.Create();
        longName.Achievements[0].Name = new string('n',129);
        bytes = AchievementsView.BuildBytes(snap,longName,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog name 129 chars is refused");
        AchievementCatalog maxName = AchievementsCatalogProvider.Create();
        maxName.Achievements[0].Name = new string('n',128);
        bytes = AchievementsView.BuildBytes(snap,maxName,"default","",out warning,out error);
        Need(bytes != null && error == null,"catalog name 128 chars is accepted");
        NeedValidViewBytes(bytes,"default","",false,0,false,null);
        AchievementCatalog longDesc = AchievementsCatalogProvider.Create();
        longDesc.Achievements[0].Description = new string('d',257);
        bytes = AchievementsView.BuildBytes(snap,longDesc,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog description 257 chars is refused");
        AchievementCatalog maxDesc = AchievementsCatalogProvider.Create();
        maxDesc.Achievements[0].Description = new string('d',256);
        bytes = AchievementsView.BuildBytes(snap,maxDesc,"default","",out warning,out error);
        Need(bytes != null && error == null,"catalog description 256 chars is accepted");
        NeedValidViewBytes(bytes,"default","",false,0,false,null);
        AchievementCatalog controlName = AchievementsCatalogProvider.Create();
        controlName.Achievements[0].Name = "bad\u0007name";
        bytes = AchievementsView.BuildBytes(snap,controlName,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog control name is refused");
        AchievementCatalog controlDesc = AchievementsCatalogProvider.Create();
        controlDesc.Achievements[0].Description = "bad\u007Fdescription";
        bytes = AchievementsView.BuildBytes(snap,controlDesc,"default","",out warning,out error);
        Need(bytes == null && error != null,"catalog control description is refused");

        // Determinism: repeated builds identical; shuffled catalog yields identical bytes.
        AchievementCatalog shuffled = AchievementsCatalogProvider.Create();
        shuffled.Achievements.Reverse();
        bytes = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        byte[] bytes2 = AchievementsView.BuildBytes(snap,catalog,"default","",out warning,out error);
        byte[] shuffledBytes = AchievementsView.BuildBytes(snap,shuffled,"default","",out warning,out error);
        Need(bytes != null && bytes2 != null && shuffledBytes != null && bytes.SequenceEqual(bytes2) && bytes.SequenceEqual(shuffledBytes),
            "view bytes are deterministic and catalog is sorted independent of input order");
        // Every exported catalog target is 100 even though provider targets vary; hidden flags preserved.
        Dictionary<string,object> ordered = NeedValidViewBytes(bytes,"default","",false,0,false,null);
        IList cat = (IList)ordered["catalog"];
        Need(Enumerable.Range(0,54).All(i => IntOf(((Dictionary<string,object>)cat[i])["target"]) == 100),"all exported catalog targets are 100");
        Need(Enumerable.Range(0,54).All(i => (bool)((Dictionary<string,object>)cat[i])["hidden"] == catalog.Achievements[i].Hidden),"catalog hidden flags match provider");
        Need(Enumerable.Range(0,54).All(i => String.Equals(((Dictionary<string,object>)cat[i])["name"] as string,catalog.Achievements[i].Name,StringComparison.Ordinal)),"catalog names match provider");
    }

    static string ReadTextFromBytes(byte[] bytes) {
        return new UTF8Encoding(false,true).GetString(bytes);
    }

    static void AtomicAndDuplicates(string parent) {
        using (var fx = Fixture(parent,"atomic")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string store = StorePathOf(fx.Home,fx.Prefs);
            var map = new Dictionary<int,string>();
            map[1] = EntryValue(25);
            WriteStore(store,"default","2026-12-28T12:00:00Z",map,true);
            string view = ViewPath(fx.Home,fx.Prefs);
            string bridge = Path.GetDirectoryName(view);
            Need(AchievementsView.Update(fx.Home,fx.Prefs).Written,"initial view written");
            byte[] first = ReadBytes(view);
            DateTime old = new DateTime(2020,1,2,3,4,5,DateTimeKind.Utc);
            File.SetLastWriteTimeUtc(view,old);
            AchievementsViewResult repeat = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(repeat.Unchanged && !repeat.Written,"same-process cache sees identical bytes and does not rewrite");
            Need(File.GetLastWriteTimeUtc(view) == old && ReadBytes(view).SequenceEqual(first),"cache no-duplicate leaves mtime/bytes untouched");
            NeedNoTemp(bridge,"first repeat");

            // Seam failures: existing view kept byte-identical, temp cleaned, then recovery write succeeds.
            string[] seams = { "beforeTempWrite","afterTempFlush","beforePublish" };
            foreach (string seam in seams) {
                map[1] = EntryValue(seam == "beforeTempWrite" ? 35 : seam == "afterTempFlush" ? 45 : 55);
                WriteStore(store,"default","2026-12-28T12:0" + (seams.ToList().IndexOf(seam) + 2) + ":00Z",map,true);
                File.SetLastWriteTimeUtc(view,old);
                AchievementsView.Step = delegate(string step) {
                    if (step == seam) throw new IOException("synthetic " + seam);
                };
                AchievementsViewResult failed = AchievementsView.Update(fx.Home,fx.Prefs);
                AchievementsView.Step = null;
                Need(!failed.Written && failed.Error != null,"seam " + seam + " fails closed without throwing");
                Need(ReadBytes(view).SequenceEqual(first) && File.GetLastWriteTimeUtc(view) == old,"seam " + seam + " keeps existing view bytes/mtime");
                NeedNoTemp(bridge,"seam " + seam);
                AchievementsViewResult recovered = AchievementsView.Update(fx.Home,fx.Prefs);
                Need(recovered.Written && recovered.Error == null,"seam " + seam + " followed by clean write succeeds");
                Dictionary<string,object> doc = NeedValidView(view,"default","",false,0,false,null);
                NeedEntry(doc,1,seam == "beforeTempWrite" ? 35 : seam == "afterTempFlush" ? 45 : 55,null);
                first = ReadBytes(view);
                File.SetLastWriteTimeUtc(view,old);
            }

            // Existing file identical to serialized bytes is untouched even without a cache entry.
            using (var fx2 = Fixture(parent,"existing-identical")) {
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                string store2 = StorePathOf(fx2.Home,fx2.Prefs);
                var map2 = new Dictionary<int,string>();
                map2[1] = EntryValue(25);
                WriteStore(store2,"default","2026-12-28T12:00:00Z",map2,true);
                string view2 = ViewPath(fx2.Home,fx2.Prefs);
                // Build expected bytes from an equivalent snapshot then place them manually.
                AchievementSnapshot expected = Snap();
                expected.Entries[1] = new AchievementEntry { Percent = 25,UnlockedAtUtc = null,Revision = 1 };
                bool w;
                string e;
                byte[] expectedBytes = AchievementsView.BuildBytes(expected,AchievementsCatalogProvider.Create(),"default","",out w,out e);
                Need(expectedBytes != null,"expected bytes build");
                WriteBytes(view2,expectedBytes);
                DateTime old2 = new DateTime(2019,5,6,7,8,9,DateTimeKind.Utc);
                File.SetLastWriteTimeUtc(view2,old2);
                AchievementsViewResult unchanged = AchievementsView.Update(fx2.Home,fx2.Prefs);
                Need(unchanged.Unchanged && !unchanged.Written,"existing identical view file is not rewritten on fresh cache");
                Need(File.GetLastWriteTimeUtc(view2) == old2 && ReadBytes(view2).SequenceEqual(expectedBytes),"existing identical file keeps mtime/bytes");
                NeedNoTemp(Path.GetDirectoryName(view2),"existing identical");
            }

            // Different existing bytes get replaced atomically when no cached export matches (fresh path).
            using (var fx4 = Fixture(parent,"replace-different")) {
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                string store4 = StorePathOf(fx4.Home,fx4.Prefs);
                var map4 = new Dictionary<int,string>();
                map4[1] = EntryValue(35);
                WriteStore(store4,"default","2026-12-28T12:00:00Z",map4,true);
                string view4 = ViewPath(fx4.Home,fx4.Prefs);
                WriteText(view4,"{not the view}");
                File.SetLastWriteTimeUtc(view4,old);
                AchievementsViewResult replaced = AchievementsView.Update(fx4.Home,fx4.Prefs);
                Need(replaced.Written && replaced.Error == null,"different existing view bytes are atomically replaced");
                NeedNoTemp(Path.GetDirectoryName(view4),"replace");
                Dictionary<string,object> doc4 = NeedValidView(view4,"default","",false,0,false,null);
                NeedEntry(doc4,1,35,null);
                Need(ReadBytes(view4).Length <= AchievementsView.MaxBytes,"replaced view is bounded");
            }
            // First-time write failure removes the newly created bridge folder.
            using (var fx3 = Fixture(parent,"first-fail")) {
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                AchievementsView.Step = delegate(string step) {
                    if (step == "beforePublish") throw new IOException("synthetic first fail");
                };
                AchievementsViewResult failed = AchievementsView.Update(fx3.Home,fx3.Prefs);
                AchievementsView.Step = null;
                Need(!failed.Written && failed.Error != null && !File.Exists(ViewPath(fx3.Home,fx3.Prefs)),"first-write failure leaves no view file");
                Need(!Directory.Exists(BridgeDir(fx3.Home,fx3.Prefs)),"first-write failure removes the newly created empty bridge folder");
            }
        }
    }

    static void OptOutRemoval(string parent) {
        Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
        using (var fx = Fixture(parent,"optout")) {
            string store = StorePathOf(fx.Home,fx.Prefs);
            var map = new Dictionary<int,string>();
            map[1] = EntryValue(25);
            WriteStore(store,"default","2026-12-28T12:00:00Z",map,true);
            string view = ViewPath(fx.Home,fx.Prefs);
            string bridge = Path.GetDirectoryName(view);
            Need(AchievementsView.Update(fx.Home,fx.Prefs).Written,"view exists before opt-out");
            string pending = WritePending(bridge,"decoy-1.json",PendingJson("decoy",1,1,50,"2026-12-28T12:00:00Z"));
            string acks = Path.Combine(bridge,"acks","acks.json");
            WriteText(acks,"{\"schema\":1,\"acks\":[]}");
            string keep = Path.Combine(bridge,"keep.txt");
            WriteText(keep,"keep");
            string nested = Path.Combine(bridge,"nested","inner.bin");
            WriteBytes(nested,new byte[] { 1,2,3 });
            string storeHash = HashFile(store);
            byte[] pendingBytes = ReadBytes(pending);
            byte[] acksBytes = ReadBytes(acks);

            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
            fx.Prefs.achievementsOff = true;
            AchievementsViewResult removed = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(removed.Removed && !removed.Written && removed.Error == null,"prefs opt-out removes derived view");
            Need(!File.Exists(view),"view.json is gone after opt-out");
            Need(Directory.Exists(bridge),"bridge folder remains after opt-out");
            Need(HashFile(store) == storeHash && ReadBytes(pending).SequenceEqual(pendingBytes) && ReadBytes(acks).SequenceEqual(acksBytes)
                && File.Exists(keep) && File.Exists(nested),"opt-out touches only view.json, never store/pending/acks/user files");
            Need(Directory.GetFiles(Path.GetDirectoryName(store)).Length == 1,"opt-out creates no store copies or temp files");
            AchievementsViewResult again = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(again.Unchanged && !again.Removed && again.Error == null,"opt-out update with no view is a harmless no-op");

            // Re-enable with explicit env 1 force-enables even with prefs opt-out.
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            AchievementsViewResult reenabled = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(reenabled.Written && !reenabled.Warning,"explicit gate 1 exports again");
            NeedValidView(view,"default","",false,0,false,null);

            // Explicit env 0 opt-out removes again (prefs flag false).
            fx.Prefs.achievementsOff = false;
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
            AchievementsViewResult envRemoved = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(envRemoved.Removed && !File.Exists(view),"env opt-out removes view without touching other files");
            Need(HashFile(store) == storeHash && File.Exists(pending) && File.Exists(acks) && File.Exists(keep) && File.Exists(nested),"env opt-out preserves decoys/store");
        }

        using (var fx = Fixture(parent,"optout-absent")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
            fx.Prefs.achievementsOff = true;
            string bridge = BridgeDir(fx.Home,fx.Prefs);
            AchievementsViewResult result = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(!result.Written && !result.Removed && result.Error == null,"opt-out with no view/folder is a no-op");
            Need(!Directory.Exists(bridge),"disabled update creates no bridge folder");
        }

        using (var fx = Fixture(parent,"optout-unaffected-profile")) {
            var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Alice",PlayerProfiles.Player,null,null,At(0));
            var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Bob",PlayerProfiles.Player,null,null,At(0));
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            fx.Prefs.profile = one.id;
            AchievementsView.Update(fx.Home,fx.Prefs);
            string viewOne = ViewPath(fx.Home,fx.Prefs);
            fx.Prefs.profile = two.id;
            AchievementsView.Update(fx.Home,fx.Prefs);
            string viewTwo = ViewPath(fx.Home,fx.Prefs);
            byte[] twoBytes = ReadBytes(viewTwo);
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
            fx.Prefs.achievementsOff = true;
            fx.Prefs.profile = one.id;
            AchievementsViewResult removed = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(removed.Removed && !File.Exists(viewOne),"opt-out removes only active profile A view");
            Need(File.Exists(viewTwo) && ReadBytes(viewTwo).SequenceEqual(twoBytes),"profile B view remains untouched by profile A opt-out");
            fx.Prefs.achievementsOff = false;
        }
    }

    static void GateSyncAndInstall(string parent) {
        Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
        Func<IAchievementsUiCatalog> savedCatalog = AchievementsUiHost.CatalogProvider;
        Func<IAchievementsUiSnapshot> savedSnapshot = AchievementsUiHost.SnapshotProvider;
        try {
            using (var fx = Fixture(parent,"install")) {
                AchievementsIntegration.Install(fx.Home,fx.Prefs);
                Need(AchievementsUiHost.CatalogProvider != null && AchievementsUiHost.SnapshotProvider != null,"Install populates providers");
                string view = ViewPath(fx.Home,fx.Prefs);
                NeedValidView(view,"default","",false,0,false,null);
                Need(!Directory.Exists(Path.Combine(fx.Home,"achievements")),"Install view export never creates a store folder/file");
                AchievementsIntegration.StopWatch();

                string bridge = Path.GetDirectoryName(view);
                string pending = WritePending(bridge,"decoy-1.json",PendingJson("decoy",1,1,50,"2026-12-28T12:00:00Z"));
                byte[] pendingBytes = ReadBytes(pending);
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
                fx.Prefs.achievementsOff = true;
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                Need(!File.Exists(view) && File.Exists(pending) && ReadBytes(pending).SequenceEqual(pendingBytes),"Sync prefs opt-out removes view only");
                AchievementsIntegration.Install(fx.Home,fx.Prefs);
                Need(!File.Exists(view),"Install while opted out removes stale view and exports nothing");
                fx.Prefs.achievementsOff = false;
            }

            using (var fx = Fixture(parent,"sync-profiles")) {
                var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Alice",PlayerProfiles.Player,null,null,At(0));
                var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Bob",PlayerProfiles.Player,null,null,At(0));
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                string storeOne = Path.Combine(one.folder,"achievements","achievements.json");
                string storeTwo = Path.Combine(two.folder,"achievements","achievements.json");
                var mapOne = new Dictionary<int,string>();
                mapOne[1] = EntryValue(25);
                var mapTwo = new Dictionary<int,string>();
                mapTwo[2] = EntryValue(100,"2026-12-28T13:00:00Z");
                WriteStore(storeOne,one.id,"2026-12-28T12:00:00Z",mapOne,true);
                WriteStore(storeTwo,two.id,"2026-12-28T13:00:00Z",mapTwo,true);

                fx.Prefs.profile = one.id;
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                string viewOne = ViewPath(fx.Home,fx.Prefs);
                Dictionary<string,object> docOne = NeedValidView(viewOne,one.id,"Alice",false,0,false,null);
                NeedEntry(docOne,1,25,null);
                byte[] oneBytes = ReadBytes(viewOne);
                DateTime oneMtime = File.GetLastWriteTimeUtc(viewOne);

                fx.Prefs.profile = two.id;
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                string viewTwo = ViewPath(fx.Home,fx.Prefs);
                Dictionary<string,object> docTwo = NeedValidView(viewTwo,two.id,"Bob",false,1,false,null);
                NeedEntry(docTwo,2,100,"2026-12-28T13:00:00Z");
                Need(ReadBytes(viewOne).SequenceEqual(oneBytes) && File.GetLastWriteTimeUtc(viewOne) == oneMtime,"Sync profile switch leaves profile A view untouched");

                fx.Prefs.profile = null;
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                string viewDefault = ViewPath(fx.Home,fx.Prefs);
                Dictionary<string,object> docDefault = NeedValidView(viewDefault,"default","",false,0,false,null);
                Need(((Dictionary<string,object>)docDefault["entries"]).Count == 0,"Sync default profile missing store exports empty view");
                Need(!Directory.Exists(Path.Combine(fx.Home,"achievements")),"Sync default export creates no default store");
                AchievementsIntegration.StopWatch();

                // Explicit gate 1 force-enables even with prefs opt-out; gate 0 removes.
                fx.Prefs.achievementsOff = true;
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                Need(File.Exists(viewDefault),"gate 1 force-enables with prefs opt-out (existing gate semantics preserved)");
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"0");
                AchievementsIntegration.Sync(fx.Home,fx.Prefs);
                Need(!File.Exists(viewDefault),"env 0 Sync removes view");
                fx.Prefs.achievementsOff = false;
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            }
        } finally {
            AchievementsIntegration.StopWatch();
            AchievementsUiHost.CatalogProvider = savedCatalog;
            AchievementsUiHost.SnapshotProvider = savedSnapshot;
        }
    }

    static void PumpAndWatcher(string parent) {
        using (var fx = Fixture(parent,"pump")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string view = ViewPath(fx.Home,fx.Prefs);
            string bridge = Path.GetDirectoryName(view);
            AchievementsView.Update(fx.Home,fx.Prefs);
            NeedValidView(view,"default","",false,0,false,null);
            byte[] baseline = ReadBytes(view);
            DateTime old = new DateTime(2020,2,3,4,5,6,DateTimeKind.Utc);
            File.SetLastWriteTimeUtc(view,old);
            AchievementCatalog catalog = AchievementsCatalogProvider.Create();
            AchievementBridgePumpResult idle = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,At(0));
            Need(idle.PendingSeen == 0 && idle.Persisted == 0 && idle.Error == null,"idle pump does nothing");
            Need(ReadBytes(view).SequenceEqual(baseline) && File.GetLastWriteTimeUtc(view) == old,"idle pump leaves view untouched");

            string pending = WritePending(bridge,"viewpump-1.json",PendingJson("viewpump",1,1,25,"2026-12-28T09:00:05Z"));
            DateTime pumpAt = new DateTime(2026,12,28,9,0,10,DateTimeKind.Utc);
            AchievementBridgePumpResult pumped = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,pumpAt);
            Need(pumped.PendingSeen == 1 && pumped.Persisted == 1 && pumped.AcksWritten == 1 && pumped.Error == null,"pump persists event");
            Need(!File.Exists(pending),"pending consumed");
            Dictionary<string,object> doc = NeedValidView(view,"default","",false,0,false,null);
            NeedEntry(doc,1,25,null);
            Need(String.Equals(doc["updated_at_utc"] as string,"2026-12-28T09:00:10Z",StringComparison.Ordinal),"pump-triggered view carries new updated_at_utc");
            string store = StorePathOf(fx.Home,fx.Prefs);
            byte[] storeBytes = ReadBytes(store);
            AchievementsViewResult noDup = AchievementsView.Update(fx.Home,fx.Prefs);
            Need(noDup.Unchanged && ReadBytes(store).SequenceEqual(storeBytes),"export after pump does not mutate store or rewrite unchanged view");
            NeedNoTemp(bridge,"pump view");
            DateTime viewMtime = File.GetLastWriteTimeUtc(view);
            byte[] viewBytes = ReadBytes(view);

            string badPending = WritePending(bridge,"bad-1.json","{not json");
            AchievementBridgePumpResult rejected = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,At(60));
            Need(rejected.PendingSeen == 1 && rejected.Rejected == 1 && rejected.AcksWritten == 1 && rejected.Error == null,"malformed pending acked rejected");
            Need(!File.Exists(badPending),"malformed pending consumed");
            Need(ReadBytes(store).SequenceEqual(storeBytes),"malformed pending leaves store unchanged");
            Need(ReadBytes(view).SequenceEqual(viewBytes) && File.GetLastWriteTimeUtc(view) == viewMtime,"unchanged state after rejected pending leaves view mtime/bytes untouched");
        }

        using (var fx = Fixture(parent,"watcher")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            var one = PlayerProfiles.Create(fx.Prefs,fx.Home,"Alice",PlayerProfiles.Player,null,null,At(0));
            var two = PlayerProfiles.Create(fx.Prefs,fx.Home,"Bob",PlayerProfiles.Player,null,null,At(0));
            string storeOne = Path.Combine(one.folder,"achievements","achievements.json");
            string storeTwo = Path.Combine(two.folder,"achievements","achievements.json");
            var mapOne = new Dictionary<int,string>();
            mapOne[1] = EntryValue(25);
            var mapTwo = new Dictionary<int,string>();
            mapTwo[2] = EntryValue(100,"2026-12-28T13:00:00Z");
            WriteStore(storeOne,one.id,"2026-12-28T12:00:00Z",mapOne,true);
            WriteStore(storeTwo,two.id,"2026-12-28T13:00:00Z",mapTwo,true);

            fx.Prefs.profile = one.id;
            string viewOne = ViewPath(fx.Home,fx.Prefs);
            string viewTwo = ViewPath(fx.Home,fx.Prefs); // will resolve B after switch
            AchievementsView.Update(fx.Home,fx.Prefs);
            Dictionary<string,object> docOne = NeedValidView(viewOne,one.id,"Alice",false,0,false,null);
            NeedEntry(docOne,1,25,null);
            byte[] oneBytes = ReadBytes(viewOne);
            DateTime oneMtime = File.GetLastWriteTimeUtc(viewOne);

            fx.Prefs.profile = two.id;
            viewTwo = ViewPath(fx.Home,fx.Prefs);
            fx.Prefs.profile = one.id;
            IDisposable watcher = AchievementsBridge.Watch(fx.Home,fx.Prefs,TimeSpan.FromMilliseconds(25));
            try {
                fx.Prefs.profile = two.id;
                WaitFor(delegate {
                    Dictionary<string,object> d = TryReadJson(viewTwo);
                    return d != null && String.Equals(d["profile_id"] as string,two.id,StringComparison.Ordinal);
                },5000,"watcher observed profile scope change to B");
                Dictionary<string,object> docTwo = NeedValidView(viewTwo,two.id,"Bob",false,1,false,null);
                NeedEntry(docTwo,2,100,"2026-12-28T13:00:00Z");
                Need(ReadBytes(viewOne).SequenceEqual(oneBytes) && File.GetLastWriteTimeUtc(viewOne) == oneMtime,"watcher profile B export leaves A view untouched");

                // Change A store while A is inactive, then switch back: watcher scope change re-exports new progress.
                var mapOneNew = new Dictionary<int,string>();
                mapOneNew[1] = EntryValue(50);
                WriteStore(storeOne,one.id,"2026-12-28T12:30:00Z",mapOneNew,true);
                fx.Prefs.profile = one.id;
                WaitFor(delegate {
                    Dictionary<string,object> d = TryReadJson(viewOne);
                    if (d == null) return false;
                    Dictionary<string,object> entries = d["entries"] as Dictionary<string,object>;
                    if (entries == null || !entries.ContainsKey("1")) return false;
                    Dictionary<string,object> e = entries["1"] as Dictionary<string,object>;
                    return e != null && IntOf(e["percent"]) == 50;
                },5000,"watcher re-exports updated profile A on switch back");
                NeedValidView(viewOne,one.id,"Alice",false,0,false,null);

                // Watcher pumps pending events and updates the active profile view.
                string bridgeOne = Path.GetDirectoryName(viewOne);
                string pending = WritePending(bridgeOne,"watchview-1.json",PendingJson("watchview",1,3,75,"2026-12-28T12:40:00Z"));
                WaitFor(delegate {
                    if (File.Exists(pending)) return false;
                    Dictionary<string,object> d = TryReadJson(viewOne);
                    if (d == null) return false;
                    Dictionary<string,object> entries = d["entries"] as Dictionary<string,object>;
                    if (entries == null || !entries.ContainsKey("3")) return false;
                    Dictionary<string,object> e = entries["3"] as Dictionary<string,object>;
                    return e != null && IntOf(e["percent"]) == 75;
                },5000,"watcher pump updated view with pending progress");
                Dictionary<string,object> watched = NeedValidView(viewOne,one.id,"Alice",false,0,false,null);
                NeedEntry(watched,1,50,null);
                NeedEntry(watched,3,75,null);
            } finally {
                var clock = Stopwatch.StartNew();
                watcher.Dispose();
                long stopMs = clock.ElapsedMilliseconds;
                Need(stopMs < 2000,"watcher stops promptly on Dispose (" + stopMs + " ms)");
                watcher.Dispose();
            }
        }
    }

    static void QuietSyncPreserved(string parent) {
        using (var fx = Fixture(parent,"quiet")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            AchievementsIntegration.Install(fx.Home,fx.Prefs);
            string view = ViewPath(fx.Home,fx.Prefs);
            NeedValidView(view,"default","",false,0,false,null);
            string bridge = Path.GetDirectoryName(view);
            string store = StorePathOf(fx.Home,fx.Prefs);
            AchievementCatalog catalog = AchievementsCatalogProvider.Create();

            DateTime firstPump = new DateTime(2026,12,28,9,0,10,DateTimeKind.Utc);
            WritePending(bridge,"quiet-1.json",PendingJson("quiet",1,1,100,"2026-12-28T09:00:05Z"));
            AchievementBridgePumpResult first = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,firstPump);
            Need(first.PendingSeen == 1 && first.Persisted == 1 && first.AcksWritten == 1 && first.Error == null,"quiet first event persisted");
            AchievementSnapshot snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(snap.Healthy && snap.Status == AchievementStoreStatus.Ok && snap.Entries[1].Percent == 100 && snap.Entries[1].UnlockedAtUtc == null
                && !snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-28T09:00:10Z","quiet window preserved: first 100 has null date and window start");
            Dictionary<string,object> doc = NeedValidView(view,"default","",false,1,false,null);
            NeedEntry(doc,1,100,null);
            Need(String.Equals(doc["updated_at_utc"] as string,"2026-12-28T09:00:10Z",StringComparison.Ordinal),"pump view updated_at_utc matches store update");
            string ackText = ReadText(Path.Combine(bridge,"acks","acks.json"));
            Need(ackText.Contains("\"unlock\":false") || ackText.Contains("\"unlock\": false"),"quiet ack reports no unlock date");
            byte[] quietStoreBytes = ReadBytes(store);
            AchievementsIntegration.Install(fx.Home,fx.Prefs);
            Need(ReadBytes(store).SequenceEqual(quietStoreBytes),"Install/export leaves quiet store bytes untouched");
            snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(!snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-28T09:00:10Z" && snap.Entries[1].UnlockedAtUtc == null,"quiet store fields preserved across exports");

            DateTime secondPump = new DateTime(2026,12,28,9,1,10,DateTimeKind.Utc);
            WritePending(bridge,"quiet-2.json",PendingJson("quiet",2,2,100,"2026-12-28T09:01:05Z"));
            AchievementBridgePumpResult second = AchievementsBridge.Pump(fx.Home,fx.Prefs,catalog,secondPump);
            Need(second.PendingSeen == 1 && second.Persisted == 1 && second.AcksWritten == 1 && second.Error == null,"post-window event persisted");
            snap = AchievementsStore.Load(fx.Home,fx.Prefs,catalog);
            Need(snap.SeededQuietImport && snap.QuietWindowStartedAtUtc == "2026-12-28T09:00:10Z"
                && snap.Entries[2].Percent == 100 && snap.Entries[2].UnlockedAtUtc == "2026-12-28T09:01:05Z"
                && snap.Entries[1].UnlockedAtUtc == null,"post-window 100 records observed date while earlier quiet date stays unknown");
            doc = NeedValidView(view,"default","",false,2,false,null);
            NeedEntry(doc,1,100,null);
            NeedEntry(doc,2,100,"2026-12-28T09:01:05Z");
            string secondStoreHash = HashFile(store);
            AchievementsView.Update(fx.Home,fx.Prefs);
            Need(HashFile(store) == secondStoreHash,"export never mutates store after quiet/post-window writes");
            NeedNoTemp(bridge,"quiet view");
        }
    }

    static void LaunchAndDirectPlay(string parent) {
        Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
        using (var fx = Fixture(parent,"configure")) {
            string store = StorePathOf(fx.Home,fx.Prefs);
            var map = new Dictionary<int,string>();
            map[1] = EntryValue(25);
            WriteStore(store,"default","2026-12-28T12:00:00Z",map,true);
            byte[] storeBytes = ReadBytes(store);
            var start = new ProcessStartInfo("coroq-cli.exe","play") { UseShellExecute = false,CreateNoWindow = true };
            start.EnvironmentVariables["COROQ_UNRELATED"] = "keep";
            AchievementsIntegration.ConfigureLaunch(start,fx.Prefs);
            string session1 = start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"];
            Need(start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1" && AchievementsIntegration.IsBridgeSession(session1) && session1.Length == 32
                && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES") && start.EnvironmentVariables["COROQ_UNRELATED"] == "keep",
                "two-arg ConfigureLaunch keeps gate/session/notices/unrelated env");
            Need(!File.Exists(ViewPath(fx.Home,fx.Prefs)),"two-arg ConfigureLaunch with default profile and no home does not fabricate a view");
            AchievementsIntegration.ConfigureLaunch(start,fx.Prefs);
            string session2 = start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"];
            Need(session2 != session1 && AchievementsIntegration.IsBridgeSession(session2),"two-arg ConfigureLaunch gives fresh session each launch");

            fx.Prefs.achievementNoticesOff = true;
            AchievementsIntegration.ConfigureLaunch(start,fx.Prefs,fx.Home);
            Need(start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1" && start.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] == "0"
                && AchievementsIntegration.IsBridgeSession(start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"]),
                "three-arg ConfigureLaunch preserves notices opt-out env");
            string view = ViewPath(fx.Home,fx.Prefs);
            Dictionary<string,object> doc = NeedValidView(view,"default","",false,0,false,null);
            NeedEntry(doc,1,25,null);
            Need(ReadBytes(store).SequenceEqual(storeBytes),"ConfigureLaunch view export leaves store untouched");
            NeedNoTemp(Path.GetDirectoryName(view),"ConfigureLaunch");

            fx.Prefs.achievementNoticesOff = false;
            string bridge = Path.GetDirectoryName(view);
            string keep = Path.Combine(bridge,"keep.txt");
            WriteText(keep,"keep");
            string pending = WritePending(bridge,"decoy-1.json",PendingJson("decoy",1,1,50,"2026-12-28T12:00:00Z"));
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
            fx.Prefs.achievementsOff = true;
            start.EnvironmentVariables["COROQ_ACHIEVEMENTS"] = "old";
            start.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"] = "old";
            start.EnvironmentVariables["COROQ_ACHIEVEMENT_NOTICES"] = "0";
            AchievementsIntegration.ConfigureLaunch(start,fx.Prefs,fx.Home);
            Need(!start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS_SESSION")
                && !start.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES") && start.EnvironmentVariables["COROQ_UNRELATED"] == "keep",
                "disabled ConfigureLaunch strips achievement env and preserves unrelated env");
            Need(!File.Exists(view) && File.Exists(keep) && File.Exists(pending) && ReadBytes(store).SequenceEqual(storeBytes),
                "disabled ConfigureLaunch removes only view.json");
            fx.Prefs.achievementsOff = false;
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
        }

        using (var fx = Fixture(parent,"direct-play")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string title = Directory.CreateDirectory(Path.Combine(fx.Root,"title")).FullName;
            string game = Path.Combine(title,"title.exe");
            WriteText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            WriteText(game,"synthetic placeholder");
            string store = StorePathOf(fx.Home,fx.Prefs);
            var map = new Dictionary<int,string>();
            map[2] = EntryValue(50);
            WriteStore(store,"default","2026-12-28T12:00:00Z",map,true);
            byte[] storeBytes = ReadBytes(store);
            string view = ViewPath(fx.Home,fx.Prefs);
            var calls = new List<ProcessStartInfo>();
            string probeError = null;
            bool sawViewAtStart = false;
            Func<ProcessStartInfo,int> savedProbe = HeadlessPlay.EngineProbe;
            Action<JournalSession> savedJournal = HeadlessPlay.JournalProbe;
            Action<string,GraphicsSettings,DateTime> savedPresenceStarted = HeadlessPlay.PresenceStarted;
            Action savedPresenceEnded = HeadlessPlay.PresenceEnded;
            HeadlessPlay.PresenceStarted = null;
            HeadlessPlay.PresenceEnded = null;
            HeadlessPlay.JournalProbe = null;
            try {
                HeadlessPlay.EngineProbe = delegate(ProcessStartInfo command) {
                    calls.Add(command);
                    try {
                        sawViewAtStart = File.Exists(view);
                        if (sawViewAtStart) {
                            Dictionary<string,object> d = ReadJson(view);
                            Dictionary<string,object> entries = (Dictionary<string,object>)d["entries"];
                            Dictionary<string,object> entry = (Dictionary<string,object>)entries["2"];
                            probeError = String.Equals(d["profile_id"] as string,"default",StringComparison.Ordinal) && IntOf(entry["percent"]) == 50
                                && command.EnvironmentVariables["COROQ_ACHIEVEMENTS"] == "1"
                                && AchievementsIntegration.IsBridgeSession(command.EnvironmentVariables["COROQ_ACHIEVEMENTS_SESSION"])
                                && command.EnvironmentVariables["COROQ_DATA_DIR"] == fx.Prefs.ActiveData
                                ? null : "direct --play engine saw stale or missing view/env";
                        } else {
                            probeError = "view.json was not exported before engine start";
                        }
                    } catch (Exception e) {
                        probeError = e.Message;
                    }
                    return 0;
                };
                int code = HeadlessPlay.Run(fx.Home,fx.Prefs,game);
                Need(code == 0,"direct --play returns engine exit 0 (" + code + ")");
                Need(calls.Count == 1 && probeError == null && sawViewAtStart,"direct --play exports view before engine start with gate/session/data env");
                Need(File.Exists(view),"direct --play keeps view file");
                NeedValidView(view,"default","",false,0,false,null);
                Need(!String.IsNullOrEmpty(calls[0].EnvironmentVariables["COROQ_SESSION_DIR"])
                    && !String.IsNullOrEmpty(calls[0].EnvironmentVariables["COROQ_LIVE_FILE"]),
                    "direct --play keeps session/journal env");
                Need(ReadBytes(store).SequenceEqual(storeBytes),"direct --play view export leaves store untouched");
                Need(calls[0].FileName == Path.Combine(Product.Base,"coroq-cli.exe") && calls[0].Arguments.StartsWith("play ",StringComparison.Ordinal),
                    "direct --play keeps engine command");

                // Direct --play disabled removes view before engine start and strips env; exit code preserved.
                string bridge = Path.GetDirectoryName(view);
                string keep = Path.Combine(bridge,"keep.txt");
                WriteText(keep,"keep");
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,null);
                fx.Prefs.achievementsOff = true;
                bool sawRemovedAtStart = false;
                string removedEnvError = null;
                calls.Clear();
                HeadlessPlay.EngineProbe = delegate(ProcessStartInfo command) {
                    calls.Add(command);
                    sawRemovedAtStart = !File.Exists(view);
                    if (command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS") || command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENTS_SESSION")
                        || command.EnvironmentVariables.ContainsKey("COROQ_ACHIEVEMENT_NOTICES")) removedEnvError = "stale achievements env";
                    return 5;
                };
                int disabledCode = HeadlessPlay.Run(fx.Home,fx.Prefs,game);
                Need(disabledCode == 5,"disabled direct --play preserves engine exit code (" + disabledCode + ")");
                Need(calls.Count == 1 && sawRemovedAtStart && removedEnvError == null,"disabled direct --play removes view before engine start and strips env");
                Need(File.Exists(keep) && ReadBytes(store).SequenceEqual(storeBytes),"disabled direct --play removes only view.json");
                fx.Prefs.achievementsOff = false;
                Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            } finally {
                HeadlessPlay.EngineProbe = savedProbe;
                HeadlessPlay.JournalProbe = savedJournal;
                HeadlessPlay.PresenceStarted = savedPresenceStarted;
                HeadlessPlay.PresenceEnded = savedPresenceEnded;
            }
        }

        using (var fx = Fixture(parent,"direct-play-profile")) {
            Environment.SetEnvironmentVariable(AchievementsUiHost.GateVariable,"1");
            string title = Directory.CreateDirectory(Path.Combine(fx.Root,"title")).FullName;
            string game = Path.Combine(title,"title.exe");
            WriteText(Path.Combine(title,"MicrosoftGame.config"),"<Game><ExecutableList><Executable Name='title.exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            WriteText(game,"synthetic placeholder");
            var profile = PlayerProfiles.Create(fx.Prefs,fx.Home,"Alice",PlayerProfiles.Player,null,null,At(0));
            fx.Prefs.profile = profile.id;
            string store = StorePathOf(fx.Home,fx.Prefs);
            var map = new Dictionary<int,string>();
            map[4] = EntryValue(75);
            WriteStore(store,profile.id,"2026-12-28T15:00:00Z",map,true);
            string view = ViewPath(fx.Home,fx.Prefs);
            string defaultView = Path.Combine(fx.Data,"achievements-bridge","view.json");
            string probeError = null;
            Func<ProcessStartInfo,int> savedProbe = HeadlessPlay.EngineProbe;
            Action<JournalSession> savedJournal = HeadlessPlay.JournalProbe;
            Action<string,GraphicsSettings,DateTime> savedPresenceStarted = HeadlessPlay.PresenceStarted;
            Action savedPresenceEnded = HeadlessPlay.PresenceEnded;
            HeadlessPlay.PresenceStarted = null;
            HeadlessPlay.PresenceEnded = null;
            HeadlessPlay.JournalProbe = null;
            try {
                HeadlessPlay.EngineProbe = delegate(ProcessStartInfo command) {
                    try {
                        Dictionary<string,object> d = ReadJson(view);
                        Dictionary<string,object> entries = (Dictionary<string,object>)d["entries"];
                        Dictionary<string,object> entry = (Dictionary<string,object>)entries["4"];
                        bool ok = String.Equals(d["profile_id"] as string,profile.id,StringComparison.Ordinal)
                            && String.Equals(d["profile_name"] as string,"Alice",StringComparison.Ordinal)
                            && IntOf(entry["percent"]) == 75
                            && command.EnvironmentVariables["COROQ_DATA_DIR"] == PlayerProfiles.DataIn(profile);
                        probeError = ok ? null : "profile-scoped direct --play view mismatch";
                    } catch (Exception e) {
                        probeError = e.Message;
                    }
                    return 0;
                };
                int code = HeadlessPlay.Run(fx.Home,fx.Prefs,game);
                Need(code == 0 && probeError == null,"profile-scoped direct --play exports active profile view before engine");
                Dictionary<string,object> doc = NeedValidView(view,profile.id,"Alice",false,0,false,null);
                NeedEntry(doc,4,75,null);
                Need(!File.Exists(defaultView),"profile-scoped direct --play writes no default-profile view");
            } finally {
                HeadlessPlay.EngineProbe = savedProbe;
                HeadlessPlay.JournalProbe = savedJournal;
                HeadlessPlay.PresenceStarted = savedPresenceStarted;
                HeadlessPlay.PresenceEnded = savedPresenceEnded;
            }
        }
    }
}
}
