// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

namespace Coroq {
internal sealed class KeyExtraSnapshot {
    public string name { get; set; }
    public int first { get; set; }
    public int second { get; set; }
}
internal sealed class KeyContextSnapshot {
    public string context { get; set; }
    public List<int> actions { get; set; }
    public List<KeyExtraSnapshot> extras { get; set; }
}
internal sealed class PadContextSnapshot {
    public string context { get; set; }
    public List<int> map { get; set; }
}
internal sealed class KeybindSnapshot {
    public List<KeyContextSnapshot> keys { get; set; }
    public List<PadContextSnapshot> pad { get; set; }
}
internal sealed class KeybindProfile {
    public string id { get; set; }
    public string name { get; set; }
    public string device { get; set; }
    public string saved_at { get; set; }
    public KeybindSnapshot data { get; set; }
}
internal sealed class KeybindStoreData {
    public int schema { get; set; }
    public KeybindSnapshot my { get; set; }
    public string my_saved_at { get; set; }
    public List<KeybindProfile> profiles { get; set; }
}
internal sealed class BindConflict {
    internal int Vk, Physical;
    internal bool Pad;
    internal readonly List<string> Names = new List<string>();
    internal string KeyLabel;
}

/// <summary>Per-device keybind profiles under %APPDATA%\Indica\keybinds\profiles.json.
/// Only keyboard/mouse sections or controller pad sections are stored, so applying one
/// device's profile leaves the other device and all unrelated overlay.toml settings
/// untouched. Writes are confined to the home folder, size limited and atomic.</summary>
internal static class KeybindProfiles {
    internal const string Keyboard = "keyboard", Gamepad = "gamepad";
    internal const string FolderName = "keybinds", FileName = "profiles.json";
    internal const int Schema = 1, MaxProfiles = 32, MaxName = 48, MaxBytes = 256 * 1024;
    static readonly object Sync = new object();

    internal static string StorePath(string home) {
        string root = Root(home);
        string path = Path.Combine(root,FolderName,FileName);
        if (!path.StartsWith(root + "\\",StringComparison.OrdinalIgnoreCase)) throw new ArgumentException("outside_root","home");
        return path;
    }
    static string Root(string home) {
        if (String.IsNullOrWhiteSpace(home) || !Confined.Plain(home)) throw new ArgumentException("home");
        string root = Path.GetFullPath(home).TrimEnd('\\','/');
        if (Directory.Exists(root) && (File.GetAttributes(root) & FileAttributes.ReparsePoint) != 0) throw new IOException("outside_root");
        return root;
    }
    static string PathFor(string home,bool createFolder) {
        string root = Root(home);
        string folder = Path.Combine(root,FolderName);
        if (createFolder) {
            Directory.CreateDirectory(folder);
            if ((File.GetAttributes(folder) & FileAttributes.ReparsePoint) != 0) throw new IOException("outside_root");
        } else if (Directory.Exists(folder) && (File.GetAttributes(folder) & FileAttributes.ReparsePoint) != 0) throw new IOException("outside_root");
        string path = Path.Combine(folder,FileName);
        if (File.Exists(path) && (File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) throw new IOException("outside_root");
        return path;
    }
    internal static string CleanName(string raw) {
        if (raw == null) return null;
        var text = new StringBuilder();
        bool space = false;
        foreach (char c in raw) {
            if (c < ' ' || c == 0x7F) return null;
            if (Char.IsWhiteSpace(c)) { space = text.Length > 0; continue; }
            if (space) { text.Append(' '); space = false; }
            text.Append(c);
        }
        string name = text.ToString();
        if (name.Length == 0 || name.Length > MaxName) return null;
        return name;
    }
    internal static string CleanDevice(string device) {
        return device == Keyboard ? Keyboard : device == Gamepad ? Gamepad : null;
    }
    static KeybindStoreData Empty() { return new KeybindStoreData { schema = Schema, profiles = new List<KeybindProfile>() }; }

    static KeybindSnapshot CleanSnapshot(KeybindSnapshot snap,string device) {
        if (snap == null) return null;
        var clean = new KeybindSnapshot();
        if (device != Gamepad) {
            clean.keys = new List<KeyContextSnapshot>();
            if (snap.keys != null)
                foreach (var kc in snap.keys) {
                    if (kc == null || !GameMenu.Contexts.Contains(kc.context)) continue;
                    var one = new KeyContextSnapshot { context = kc.context, actions = new List<int>(), extras = new List<KeyExtraSnapshot>() };
                    for (int i = 0; i < GameMenu.Actions.Length * 2; i++) one.actions.Add(kc.actions != null && i < kc.actions.Count && kc.actions[i] >= 0 && kc.actions[i] <= 0xFF ? kc.actions[i] : 0);
                    if (kc.extras != null) {
                        var seen = new HashSet<string>(StringComparer.Ordinal);
                        foreach (var extra in kc.extras) {
                            if (extra == null || extra.name == null || !Shell.ExtrasOf(Array.IndexOf(GameMenu.Contexts,kc.context),true).Contains(extra.name) || !seen.Add(extra.name)) continue;
                            one.extras.Add(new KeyExtraSnapshot { name = extra.name, first = extra.first >= 0 && extra.first <= 0xFF ? extra.first : 0, second = extra.second >= 0 && extra.second <= 0xFF ? extra.second : 0 });
                        }
                    }
                    clean.keys.Add(one);
                }
            if (clean.keys.Count == 0) clean.keys = null;
        }
        if (device != Keyboard) {
            clean.pad = new List<PadContextSnapshot>();
            if (snap.pad != null)
                foreach (var pc in snap.pad) {
                    if (pc == null || !GameMenu.Contexts.Take(GameMenu.PadContexts).Contains(pc.context)) continue;
                    var one = new PadContextSnapshot { context = pc.context, map = new List<int>() };
                    for (int i = 0; i < GameMenu.PadButtons.Length; i++) one.map.Add(pc.map != null && i < pc.map.Count && pc.map[i] >= 0 && pc.map[i] < GameMenu.PadButtons.Length ? pc.map[i] : i);
                    clean.pad.Add(one);
                }
            if (clean.pad.Count == 0) clean.pad = null;
        }
        return clean;
    }
    static List<KeybindProfile> CleanProfiles(List<KeybindProfile> profiles) {
        var list = new List<KeybindProfile>();
        if (profiles == null) return list;
        var ids = new HashSet<string>(StringComparer.Ordinal);
        foreach (var profile in profiles) {
            if (list.Count >= MaxProfiles) break;
            if (profile == null) continue;
            string device = CleanDevice(profile.device), name = CleanName(profile.name);
            if (device == null || name == null) continue;
            string id = profile.id;
            if (String.IsNullOrEmpty(id) || id.Length > 40 || id.Any(c => !(Char.IsLetterOrDigit(c) || c == '-' || c == '_')) || !ids.Add(id)) continue;
            var data = CleanSnapshot(profile.data,device);
            if (data == null) continue;
            list.Add(new KeybindProfile { id = id, name = name, device = device, saved_at = profile.saved_at ?? "", data = data });
        }
        return list;
    }
    internal static KeybindStoreData LoadStrict(string home) {
        string path = PathFor(home,false);
        if (!File.Exists(path)) return Empty();
        string text;
        try { text = Files.ReadOptional(path,MaxBytes); }
        catch (InvalidDataException) { throw; }
        catch (Exception e) { if (e is IOException || e is UnauthorizedAccessException || e is System.Security.SecurityException) throw new InvalidDataException("unreadable",e); throw; }
        if (text == null) return Empty();
        if (Encoding.UTF8.GetByteCount(text) > MaxBytes) throw new InvalidDataException("too_large");
        KeybindStoreData store;
        try { store = Files.Json.Deserialize<KeybindStoreData>(text); }
        catch (Exception e) { throw new InvalidDataException("bad_json",e); }
        if (store == null || store.schema != Schema) throw new InvalidDataException("bad_schema");
        store.profiles = CleanProfiles(store.profiles);
        if (store.my != null) {
            var clean = CleanSnapshot(store.my,Keyboard);
            var pads = CleanSnapshot(store.my,Gamepad);
            store.my = new KeybindSnapshot { keys = clean == null ? null : clean.keys, pad = pads == null ? null : pads.pad };
            if (store.my.keys == null && store.my.pad == null) store.my = null;
        }
        return store;
    }
    internal static KeybindStoreData LoadSafe(string home) {
        try { return LoadStrict(home); }
        catch (Exception e) {
            if (!(e is InvalidDataException || e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException)) throw;
            return Empty();
        }
    }
    static string Stamp() { return DateTime.UtcNow.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'",CultureInfo.InvariantCulture); }
    static void SaveStrict(string home,KeybindStoreData store) {
        string path = PathFor(home,true);
        store.schema = Schema;
        store.profiles = CleanProfiles(store.profiles);
        if (store.profiles.Count > MaxProfiles) throw new InvalidDataException("too_many_profiles");
        if (store.my != null) {
            var clean = CleanSnapshot(store.my,Keyboard);
            var pad = CleanSnapshot(store.my,Gamepad);
            store.my = new KeybindSnapshot { keys = clean == null ? null : clean.keys, pad = pad == null ? null : pad.pad };
            if (store.my.keys == null && store.my.pad == null) throw new InvalidDataException("empty_snapshot");
        }
        string json;
        try { json = Files.Json.Serialize(store); }
        catch (Exception e) { throw new InvalidDataException("too_large",e); }
        if (Encoding.UTF8.GetByteCount(json) > MaxBytes) throw new InvalidDataException("too_large");
        Files.WriteAtomic(path,json);
    }
    static string NewId(KeybindStoreData store) {
        for (int n = 0; n < 100; n++) {
            string id = Guid.NewGuid().ToString("N").Substring(0,12);
            if (!store.profiles.Any(p => p.id == id)) return id;
        }
        throw new InvalidOperationException("id");
    }
    internal static List<KeybindProfile> ProfilesFor(KeybindStoreData store,string device) {
        if (store == null || store.profiles == null) return new List<KeybindProfile>();
        return store.profiles.Where(p => p.device == device).ToList();
    }
    internal static KeybindProfile Find(KeybindStoreData store,string device,string id) {
        if (store == null || id == null) return null;
        return store.profiles.FirstOrDefault(p => p.device == device && p.id == id);
    }
    internal static KeybindProfile SaveProfile(string home,string device,string rawName,KeybindSnapshot snapshot) {
        device = CleanDevice(device);
        if (device == null) throw new ArgumentException("device");
        string name = CleanName(rawName);
        if (name == null) throw new InvalidDataException("bad_name");
        var clean = CleanSnapshot(snapshot,device);
        if (clean == null || (device == Keyboard ? clean.keys == null : clean.pad == null)) throw new InvalidDataException("bad_snapshot");
        lock (Sync) {
            var store = LoadStrict(home);
            string now = Stamp();
            var existing = store.profiles.FirstOrDefault(p => p.device == device && String.Equals(p.name,name,StringComparison.OrdinalIgnoreCase));
            if (existing == null) {
                if (store.profiles.Count(p => p.device == device) >= MaxProfiles || store.profiles.Count >= MaxProfiles) throw new InvalidOperationException("too_many_profiles");
                existing = new KeybindProfile { id = NewId(store), device = device, saved_at = now };
                store.profiles.Add(existing);
            }
            existing.name = name; existing.saved_at = now; existing.data = clean;
            SaveStrict(home,store);
            return existing;
        }
    }
    internal static bool DeleteProfile(string home,string device,string id) {
        device = CleanDevice(device);
        if (device == null || String.IsNullOrEmpty(id)) return false;
        lock (Sync) {
            var store = LoadStrict(home);
            int removed = store.profiles.RemoveAll(p => p.device == device && p.id == id);
            if (removed == 0) return false;
            SaveStrict(home,store);
            return true;
        }
    }
    internal static KeybindSnapshot SaveMy(string home,KeybindSnapshot snapshot) {
        var clean = CleanSnapshot(snapshot,null);
        if (clean == null || (clean.keys == null && clean.pad == null)) throw new InvalidDataException("bad_snapshot");
        lock (Sync) {
            var store = LoadStrict(home);
            store.my = clean; store.my_saved_at = Stamp();
            SaveStrict(home,store);
            return clean;
        }
    }
}

internal static class KeybindEditor {
    // --- snapshots ---
    internal static KeybindSnapshot SnapshotKeyboard(string overlay) {
        var snap = new KeybindSnapshot { keys = new List<KeyContextSnapshot>() };
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            var table = GameMenu.ReadContextKeys(overlay,context);
            var kc = new KeyContextSnapshot { context = GameMenu.Contexts[context], actions = new List<int>(), extras = new List<KeyExtraSnapshot>() };
            for (int a = 0; a < GameMenu.Actions.Length; a++) { kc.actions.Add(table[a][0]); kc.actions.Add(table[a][1]); }
            foreach (string name in Shell.ExtrasOf(context,true)) {
                var pair = GameMenu.ReadExtraKeys(overlay,context,name);
                kc.extras.Add(new KeyExtraSnapshot { name = name, first = pair[0], second = pair[1] });
            }
            snap.keys.Add(kc);
        }
        return snap;
    }
    internal static KeybindSnapshot SnapshotGamepad(string overlay) {
        var snap = new KeybindSnapshot { pad = new List<PadContextSnapshot>() };
        for (int context = 0; context < GameMenu.PadContexts; context++) {
            var map = GameMenu.ReadPad(overlay,context);
            var one = new PadContextSnapshot { context = GameMenu.Contexts[context], map = new List<int>() };
            for (int i = 0; i < GameMenu.PadButtons.Length; i++) one.map.Add(i < map.Length ? map[i] : i);
            snap.pad.Add(one);
        }
        return snap;
    }
    internal static KeybindSnapshot SnapshotFull(string overlay) {
        var keys = SnapshotKeyboard(overlay);
        var pad = SnapshotGamepad(overlay);
        return new KeybindSnapshot { keys = keys.keys, pad = pad.pad };
    }
    static int[][] ActionsOf(KeyContextSnapshot kc) {
        var table = new int[GameMenu.Actions.Length][];
        for (int a = 0; a < table.Length; a++) {
            table[a] = new int[2];
            if (kc != null && kc.actions != null) for (int s = 0; s < 2; s++) {
                int at = a * 2 + s;
                if (at < kc.actions.Count && kc.actions[at] >= 0 && kc.actions[at] <= 0xFF) table[a][s] = kc.actions[at];
            }
        }
        return table;
    }
    static int[] PairOf(KeyContextSnapshot kc,string name,int[] fallback) {
        if (kc != null && kc.extras != null)
            foreach (var extra in kc.extras)
                if (extra != null && extra.name == name) return new[]{ extra.first >= 0 && extra.first <= 0xFF ? extra.first : 0, extra.second >= 0 && extra.second <= 0xFF ? extra.second : 0 };
        return new[]{ fallback[0], fallback[1] };
    }
    internal static string ApplySnapshotKeyboard(string overlay,KeybindSnapshot snap) {
        string text = overlay ?? "";
        if (snap == null || snap.keys == null) return text;
        foreach (var kc in snap.keys) {
            if (kc == null) continue;
            int context = Array.IndexOf(GameMenu.Contexts,kc.context);
            if (context < 0) continue;
            var keys = ActionsOf(kc);
            int[][] yaw = context == GameMenu.Aircraft ? new[]{ PairOf(kc,GameMenu.YawExtras[0],GameMenu.YawDefaults()[0]), PairOf(kc,GameMenu.YawExtras[1],GameMenu.YawDefaults()[1]) } : null;
            text = GameMenu.WithContextKeys(text,keys,context,yaw);
            foreach (string name in Shell.ExtrasOf(context,true)) {
                bool found = kc.extras != null && kc.extras.Any(e => e != null && e.name == name);
                if (!found) continue;
                var pair = PairOf(kc,name,new[]{0,0});
                text = GameMenu.WithSectionField(text,GameMenu.ContextSection(context),name,GameMenu.ExtraKeysValue(pair));
            }
        }
        return text;
    }
    internal static string ApplySnapshotGamepad(string overlay,KeybindSnapshot snap) {
        string text = overlay ?? "";
        if (snap == null || snap.pad == null) return text;
        foreach (var pc in snap.pad) {
            if (pc == null) continue;
            int context = Array.IndexOf(GameMenu.Contexts,pc.context);
            if (context < 0 || context >= GameMenu.PadContexts) continue;
            var map = new int[GameMenu.PadButtons.Length];
            for (int i = 0; i < map.Length; i++) map[i] = pc.map != null && i < pc.map.Count && pc.map[i] >= 0 && pc.map[i] < map.Length ? pc.map[i] : i;
            text = GameMenu.WithPad(text,map,context);
        }
        return text;
    }
    internal static string ApplySnapshotFull(string overlay,KeybindSnapshot snap) {
        return ApplySnapshotGamepad(ApplySnapshotKeyboard(overlay,snap),snap);
    }
    static bool SameList(List<int> a,List<int> b) {
        if (a == null || b == null || a.Count != b.Count) return false;
        for (int i = 0; i < a.Count; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static bool SameExtras(List<KeyExtraSnapshot> a,List<KeyExtraSnapshot> b) {
        if (a == null || b == null || a.Count != b.Count) return false;
        foreach (var one in a) {
            var other = b.FirstOrDefault(x => x != null && x.name == one.name);
            if (other == null || other.first != one.first || other.second != one.second) return false;
        }
        return true;
    }
    internal static bool MatchesKeyboard(string overlay,KeybindSnapshot snap) {
        if (snap == null || snap.keys == null) return false;
        var now = SnapshotKeyboard(overlay);
        if (now.keys.Count != snap.keys.Count) return false;
        foreach (var want in snap.keys) {
            var cur = now.keys.FirstOrDefault(k => k.context == want.context);
            if (cur == null || !SameList(cur.actions,want.actions) || !SameExtras(cur.extras,want.extras)) return false;
        }
        return true;
    }
    internal static bool MatchesGamepad(string overlay,KeybindSnapshot snap) {
        if (snap == null || snap.pad == null) return false;
        var now = SnapshotGamepad(overlay);
        if (now.pad.Count != snap.pad.Count) return false;
        foreach (var want in snap.pad) {
            var cur = now.pad.FirstOrDefault(k => k.context == want.context);
            if (cur == null || !SameList(cur.map,want.map)) return false;
        }
        return true;
    }
    internal static bool MatchesFull(string overlay,KeybindSnapshot snap) {
        return snap != null && (snap.keys == null || MatchesKeyboard(overlay,snap)) && (snap.pad == null || MatchesGamepad(overlay,snap));
    }

    // --- editing ---
    internal static string RefuseKey(int vk,int panelKey,int cycleKey) {
        if (vk == 0) return null;
        if (vk == cycleKey && cycleKey != 0) return "panel";
        return GameMenu.Reserved(vk,panelKey);
    }
    internal static string AssignAction(string overlay,int context,int action,int slot,int vk) {
        if (context < 0 || context >= GameMenu.Contexts.Length || action < 0 || action >= GameMenu.Actions.Length || slot < 0 || slot > 1) return overlay ?? "";
        string text = overlay ?? "";
        var keys = GameMenu.ReadContextKeys(text,context);
        int old = keys[action][slot];
        if (vk == 0) {
            keys[action][slot] = 0;
            return GameMenu.WithContextKeys(text,keys,context,context == GameMenu.Aircraft ? GameMenu.YawKeys(text) : null);
        }
        text = Shell.WithKeySwapped(text,context,null,vk,old);
        GameMenu.Bind(keys,action,slot,vk);
        return GameMenu.WithContextKeys(text,keys,context,context == GameMenu.Aircraft ? GameMenu.YawKeys(text) : null);
    }
    internal static string AssignExtra(string overlay,int context,string name,int slot,int vk) {
        if (context < 0 || context >= GameMenu.Contexts.Length || slot < 0 || slot > 1 || !Shell.ExtrasOf(context,true).Contains(name)) return overlay ?? "";
        string text = overlay ?? "";
        if (vk == 0) {
            var cleared = GameMenu.ReadExtraKeys(text,context,name);
            cleared[slot] = 0;
            return GameMenu.WithSectionField(text,GameMenu.ContextSection(context),name,GameMenu.ExtraKeysValue(cleared));
        }
        var keys = GameMenu.ReadContextKeys(text,context);
        int[][] padAfter;
        string after = Shell.WithExtraKey(text,context,name,slot,vk,keys,out padAfter);
        return GameMenu.WithContextKeys(after,padAfter,context);
    }
    internal static string ResetKeyboard(string overlay) {
        string text = overlay ?? "";
        var gone = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            foreach (string name in Shell.ExtrasOf(context,true)) gone.Add(GameMenu.ContextSection(context) + "." + name);
        text = GameMenu.WithoutFields(text,field => gone.Contains(field));
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            text = GameMenu.WithContextKeys(text,GameMenu.IndicaContext(context),context,context == GameMenu.Aircraft ? GameMenu.YawDefaults() : null);
        return GameMenu.WithSectionField(text,"keys","Walk","\"" + GameMenu.IndicaWalkKey + "\"");
    }
    internal static string ResetGamepad(string overlay) {
        string text = overlay ?? "";
        for (int context = 0; context < GameMenu.PadContexts; context++) text = GameMenu.WithPad(text,GameMenu.OwnPad(),context);
        return text;
    }
    internal static int[] PadDisplayed(string overlay,int padContext) {
        if (padContext < 0 || padContext >= GameMenu.PadContexts) padContext = 0;
        var map = GameMenu.ReadPad(overlay,padContext);
        var shown = new int[GameMenu.PadButtons.Length];
        for (int c = 0; c < shown.Length; c++) {
            shown[c] = c;
            if (map != null) for (int p = 0; p < map.Length && p < shown.Length; p++) if (map[p] == c) { shown[c] = p; break; }
        }
        return shown;
    }
    static int[] Permutation(int[] map) {
        int n = GameMenu.PadButtons.Length;
        var a2p = new int[n];
        for (int i = 0; i < n; i++) a2p[i] = -1;
        for (int p = 0; p < n; p++) {
            int c = map != null && p < map.Length ? map[p] : p;
            if (c >= 0 && c < n && a2p[c] < 0) a2p[c] = p;
        }
        var used = new bool[n];
        for (int c = 0; c < n; c++) if (a2p[c] >= 0) used[a2p[c]] = true;
        for (int c = 0; c < n; c++) if (a2p[c] < 0) {
            for (int p = 0; p < n; p++) if (!used[p]) { a2p[c] = p; used[p] = true; break; }
        }
        return a2p;
    }
    internal static string ApplyPadSelection(string overlay,int padContext,int console,int physical) {
        if (padContext < 0 || padContext >= GameMenu.PadContexts) return overlay ?? "";
        int n = GameMenu.PadButtons.Length;
        if (console < 0 || console >= n || physical < 0 || physical >= n) return overlay ?? "";
        string text = overlay ?? "";
        var a2p = Permutation(GameMenu.ReadPad(text,padContext));
        int old = a2p[console];
        int other = Array.IndexOf(a2p,physical);
        if (other == console) return text;
        if (other >= 0) a2p[other] = old;
        a2p[console] = physical;
        var map = new int[n];
        for (int c = 0; c < n; c++) map[a2p[c]] = c;
        return GameMenu.WithPad(text,map,padContext);
    }

    // --- conflicts ---
    internal static List<BindConflict> KeyboardConflicts(string overlay,int context) {
        var found = new Dictionary<int,List<string>>();
        if (context < 0 || context >= GameMenu.Contexts.Length) return new List<BindConflict>();
        var keys = GameMenu.ReadContextKeys(overlay,context);
        for (int a = 0; a < GameMenu.Actions.Length; a++)
            for (int s = 0; s < 2; s++) Add(found,keys[a][s],GameMenu.Actions[a]);
        foreach (string name in Shell.ExtrasOf(context,true)) {
            var pair = GameMenu.ReadExtraKeys(overlay,context,name);
            Add(found,pair[0],name); Add(found,pair[1],name);
        }
        var list = new List<BindConflict>();
        foreach (var pair in found.Where(p => p.Value.Count > 1).OrderBy(p => p.Key))
            { var c = new BindConflict { Vk = pair.Key, KeyLabel = GameMenu.KeyLabel("en",pair.Key) }; c.Names.AddRange(pair.Value); list.Add(c); }
        return list;
    }
    static void Add(Dictionary<int,List<string>> found,int vk,string name) {
        if (vk == 0) return;
        List<string> names;
        if (!found.TryGetValue(vk,out names)) found[vk] = names = new List<string>();
        if (!names.Contains(name)) names.Add(name);
    }
    internal static List<BindConflict> PadConflicts(string overlay,int padContext) {
        var list = new List<BindConflict>();
        if (padContext < 0 || padContext >= GameMenu.PadContexts) return list;
        var shown = PadDisplayed(overlay,padContext);
        var byPhysical = Enumerable.Range(0,shown.Length).GroupBy(i => shown[i]).Where(g => g.Count() > 1).OrderBy(g => g.Key);
        foreach (var group in byPhysical) {
            var c = new BindConflict { Physical = group.Key, Pad = true, KeyLabel = GameMenu.Actions[group.Key] };
            c.Names.AddRange(group.Select(i => GameMenu.Actions[i]));
            list.Add(c);
        }
        return list;
    }
}
}
