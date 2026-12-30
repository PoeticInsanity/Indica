// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text;

namespace Coroq {
internal sealed partial class Shell {
    sealed class MenuScene {
        internal string Name, Card, Panel;
        internal bool OwnWait, TrueKeys;
        internal Dictionary<string,object> Graphics;
        internal readonly List<string> Order = new List<string>();
        internal readonly HashSet<string> Listed = new HashSet<string>();
        internal readonly Dictionary<string,Dictionary<string,object>> Rows = new Dictionary<string,Dictionary<string,object>>();
        internal Dictionary<string,object> Hidden;
    }

    sealed class Replayed {
        readonly Dictionary<string,string> own;
        readonly HashSet<string> met = new HashSet<string>();
        readonly List<string> wrong = new List<string>();
        internal int Count;
        internal Replayed(Dictionary<string,string> own) { this.own = own; }
        internal bool Own(string id,string what) {
            foreach (string known in new[]{id,id.Substring(0,id.IndexOf('.') + 1) + "*"}) {
                string key = known + ": " + what;
                if (own.ContainsKey(key)) { met.Add(key); return true; }
            }
            return false;
        }
        internal void Say(string where,string id,string what,string menu,string here) {
            if (!Own(id,what)) wrong.Add(where + ", " + id + ": " + what + ": F10 " + (menu ?? "nothing") + ", here " + (here ?? "nothing"));
        }
        internal void Same(string where,string id,string what,string menu,string here) {
            Count++;
            if (SyncPlain(menu) != SyncPlain(here)) Say(where,id,what,menu,here);
        }
        internal void End(string name) {
            foreach (string stale in own.Keys.Where(k => !met.Contains(k))) wrong.Add("no longer needed: " + stale);
            foreach (string line in wrong) Console.WriteLine(name + ": " + line.Replace("\n"," / "));
            SyncNeeds(wrong.Count == 0,name + ": " + wrong.Count + " differences, the first: " + wrong.FirstOrDefault());
        }
    }

    static string SyncResource(string name) {
        using (var r = new StreamReader(Assembly.GetExecutingAssembly().GetManifestResourceStream(name),Encoding.UTF8)) return r.ReadToEnd();
    }
    static T SyncCase<T>(string name) { return Files.Json.Deserialize<T>(SyncResource(name)); }
    static string SyncPlain(string text) { return text == null ? null : text.Replace('\u00A0',' ').Replace('\u202F',' '); }
    static string[] SyncDrawn(string id,string[] labels,string code) {
        if (id == "audio.device") return labels.Take(1).ToArray();
        return id != "language" || code == "zh-CN" ? labels : labels.Select(l => l == "\u7B80\u4F53\u4E2D\u6587" ? "Chinese (Simplified)" : l).ToArray();
    }
    static string SyncHash(string text) {
        uint sum = 0x811C9DC5;
        foreach (byte b in Encoding.UTF8.GetBytes(SyncPlain(text) ?? "")) sum = unchecked((sum ^ b) * 0x01000193);
        return ((sum >> 16) ^ (sum & 0xFFFF)).ToString("x4",CultureInfo.InvariantCulture);
    }

    static List<MenuScene> SyncScenes(List<Dictionary<string,object>> read) {
        var scenes = new List<MenuScene>();
        foreach (var said in read) {
            var scene = new MenuScene { Name = (string)said["scene"], Card = (string)said["card"], Panel = (string)said["panel"], Graphics = (Dictionary<string,object>)said["graphics"],
                Hidden = (Dictionary<string,object>)said["hidden"], OwnWait = Object.Equals(said.Get("own_wait"),true),
                TrueKeys = Object.Equals(said.Get("truekeys"),true) };
            var gone = new HashSet<string>(MenuMap.List(said["gone"]));
            if (scenes.Count > 0) foreach (string id in scenes[0].Order.Where(id => !gone.Contains(id))) { scene.Order.Add(id); scene.Rows[id] = scenes[0].Rows[id]; }
            foreach (Dictionary<string,object> row in (ArrayList)said["rows"]) {
                string id = (string)row["id"];
                if (!scene.Rows.ContainsKey(id)) scene.Order.Add(id);
                scene.Rows[id] = row; scene.Listed.Add(id);
            }
            scenes.Add(scene);
        }
        return scenes;
    }

    static readonly Dictionary<string,object[]> SyncCards = new Dictionary<string,object[]> {
        {"rtx50",new object[]{"NVIDIA GeForce RTX 5060 Ti",0x10DE}}, {"rtx40",new object[]{"NVIDIA GeForce RTX 4060",0x10DE}}, {"rtx30",new object[]{"NVIDIA GeForce RTX 3070",0x10DE}},
        {"rtx20",new object[]{"NVIDIA GeForce RTX 2080",0x10DE}}, {"nvidia",new object[]{"NVIDIA GeForce GTX 1080",0x10DE}}, {"amd",new object[]{"AMD Radeon RX 7600",0x1002}},
        {"intel",new object[]{"Intel(R) Arc(TM) A770 Graphics",0x8086}} };
    const long SyncGib = 8;

    static readonly Dictionary<string,object> SyncAlone = new Dictionary<string,object> { {"audio.volume",100}, {"console_request","series-x"}, {"display.wide_ui","edges"} };
    static Dictionary<string,object> SyncMeaning(Dictionary<string,object> written) {
        var g = GraphicsSettings.Of(written);
        var keys = (Dictionary<string,object>)MenuMap.Contract["keys"];
        var means = new Dictionary<string,object>();
        foreach (string key in MenuMap.Keys.Where(k => k != "frame_generation_multiplier"))
            means[key] = g.Held(key) ?? (key.StartsWith("sharpen_",StringComparison.Ordinal) ? g.Held("sharpen") : SyncAlone.Get(key) ?? ((Dictionary<string,object>)keys[key]).Get("default"));
        foreach (var s in GameMenu.Settings.Where(s => GameMenu.InTitle(s.Key))) means[MenuMap.TitlePrefix + s.Key] = g.TitleChoice(s.Key,s.Choices);
        if (g.DlssMode != "custom") means.Remove("render_scale");
        if (written.Get("dlss_mode") == null) means["dlss_mode"] = "advised";
        return means;
    }
    static string SyncWord(string value) {
        value = value.Trim();
        if (value.StartsWith("[",StringComparison.Ordinal)) value = value.Trim('[',']');
        if (value.IndexOf(',') >= 0) return String.Join(",",value.Split(',').Select(SyncWord).Where(v => v.Length > 0).OrderBy(v => v,StringComparer.Ordinal));
        value = value.Trim().Trim('"');
        double n;
        return Double.TryParse(value,NumberStyles.Float,CultureInfo.InvariantCulture,out n) ? CliSettings.Figure(n) : value;
    }
    static Dictionary<string,object> SyncPanelMeaning(string text,Dictionary<string,object> rest) {
        var found = rest.ToDictionary(p => p.Key,p => (object)SyncWord(Convert.ToString(p.Value,CultureInfo.InvariantCulture)));
        string at = "";
        foreach (string raw in (text ?? "").Split('\n')) {
            string line = raw.Split('#')[0].Trim();
            int eq = line.IndexOf('=');
            if (line.StartsWith("[",StringComparison.Ordinal) && line.EndsWith("]",StringComparison.Ordinal)) at = line.Substring(1,line.Length - 2).Trim();
            else if (eq > 0) found[at + "." + line.Substring(0,eq).Trim()] = SyncWord(line.Substring(eq + 1));
        }
        foreach (string key in CameraKinds.SelectMany(k => k).Select(k => "mouse." + k + "_camera").Where(k => !found.ContainsKey(k))) found[key] = found.Get("mouse.vehicle_camera");
        if (!found.ContainsKey("keys.native.enabled")) found["keys.native.enabled"] = "false";
        return found;
    }
    static string SyncSaid(object value) { return value == null ? "nothing" : Convert.ToString(value,CultureInfo.InvariantCulture); }
    static string SyncDiffers(Dictionary<string,object> menu,Dictionary<string,object> here) {
        var keys = menu.Keys.Union(here.Keys).Where(k => !GraphicsSettings.SameValue(menu.Get(k),here.Get(k))).OrderBy(k => k,StringComparer.Ordinal);
        string differs = String.Join(", ",keys.Select(k => k + " " + SyncSaid(menu.Get(k)) + "/" + SyncSaid(here.Get(k))));
        return differs.Length == 0 ? null : differs;
    }

    static Dictionary<string,object> SyncWritten(Dictionary<string,object> flat,object wrote) {
        var after = new Dictionary<string,object>(flat);
        foreach (var pair in (Dictionary<string,object>)wrote) {
            if (pair.Key == "-") foreach (string gone in (ArrayList)pair.Value) after.Remove(gone); else after[pair.Key] = pair.Value;
        }
        return after;
    }
    static string SyncPanelWritten(string text,object wrote) {
        foreach (var pair in (Dictionary<string,object>)wrote) {
            if (pair.Key == "-") { var gone = MenuMap.List(pair.Value); text = GameMenu.WithoutFields(text,name => gone.Contains(name)); continue; }
            int dot = pair.Key.LastIndexOf('.');
            string value = Convert.ToString(pair.Value,CultureInfo.InvariantCulture);
            double n;
            bool plain = value == "true" || value == "false" || value.StartsWith("[",StringComparison.Ordinal) || Double.TryParse(value,NumberStyles.Float,CultureInfo.InvariantCulture,out n);
            text = GameMenu.WithSectionField(text,pair.Key.Substring(0,dot),pair.Key.Substring(dot + 1),plain ? value : Quoted(value));
        }
        return text;
    }

    const string SyncHere = "case-settings-launcher.json", SyncHereOut = "COROQ_TEST_SETTINGS_LAUNCHER";
    Dictionary<string,object> syncGraphics; string syncPanel;
    static Dictionary<string,object> SyncFields(Dictionary<string,object> graphics) {
        return GraphicsSettings.Flat(graphics).Where(p => !p.Key.StartsWith("updated_",StringComparison.Ordinal)).ToDictionary(p => p.Key,p => p.Value);
    }
    string SyncChosen(MenuScene scene,string id,int k,Dictionary<string,object> menu) {
        var before = SyncFields(scene.Graphics); var here = SyncFields(syncGraphics);
        if (syncPanel == scene.Panel && SyncDiffers(SyncFields(menu),here) == null) return null;
        var put = new Dictionary<string,object>();
        foreach (var p in here.Where(p => !before.ContainsKey(p.Key) || !GraphicsSettings.SameValue(before[p.Key],p.Value)).OrderBy(p => p.Key,StringComparer.Ordinal)) put[p.Key] = p.Value;
        var gone = before.Keys.Where(key => !here.ContainsKey(key)).OrderBy(key => key,StringComparer.Ordinal).ToArray();
        if (gone.Length > 0) put["-"] = gone;
        var said = new Dictionary<string,object> { {"scene",scene.Name}, {"id",id}, {"choice",k}, {"graphics",put} };
        if (syncPanel != scene.Panel) said["panel"] = syncPanel;
        return Files.Json.Serialize(said);
    }
    static void SyncHereChecks(List<string> chosen) {
        string wrote = "[\n" + String.Join(",\n",chosen.Where(line => line != null)) + "\n]\n", file = Environment.GetEnvironmentVariable(SyncHereOut);
        if (String.IsNullOrEmpty(file)) SyncNeeds(wrote == SyncResource(SyncHere).Replace("\r",""),"what the launcher writes is no longer what the engine's tests read. With " + SyncHereOut
            + " set to the path of launcher/src/launcher/testdata/" + SyncHere + " this suite writes it again; then run the engine's tests of the settings.");
        else File.WriteAllText(file,wrote);
    }

    RowsNow SyncPut(Dictionary<string,object> graphics,string panel) {
        demoGraphics = GraphicsSettings.Of(graphics); demoMouse = panel;
        demoNativeEnabled = GameMenu.ReadNativeEnabled(panel);
        demoKeys = GameMenu.ReadKeys(panel); demoPad = GameMenu.ReadPad(panel); demoKey = OverlayKey.Read(panel); demoCycle = OverlayKey.F9;
        current.console = sessionConsole;
        prefs.language = graphics.Get("language") as string ?? "en";
        var n = RowsFor(current);
        consoleValues = null;
        return n;
    }
    Dictionary<string,object> SyncPicked(Dictionary<string,object> graphics,string panel,string id,Action<SettingRow> act,Dictionary<string,object> rest,out Dictionary<string,object> panelAfter) {
        var row = MakeRow(id,SyncPut(graphics,panel));
        var keys = demoKeys; var pad = demoPad; int key = demoKey; string speaks = prefs.language; var words = locale;
        act(row);
        string text = demoMouse;
        if (demoKeys != keys && id != "keys.layout") text = GameMenu.WithKeys(text,demoKeys);
        if (demoPad != pad) text = GameMenu.WithPad(text,demoPad);
        if (demoKey != key) text = OverlayKey.Merge(text,demoKey);
        if (demoCycle != OverlayKey.F9) text = OverlayKey.MergeField(text,"cycle_key","\"" + OverlayKey.CycleName(demoCycle) + "\"");
        if (prefs.language != speaks) { demoGraphics.Language = prefs.language; locale = words; }
        if (demoNativeEnabled != GameMenu.ReadNativeEnabled(text)) text = GameMenu.WithSectionField(text,"keys.native","enabled",demoNativeEnabled ? "true" : "false");
        panelAfter = SyncPanelMeaning(text,rest);
        syncGraphics = demoGraphics.Written(); syncPanel = text;
        return SyncMeaning(syncGraphics);
    }

    void SyncWrites(MenuScene scene,string id,Dictionary<string,object> menu,Dictionary<string,object> rest,Replayed told,List<string> chosen) {
        var writes = menu.Get("writes") as ArrayList;
        if (writes == null || !scene.Listed.Contains(id) || told.Own(id,"writes")) return;
        var flat = GraphicsSettings.Flat(scene.Graphics);
        var choices = MenuMap.List(menu["choices"]);
        var reset = menu.Get("reset") as ArrayList;
        Dictionary<string,object> panel;
        var resetTo = reset == null ? null : SyncMeaning(GraphicsSettings.Nested(SyncWritten(flat,reset[0])));
        var resetPanel = reset == null ? null : SyncPanelMeaning(SyncPanelWritten(scene.Panel,reset[1]),rest);
        for (int k = 0; k < choices.Length; k++) {
            var wrote = writes[k] as ArrayList;
            if (wrote == null) continue;
            string where = scene.Name + ", " + choices[k];
            var row = MakeRow(id,SyncPut(scene.Graphics,scene.Panel));
            var labels = SyncDrawn(id,row.Labels,"en");
            int at = Array.FindIndex(labels,l => SyncPlain(l) == SyncPlain(choices[k]));
            if (at < 0) { told.Say(where,id,"choice",choices[k],String.Join(", ",labels)); continue; }
            var after = GraphicsSettings.Nested(SyncWritten(flat,wrote[0]));
            string text = SyncPanelWritten(scene.Panel,wrote[1]);
            int other = row.At == at ? Enumerable.Range(0,choices.Length).Where(o => o != k && writes[o] != null).DefaultIfEmpty(-1).First() : -1;
            int elsewhere = other < 0 ? -1 : Array.FindIndex(labels,l => SyncPlain(l) == SyncPlain(choices[other]));
            var mine = SyncPicked(scene.Graphics,scene.Panel,id,r => {
                if (r.At == at && elsewhere >= 0) { r.Pick(elsewhere); r = MakeRow(id,RowsFor(current)); }
                if (r.At != at) r.Pick(at);
            },rest,out panel);
            chosen.Add(SyncChosen(scene,id,k,after));
            told.Same(where,id,"written",null,SyncDiffers(SyncMeaning(after),mine) ?? SyncDiffers(SyncPanelMeaning(text,rest),panel));
            // keys.layout writes preset-owned fields whose values can equal
            // panel_at_rest (Indica on a sparse legacy overlay), so the net
            // F10 diff omits them; check the launcher's actual written text.
            var seen = MakeRow(id,SyncPut(after,id == "keys.layout" ? syncPanel : text));
            told.Same(where,id,"read",choices[k],seen == null ? "hidden" : SyncDrawn(id,new[]{seen.Value},"en")[0]);
            if (seen == null || resetTo == null && menu.Get("rest") == null) continue;
            if (id == "keys.layout" && seen.Rest != row.Rest) continue;
            bool offered = false;
            var back = SyncPicked(after,text,id,r => { offered = r.Resets; if (offered) r.Reset(); },rest,out panel);
            if (!offered && id == "upscaler_mode") continue;
            var want = resetTo ?? SyncMeaning(scene.Graphics); var wantPanel = resetPanel ?? SyncPanelMeaning(scene.Panel,rest);
            told.Same(where,id,"reset",null,SyncDiffers(want,back) ?? SyncDiffers(wantPanel,panel));
        }
    }

    void SyncRow(MenuScene scene,string id,int language,RowsNow n,Dictionary<string,object> menu,Replayed told) {
        string where = scene.Name + " (" + Locale.Codes[language] + ")";
        Func<string,string> hash = name => ((string)menu[name]).Split(' ')[language];
        var row = MakeRow(id,n);
        if (row == null) { if (language == 0) told.Say(where,id,"shown","shown","hidden"); return; }
        bool english = Locale.Codes[language] == "en";
        Action<string,string,string> text = (what,name,here) => {
            told.Count++;
            string known = menu.ContainsKey(name) ? hash(name) : SyncHash(name == "why" ? "" : null);
            if (known != SyncHash(here)) told.Say(where,id,what,known,"\"" + here + "\"");
        };
        text("label","labels",row.Label);
        text("help","helps",row.Help ?? "");
        string why = String.Join("\n",new[]{row.Lock ?? ""}.Concat((row.Off ?? new string[0]).Where(o => !String.IsNullOrEmpty(o))));
        text("refused","why",why);
        if (menu.ContainsKey("names")) text("names","names",String.Join("\n",SyncDrawn(id,row.Labels,Locale.Codes[language])));
        if (!english) return;
        string when = (string)menu["when"];
        if (row.Kind != RowKind.Act) told.Same(where,id,"when",when == "none" ? null : when,row.When);
        if (!menu.ContainsKey("choices")) return;
        var choices = MenuMap.List(menu["choices"]);
        told.Same(where,id,"now",menu.Get("now") == null ? menu.Get("other") as string : choices[Convert.ToInt32(menu["now"],CultureInfo.InvariantCulture)],row.Value);
        if (menu.Get("rest") != null && row.Rest >= 0) told.Same(where,id,"rest",choices[Convert.ToInt32(menu["rest"],CultureInfo.InvariantCulture)],row.Labels[row.Rest]);
    }

    void SyncHidden(MenuScene scene,int language,RowsNow n,HashSet<string> menu,Replayed told) {
        string where = scene.Name + " (" + Locale.Codes[language] + ")";
        foreach (string id in MenuMap.Needs.Keys.Where(menu.Contains)) {
            var said = scene.Hidden.Get(id) as ArrayList;
            var row = MakeRow(id,n) == null ? HiddenRow(id,n) : null;
            string here = row == null ? null : row.Notes[0];
            told.Count++;
            if (said == null ? here != null : here == null || ((string)said[1]).Split(' ')[language] != SyncHash(here)) told.Say(where,id,"hidden by",said == null ? null : (string)said[0],here);
        }
    }

    const string SyncListed = "F10 grays out what the card cannot make, the launcher leaves it out and says why under the row",
        SyncSigns = "F10 has the signs of Chinese in that language alone, and names it in the player's words in the others",
        SyncAtRest = "no game runs in the tests: F10 reads its own options and its window there", SyncInGame = "of a game under way only";
    static readonly Dictionary<string,string> SyncOwn = new Dictionary<string,string> {
        {"frame_generation: names",SyncListed}, {"frame_generation: refused",SyncListed}, {"scaling_mode: now",SyncAtRest}, {"display.mode: now",SyncAtRest},
        {"overlay.shown: shown",SyncInGame}, {"overlay.limiter: shown",SyncInGame}, {"language: names",SyncSigns} };

    static void SettingsReplayChecks(string home) {
        var keyboard = GameMenu.KeyOnThisKeyboard;
        var wrong = new List<string>(); var chosen = new List<string>();
        GameMenu.KeyOnThisKeyboard = scan => 0; RoomForTests = true;
        try {
            foreach (var part in new Action[]{() => SyncSizesChecks(home),() => SyncPresetsChecks(home),() => SyncRowsChecks(home,chosen),() => SyncHereChecks(chosen)})
                try { part(); } catch (InvalidOperationException e) { wrong.Add(e.Message); }
        } finally { GameMenu.KeyOnThisKeyboard = keyboard; LowLatency.OwnWaitForTests = null; TrueKeys.ForTests = null; RoomForTests = false; }
        if (wrong.Count > 0) throw new InvalidOperationException(String.Join(Environment.NewLine,wrong));
    }

    static void SyncRowsChecks(string home,List<string> chosen) {
        var clock = Stopwatch.StartNew();
        var read = SyncCase<List<Dictionary<string,object>>>("case-settings-rows.json");
        var rest = (Dictionary<string,object>)read[0]["panel_at_rest"];
        var scenes = SyncScenes(read);
        var told = new Replayed(SyncOwn);
        var said = new Replayed(new Dictionary<string,string>());
        foreach (var key in (Dictionary<string,object>)read[0]["keys"]) {
            int vk = Int32.Parse(key.Key,CultureInfo.InvariantCulture);
            said.Same("keys",key.Key,"name",(string)key.Value,GameMenu.KeyName(vk));
            said.Same("keys",key.Key,"read",key.Key,GameMenu.ParseKey((string)key.Value).ToString(CultureInfo.InvariantCulture));
        }
        var fixedKeys = ((Dictionary<string,object>)read[0]["keys"]).Keys.Select(k => Int32.Parse(k,CultureInfo.InvariantCulture)).Where(vk => vk < 0xBA).OrderBy(vk => vk).ToArray();
        for (int i = 0; i < Locale.Codes.Length; i++)
            said.Same("keys",Locale.Codes[i],"labels",((string)read[0]["key_labels"]).Split(' ')[i],SyncHash(String.Join("\n",fixedKeys.Select(vk => GameMenu.KeyLabel(Locale.Codes[i],vk)))));
        said.End("keys");

        var inMenu = new HashSet<string>(scenes.SelectMany(s => s.Rows.Keys));
        for (int i = 0; i < Locale.Codes.Length; i++) {
            var shell = SettingsWindow(home,Locale.Codes[i]);
            shell.RowsShown(MenuMap.Quick);
            shell.sliding = new ShownRow(); shell.cardOnly = true;
            shell.playing = true; shell.playGame = shell.current;
            shell.displays = new List<Display> { SyncScreen(new[]{3440,1440},new int[0][]) };
            foreach (var scene in scenes) {
                var card = SyncCards[scene.Card];
                shell.sessionConsole = scene.Graphics.Get("console_request") as string ?? "series-x";
                shell.CardIs((string)card[0],(int)card[1],SyncGib,null,null);
                shell.hardware.ram = 0;
                LowLatency.OwnWaitForTests = scene.OwnWait;
                TrueKeys.ForTests = scene.TrueKeys ? new TrueKeys() : null;
                var n = shell.SyncPut(scene.Graphics,scene.Panel);
                foreach (string id in scene.Order) shell.SyncRow(scene,id,i,n,scene.Rows[id],told);
                shell.SyncHidden(scene,i,n,inMenu,told);
                if (Locale.Codes[i] != "en") continue;
                foreach (var part in MenuMap.Pages.SelectMany(p => p.Parts).Where(p => !p.LauncherOnly))
                    foreach (string id in MenuMap.RowsOf(part).Where(id => !scene.Rows.ContainsKey(id) && !part.Launcher.Contains(id)))
                        if (shell.MakeRow(id,n) != null) told.Say(scene.Name,id,"hidden","hidden","shown");
                foreach (string id in scene.Order.Where(id => shell.MakeRow(id,n) != null)) shell.SyncWrites(scene,id,scene.Rows[id],rest,told,chosen);
            }
        }
        told.End("rows");
        Console.WriteLine(SyncSuite + ": " + scenes.Count + " scenes of the menu in the game, " + told.Count + " comparisons in " + Locale.Codes.Length + " languages, " + said.Count + " of the keys, in "
            + (clock.ElapsedMilliseconds / 1000.0).ToString("0.0",CultureInfo.InvariantCulture) + " s");
    }
}
}
