// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;

namespace Coroq {
internal sealed partial class Shell {
    static void HoverOver(FrameworkElement on) { on.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice,Environment.TickCount) { RoutedEvent = Mouse.MouseEnterEvent }); }
    static Button ButtonIn(DependencyObject node,string name) { return node == null ? null : Logical(node).OfType<Button>().FirstOrDefault(b => NameOf(b) == name); }
    static void ClickOn(Button button) { button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); }

    internal static void SettingsHelpChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, help: " + what); };
        int texts = 0;
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            shell.demoGraphics.Upscaler = "dlss"; shell.demoGraphics.DlssMode = "quality";
            shell.RowsShown("graphics");
            Func<List<string>> said = () => LogicalTexts(shell.pane.Help).ToList();
            Func<string,FrameworkElement> host = id => shell.pane.Rows[id].View.Host;
            need(said()[0] == shell.pane.Parts[0].Models[0].Label && shell.pane.Rows[shell.pane.Parts[0].Models[0].Id].View.Selected,code + ": it starts on the first row (" + said()[0] + ")");
            HoverOver(host("upscaler_mode"));
            var mode = shell.pane.Rows["upscaler_mode"].Now;
            need(said()[0] == mode.Label && shell.pane.Rows["upscaler_mode"].View.Selected && !shell.pane.Rows["upscaler"].View.Selected,code + ": it follows the pointer (" + said()[0] + ")");
            need(mode.Facts.Count >= 5 && mode.Facts.All(f => said().Contains(f[0]) && said().Contains(f[1])) && mode.Facts.Count(f => f[2] != null) == 1,
                code + ": the size of each mode, the one in force marked (" + String.Join(" | ",mode.Facts.Select(f => f[0] + " " + f[1])) + ")");
            need(said().Contains(shell.M("menu.when.pause")),code + ": when the mode applies");
            need(said().Contains(shell.T("settingsMeasured")),code + ": the rates measured with these settings");
            HoverOver(host("anisotropic_filtering"));
            need(said().Contains(shell.M("menu.when.launch")) || said().Contains(shell.M("menu.when.live")),code + ": when the filtering applies");
            need(!said().Contains(shell.T("settingsMeasured")),code + ": no rate beside a setting the benchmark does not record");
            HoverOver(host("shadow_quality"));
            var members = MenuMap.Together["shadow_quality"][0].Value.Keys.Select(k => GameMenu.Label(GameMenu.Find(k),code,false)).ToList();
            need(members.All(said().Contains),code + ": the settings a level sets (" + String.Join(" | ",said()) + ")");
            var fold = shell.pane.Parts.First(p => p.Part.Id == "memory");
            HoverOver(fold.Head);
            need(said().SequenceEqual(new[]{shell.M(fold.Part.Label),shell.M("menu.flag.support"),shell.M(fold.Part.Label + ".help")}),code + ": a fold says what it holds (" + String.Join(" | ",said()) + ")");

            foreach (var page in MenuMap.Pages) {
                shell.RowsShown(page.Id);
                foreach (var row in shell.pane.Rows.Values.ToList()) {
                    shell.PickSetting(row.Id);
                    var now = said();
                    need(now.Count > 0 && now[0] == row.Now.Label,code + ": " + row.Id + ": its name first (" + now.FirstOrDefault() + ")");
                    need(now.All(t => t.IndexOf('{') < 0 && !t.StartsWith("menu.",StringComparison.Ordinal) && !t.StartsWith("panel.",StringComparison.Ordinal)),code + ": " + row.Id + ": whole texts (" + String.Join(" | ",now) + ")");
                    need(row.Now.Lock == null || now.Contains(row.Now.Lock),code + ": " + row.Id + ": why it cannot be changed");
                    need(now.Skip(1).All(t => t != row.Now.Label),code + ": " + row.Id + ": its name once");
                    texts++;
                }
            }
        }
        string was = Environment.GetEnvironmentVariable(AnisotropyVariable);
        try {
            Environment.SetEnvironmentVariable(AnisotropyVariable,"8");
            var shell = SettingsWindow(home,"en");
            var said = shell.RowSaid("anisotropic_filtering");
            var row = shell.pane.Rows["anisotropic_filtering"];
            need(!row.Now.Free && said.Contains(shell.ForcedBy(AnisotropyVariable)) && NameOf(row.View.Host).Contains(shell.ForcedBy(AnisotropyVariable)),"a variable that decides: shown, held, named (" + String.Join(" | ",said) + ")");
        } finally { Environment.SetEnvironmentVariable(AnisotropyVariable,was); }
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            Func<string,string,string,bool> held = (id,word,at) => {
                shell.demoGraphics.SetTitleChoice(id,word);
                var said = shell.RowSaid(id);
                return MenuMap.Held.ContainsKey(id) && said.Count > 0 && (at == null ? !said.Any(t => GameMenu.Find(id).Choices.Any(c => t == GameMenu.Format(shell.M("menu.held_at"),shell.ChoiceWords(c))))
                    : said.Contains(GameMenu.Format(shell.M("menu.held_at"),shell.ChoiceWords(at))));
            };
            need(held("rt_directional_shadows","ultra","low") && held("rt_directional_shadows","low",null) && held("rt_directional_shadows",null,null),code + ": a level the engine holds lower, said");
            need(held("tree_tessellation_enabled","on","off") && held("tree_tessellation_enabled","off",null),code + ": an option the engine keeps off, said");
            need(held("rt_local_shadows","ultra","low") && held("rt_local_shadows","medium","low") && held("rt_local_shadows","low",null) && held("rt_local_shadows",null,null),code + ": never above the game's own, said");
            Func<string,bool> asyncOff = word => {
                shell.demoGraphics.SetTitleChoice(AsyncCompute,word);
                return shell.RowSaid(AsyncCompute).Contains(GameMenu.Format(shell.M("menu.held_at"),shell.ChoiceWords("off")));
            };
            var capabilities = shell.demoCapabilities;
            shell.demoCapabilities = new Dictionary<string,object>(capabilities ?? new Dictionary<string,object>()) { {"async_compute",new Dictionary<string,object> { {"held_off",true} }} };
            need(asyncOff("on") && !asyncOff("off"),code + ": asynchronous compute the engine keeps off, said");
            shell.demoCapabilities["async_compute"] = new Dictionary<string,object> { {"held_off",false} };
            need(!asyncOff("on"),code + ": asynchronous compute in use, nothing said");
            shell.demoCapabilities["auto_in_use"] = new Dictionary<string,object> { {"zlib_cache_mb","768"}, {"recording_threads","8"}, {"rt_compact_prebuilt","off"} };
            Func<string,string,string,bool> here = (id,word,value) => {
                shell.demoGraphics.SetSwitch(id,word);
                bool told = shell.RowSaid(id).Contains(shell.T("autoHere",value));
                shell.demoGraphics.SetSwitch(id,"auto");
                return told;
            };
            string cacheHere = GameMenu.Format(shell.M("menu.sw.mb"),"768");
            need(here("zlib_cache_mb","auto",cacheHere) && here("recording_threads","auto","8") && here("rt_compact_prebuilt","auto",shell.M("off")),code + ": what Auto gives on this PC, said");
            need(!here("zlib_cache_mb","512",cacheHere) && !shell.RowSaid("copy_heap_mib").Any(t => t.StartsWith(shell.T("autoHere",""),StringComparison.Ordinal)),code + ": a value the player chose, or one the engine did not tell: nothing said");
            shell.demoCapabilities = capabilities;
            string lifted = MenuMap.Held["rt_directional_shadows"]["unless"], before = Environment.GetEnvironmentVariable(lifted);
            try {
                Environment.SetEnvironmentVariable(lifted,"1");
                need(held("rt_directional_shadows","ultra",null),code + ": lifted by its variable, nothing said");
            } finally { Environment.SetEnvironmentVariable(lifted,before); }
        }
        SettingsRateLabelChecks(home);
        Console.WriteLine("settingsPage: the help starts on the first row, follows the pointer, gives each mode's size, what a level sets, what a fold holds, the rates measured with rendered/base and displayed/generated labels; " + texts
            + " rows read in " + Locale.Codes.Length + " languages, a held one says why and one the engine holds lower says where");
    }
    static void SettingsRateLabelChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, rates: " + what); };
        foreach (string code in Locale.Codes) {
            var l = new Locale(code);
            foreach (string key in new[]{"settingsMeasuredRendered","settingsMeasuredDisplayed"}) {
                string value = l.T(key,"1 FPS");
                need(l.Strings.ContainsKey(key) && value.Contains("1 FPS") && !value.Contains("{") && !value.Contains("}") && !value.Contains("?"),code + ": " + key + " = " + value);
            }
            var shell = SettingsWindow(home,code);
            try {
                shell.demoGraphics.Upscaler = "dlss"; shell.demoGraphics.DlssMode = "quality"; shell.demoGraphics.FrameGeneration = "2x";
                shell.RowsShown("graphics"); shell.PickSetting("upscaler_mode");
                var texts = LogicalAll<TextBlock>(shell.pane.Help).Select(PerfTextOf).ToList();
                string rendered = shell.T("settingsMeasuredRendered",shell.T("perfFps",shell.RateWords(59.6)));
                string displayed = shell.T("settingsMeasuredDisplayed",shell.T("perfFps",shell.RateWords(118.3)));
                need(texts.Contains(shell.T("settingsMeasured")) && texts.Contains(rendered) && texts.Contains(displayed),
                    code + ": rendered/base and displayed/generated FPS are both named: " + String.Join(" | ",texts));
                shell.demoGraphics.FrameGeneration = "off";
                shell.RowsShown("graphics"); shell.PickSetting("upscaler_mode");
                texts = LogicalAll<TextBlock>(shell.pane.Help).Select(PerfTextOf).ToList();
                need(texts.Contains(rendered) && !texts.Contains(displayed),"without generation only the rendered/base rate is shown: " + String.Join(" | ",texts));
            } finally { shell.Close(); }
        }
        var narrow = SettingsWindow(home,"en");
        try {
            narrow.view = new Size(960,620);
            narrow.demoGraphics.Upscaler = "dlss"; narrow.demoGraphics.DlssMode = "quality"; narrow.demoGraphics.FrameGeneration = "2x";
            narrow.RowsShown("graphics");
            need(narrow.pane.Narrow,"the narrow settings layout is exercised");
            narrow.PickSetting("upscaler_mode");
            var texts = LogicalAll<TextBlock>(narrow.pane.Help).Select(PerfTextOf).ToList();
            string rendered = narrow.T("settingsMeasuredRendered",narrow.T("perfFps",narrow.RateWords(59.6)));
            string displayed = narrow.T("settingsMeasuredDisplayed",narrow.T("perfFps",narrow.RateWords(118.3)));
            need(texts.Contains(narrow.T("settingsMeasured")) && texts.Contains(rendered) && texts.Contains(displayed),
                "narrow help keeps both rendered/base and displayed/generated FPS lines: " + String.Join(" | ",texts));
        } finally { narrow.Close(); }
    }

    static readonly Dictionary<string,string[]> ReflectionsAsked = new Dictionary<string,string[]> {
        {"en",new[]{"reflections","reflection"}}, {"fr",new[]{"reflets","réflexions"}}, {"es",new[]{"reflejos","reflexiones"}}, {"de",new[]{"Spiegelungen","Reflexionen"}}, {"it",new[]{"riflessi","riflesso"}},
        {"pt-BR",new[]{"reflexos","reflexões"}}, {"ru",new[]{"отражения","отражение"}}, {"pl",new[]{"odbicia","refleksy"}}, {"zh-CN",new[]{"反射","倒影"}}
    };
    internal static void SettingsFindChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, search: " + what); };
        int found = 0;
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            var labels = new List<KeyValuePair<SettingRow,MenuPart>>(); var places = new HashSet<string>();
            foreach (var page in MenuMap.Pages) {
                shell.RowsShown(page.Id);
                foreach (var part in shell.pane.Parts.Where(p => p.Part.Shortcuts.Length == 0 || p.Models.Count > 0))
                    foreach (var row in part.Models.Where(m => MenuMap.HomeOf(m.Id == AntiLagRow ? "reflex" : m.Id) == part.Part)) labels.Add(new KeyValuePair<SettingRow,MenuPart>(row,part.Part));
            }
            shell.RowsShown(MenuMap.Quick);
            foreach (var row in labels) {
                string id = row.Key.Id, name = row.Key.Label, place = shell.PlaceWords(row.Value);
                need(SearchMatches(name,shell.WordsOf(row.Key,row.Value)),code + ": \"" + name + "\" finds " + id);
                found++;
                if (!places.Add(place) && code != "en") continue;
                var hits = shell.SearchFor(name);
                need(hits.Contains(id),code + ": \"" + name + "\" shows " + id + " (" + String.Join(", ",hits.Take(6)) + ")");
                var shown = shell.pane.Rows[id];
                need(shown.View.Note != null && shown.View.Note.Text == place,code + ": " + id + " says where it stands: " + place);
            }
            foreach (string id in new[]{"prefs.streamBudget","prefs.cardBudget"}) {
                need(shell.SearchFor(shell.T(id.Substring(6))).First() == id,code + ": " + shell.T(id.Substring(6)) + " comes first");
                need(shell.pane.Rows[id].Control.IsEnabled,code + ": and is set from there");
            }
            need(shell.SearchFor("vram_limit_mb").Contains("vram_limit_mb") && shell.SearchFor("COROQ_TREE_DISTANCE").Contains("tree_distance"),code + ": by the name in the file and by the variable");
            foreach (var words in new[]{ new[]{"panel.limit","vram_limit_mb"}, new[]{"panel.sharpen","upscaler_sharpening"}, new[]{"draw_distance","draw_distance"}, new[]{"crowd_density","crowd_density"}, new[]{"traffic_density","traffic_density"} })
                need(shell.FoundSettings(GameMenu.Text(code,"search." + words[0]),shell.pane.Now).Any(hit => hit.Key.Id == words[1]),code + ": " + words[1] + " by its search words");
            foreach (string asked in ReflectionsAsked[code].Concat(new[]{"RR"})) {
                var hits = shell.SearchFor(asked);
                foreach (string id in asked == "RR" ? new[]{"dlss_rr"} : new[]{"dlss_rr","full_reflections"})
                    need(hits.IndexOf(id) >= 0 && hits.IndexOf(id) < 10,code + ": \"" + asked + "\" leads to " + id + " (" + String.Join(", ",hits) + ")");
            }
            need(shell.SearchFor("qzxqzx").Count == 0 && LogicalTexts(shell.pane.List).Contains(shell.T("search.none")),code + ": nothing found is said");
            need(shell.pane.Pages.Children.OfType<RadioButton>().All(p => p.IsChecked != true),code + ": no page marked while results show");
            shell.settingsSearch.Text = "";
            need(shell.pane.Found.Count == 0 && shell.pane.Parts.Count == MenuMap.PageOf(MenuMap.Quick).Parts.Count && shell.pane.Pages.Children.OfType<RadioButton>().First().IsChecked == true,code + ": the page again once the search is empty");
        }

        var en = SettingsWindow(home,"en");
        var first = en.SearchFor("shadow").Where(id => en.pane.Rows[id].Now.HiddenBy == null).ToList();
        int inName = first.TakeWhile(id => SearchMatches("shadow",new[]{en.pane.Rows[id].Now.Label})).Count(), named = first.Count(id => SearchMatches("shadow",new[]{en.pane.Rows[id].Now.Label}));
        need(named > 4 && inName == named && first.Count > named,"those whose name matches first, then the others (" + named + " of " + first.Count + ")");
        var label = en.pane.Rows[first[0]].View.Label;
        var marked = label.Inlines.OfType<Run>().Where(r => r.Text.Equals("shadow",StringComparison.OrdinalIgnoreCase)).ToList();
        need(marked.Count == 1 && label.Inlines.Count > 1,"the letters typed are marked");
        en.settingFolds.Clear();
        en.SearchFor("grass shadows");
        en.ShowSetting(en.current,"shadow_grass_shadows");
        need(en.settingsQuery.Length == 0 && en.settingPage == "graphics" && en.settingFolds.Contains("shadows") && en.pane.Rows.ContainsKey("shadow_grass_shadows") && en.settingPicked == "shadow_grass_shadows",
            "a result opened: its page, its fold open, its row picked, the search empty");
        string upscaler = en.demoGraphics.Upscaler, mode = en.demoGraphics.DlssMode;
        foreach (var set in new[]{ new[]{"off","upscaler"}, new[]{"dlss","upscaler_mode"} }) {
            en.demoGraphics.Upscaler = set[0]; en.demoGraphics.DlssMode = "quality";
            var hits = en.SearchFor(GameMenu.Label(GameMenu.Find("render_scale"),"en",false));
            var by = en.MakeRow(set[1],en.pane.Now);
            string why = GameMenu.Format(en.M("menu.hidden"),by.Label,by.Value);
            need(hits.Last() == "render_scale" && en.pane.Rows["render_scale"].View.Note.Text == why,set[1] + ": the row it hides comes last and says so: " + String.Join(", ",hits));
            en.PickSetting("render_scale");
            need(LogicalTexts((DependencyObject)en.pane.Help.Content).Contains(why),set[1] + ": the help says it too");
            ClickOn((Button)en.pane.Rows["render_scale"].Control);
            need(en.settingsQuery.Length == 0 && en.settingPicked == set[1] && en.pane.Rows.ContainsKey(set[1]),"its button leads to " + set[1]);
        }
        en.demoGraphics.Upscaler = upscaler; en.demoGraphics.DlssMode = mode;
        en.detailsTab = "overview"; en.demoGraphics.Upscaler = "off"; en.demoGraphics.Resolution = "3840x2160";
        ClickOn(ButtonIn(en.HeavyStrip(en.current),en.T("gameSettings")));
        need(en.detailsTab == "settings" && en.settingPage == "graphics" && en.settingPicked == "upscaler" && en.pane.Rows.ContainsKey("upscaler"),"the Overview's word on a heavy picture opens the row to change");
        foreach (string key in new[]{"upscaler","upscalerMode","rayTracing","textureDetail","resolution"}) need(MenuMap.Placed(HeavyRow(key)),"a row for what makes a picture heavy: " + key);
        en.demoGraphics.RayTracingMode = "off";
        const int looks = 20;
        var process = System.Diagnostics.Process.GetCurrentProcess();
        var before = process.TotalProcessorTime;
        for (int i = 0; i < looks; i++) en.SearchFor(i % 2 == 0 ? "render" : "shadow");
        int search = (int)((process.TotalProcessorTime - before).TotalMilliseconds / looks);
        need(search < 200,"a search takes less than 200 ms of processor with what upscaling and ray tracing hide: " + search + " ms");
        en.demoGraphics.RayTracingMode = "dxr";
        en.demoGraphics.Upscaler = "dlss"; en.demoGraphics.Resolution = null;
        en.settingFolds.Clear();
        en.ShowSetting(en.current,"tex_lod_scale_lod");
        need(en.settingFolds.Contains("textures") && en.settingFolds.Contains("texture_distance") && en.pane.Rows.ContainsKey("tex_lod_scale_lod"),"a fold inside a fold: both open");
        var fr = SettingsWindow(home,"fr");
        need(fr.SearchFor("ECHELLE").Count > 0 && fr.SearchFor("echelle").SequenceEqual(fr.SearchFor("\u00e9chelle")),"accents and capitals do not count");
        en.SearchFor("sharpening");
        en.ChooseDrawn(en.pane.Rows["upscaler_sharpening"],3);
        need(en.demoGraphics.Sharpen == GraphicsSettings.Sharpens[3] && en.settingsQuery == "sharpening" && en.pane.Rows.ContainsKey("upscaler_sharpening"),"changed among the results, which stay");
        Console.WriteLine("settingsPage: search: " + found + " rows found by their name with their place, in " + Locale.Codes.Length + " languages; names first, letters marked; by key, by variable, without accents; a result opens its page and folds; " + search + " ms a search");
    }

    internal static void SettingsBarChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, changes: " + what); };
        foreach (string code in Locale.Codes) {
            var shell = SettingsWindow(home,code);
            Func<List<string>> bar = () => shell.pane.Bar.Visibility == Visibility.Visible ? LogicalTexts(shell.pane.Bar).ToList() : new List<string>();
            Func<string> says = () => String.Join(" | ",bar());
            Func<string,bool> offers = label => ButtonIn(shell.pane.Bar,label) != null;
            string revert = shell.M("preset.revert"), again = shell.M("menu.restart"), launch = shell.M("menu.when.launch");
            shell.RowsShown(MenuMap.Quick);
            need(bar().Count == 0,code + ": nothing changed, no bar");
            shell.ChooseDrawn(shell.pane.Rows["texture_detail"],0);
            need(bar().Count == 0 && shell.PresetCustom(shell.current),code + ": the preset's card is in sight and says it, no bar (" + says() + ")");
            shell.RowsShown("sound");
            need(bar().Contains(shell.PresetLine(shell.current)) && offers(revert) && !offers(again) && !says().Contains(launch),code + ": elsewhere the bar says what the card says, with the same word back (" + says() + ")");
            shell.RowChoose("ray_tracing_mode",0);
            need(bar().Contains(shell.PresetLine(shell.current)),code + ": two (" + says() + ")");
            ClickOn(ButtonIn(shell.pane.Bar,revert));
            need(bar().Count == 0 && !shell.PresetCustom(shell.current),code + ": Revert, the bar goes (" + says() + ")");
            shell.playing = true; shell.playGame = shell.current; shell.launchedNext = NextLaunch.Of(shell.CurrentGraphics(),shell.OverlayText());
            shell.RowsShown(MenuMap.Quick);
            shell.ChooseDrawn(shell.pane.Rows["upscaler_mode"],0);
            need(bar().Count == 0,code + ": the game runs, applied after a pause: nothing to say (" + says() + ")");
            shell.ChooseDrawn(shell.pane.Rows["ray_tracing_mode"],0);
            string waits = shell.RowNow("ray_tracing_mode").Label;
            need(bar().Contains(launch) && bar().Contains(waits) && offers(again) && !offers(revert),code + ": one waits for the next start, named, with Restart, the card keeps Revert (" + says() + ")");
            shell.RowsShown("graphics");
            need(bar().Contains(shell.PresetLine(shell.current)) && bar().Contains(shell.T("pair",launch,waits)) && offers(again) && offers(revert),code + ": elsewhere both (" + says() + ")");
            ClickOn(ButtonIn(shell.pane.Bar,revert));
            need(bar().Count == 0 && shell.RowNow("ray_tracing_mode").At == 1,code + ": Revert, nothing waits any more (" + says() + ")");
            shell.playing = false; shell.playGame = null; shell.launchedNext = null;
        }

        string own = Path.Combine(root,"settings-bar"), kept = Path.Combine(own,"home"); Directory.CreateDirectory(kept);
        var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(own,"data"), cache = Path.Combine(own,"cache") };
        var game = new GameEntry { path = Path.Combine(own,"title","title.exe"), console = "series-x" };
        p.library.Add(game); p.Write(kept);
        var real = new Shell(kept,p,false);
        real.hardware = Hardware.Sample(); real.current = game; real.page = "details"; real.detailsTab = "settings";
        string place = real.SettingsHome;
        Directory.CreateDirectory(place);
        var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.DlssMode = "balanced"; g.SetTitleChoice("gamma","20"); g.Save(place,"launcher");
        File.WriteAllText(Path.Combine(place,OverlayKey.FileName),"[dlc]\nenabled = true\n\n[overlay]\nopacity = 0.8\n");
        real.RenderPage(false);
        need(real.lastPageFailure == null,"the page of a real game" + (real.lastPageFailure == null ? "" : ": " + real.lastPageFailure.Message));
        Func<string> settings = () => { var d = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(GraphicsSettings.PathIn(place))); d.Remove("updated_at"); d.Remove("updated_by"); return String.Join("\n",GraphicsSettings.Flat(d).OrderBy(x => x.Key,StringComparer.Ordinal).Select(x => x.Key + "=" + Files.Json.Serialize(x.Value))); };
        Func<bool> shown = () => real.pane.Bar.Visibility == Visibility.Visible;
        real.RowsShown("graphics");
        real.PickPreset(game,GraphicsPresets.Find(GraphicsPresets.Quality));
        string before = settings(), panel = File.ReadAllText(Path.Combine(place,OverlayKey.FileName));
        need(!shown(),"nothing changed at first");
        real.RowChoose("upscaler_mode",0); real.RowChoose("shadow_quality",0);
        need(settings() != before && shown() && LogicalTexts(real.pane.Bar).Contains(real.PresetLine(game)),"written at once, said (" + String.Join(" | ",LogicalTexts(real.pane.Bar)) + ")");
        real.RowChoose("mouse.invert_y",1); real.RowChoose("overlay.opacity",0); real.RowPick("prefs.streamBudget",real.RowNow("prefs.streamBudget").Labels[1]);
        string moved = File.ReadAllText(Path.Combine(place,OverlayKey.FileName));
        need(moved != panel && p.streamBudget != 0 && LogicalTexts(real.pane.Bar).Contains(real.PresetLine(game)),"keys, panel and this PC's memory are no part of a preset: written, not counted");
        ClickOn(ButtonIn(real.pane.Bar,real.M("preset.revert")));
        need(settings() == before,"Revert: the settings file as it was (" + settings().Replace("\n"," ") + ")");
        need(File.ReadAllText(Path.Combine(place,OverlayKey.FileName)) == moved && p.streamBudget != 0 && !shown(),"what is no part of the preset stays, and the bar goes");

        var outside = GraphicsSettings.Load(place); outside.CrowdDensity = 50; outside.Save(place,"engine");
        real.SettingsChangedOutside(); real.SharedWritten(); real.RenderPage(false);
        need(real.PresetCustom(game) && !shown(),"what the game wrote raises no bar here");
        real.RowChoose("shadow_quality",0);
        need(shown(),"a change made here does");
        real.page = "library"; real.RenderPage(false);
        real.page = "details"; real.RenderPage(false);
        need(!shown() && real.PresetCustom(game),"back on the page: quiet until the next change, the preset still Custom");
        Console.WriteLine("settingsPage: changes: said by the preset's card where it stands, by the bar elsewhere, with the same words and the same Revert; the next start named only while the game runs and a row waits, with Restart, in "
            + Locale.Codes.Length + " languages; Revert puts the file back exactly and leaves keys, panel and memory alone; what the game writes raises no bar");
    }

    static int DrawnAt(ShownRow row) {
        int blank = row.Now.At < 0 && row.Now.Kind != RowKind.Switch ? 1 : 0;
        var step = row.Control as StepControl;
        if (step != null) return step.At - blank;
        var box = row.Control as ComboBox;
        if (box != null) return box.SelectedIndex - blank;
        var slider = LogicalAll<Slider>(row.Control).FirstOrDefault();
        if (slider != null) return (int)slider.Value;
        var options = LogicalAll<RadioButton>(row.Control).ToList();
        return options.Count > 0 ? options.FindIndex(o => o.IsChecked == true) - blank : LogicalAll<CheckBox>(row.Control).Single().IsChecked == true ? 1 : 0;
    }
    static Shell OwnSettings(string own) {
        string kept = Path.Combine(own,"home"); Directory.CreateDirectory(kept);
        var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(own,"data"), cache = Path.Combine(own,"cache") };
        p.library.Add(new GameEntry { path = Path.Combine(own,"title","title.exe"), console = "series-x" }); p.Write(kept);
        var shell = new Shell(kept,p,false) { hardware = Hardware.Sample(), current = p.library[0], page = "details", detailsTab = "settings" };
        Directory.CreateDirectory(shell.SettingsHome);
        var g = GraphicsSettings.Defaults(); g.Upscaler = "dlss"; g.Save(shell.SettingsHome,"launcher");
        File.WriteAllText(OverlayKey.PathIn(shell.SettingsHome),"[overlay]\ncorner = \"top-left\"\n");
        shell.Draw();
        return shell;
    }
    internal static void SettingsHeldChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, a file in use: " + what); };
        var shell = OwnSettings(Path.Combine(root,"settings-held"));
        string graphics = GraphicsSettings.PathIn(shell.SettingsHome), panel = OverlayKey.PathIn(shell.SettingsHome);
        int rows = 0;
        foreach (string id in new[]{"shadow_quality","ray_tracing_mode","upscaler","tree_quality","audio.volume","audio.channels","mouse.sensitivity","mouse.invert_y","overlay.corner"}) {
            string file = id.StartsWith("mouse.",StringComparison.Ordinal) || id.StartsWith("overlay.",StringComparison.Ordinal) ? panel : graphics, before = File.ReadAllText(file);
            var row = shell.RowDrawn(id);
            int at = row.Now.At, to = Enumerable.Range(0,row.Now.Labels.Length).First(i => i != at && WhyNot(row.Now.Off,i) == null);
            shell.toastHost.Children.Clear();
            using (new FileStream(file,FileMode.Open,FileAccess.Read,FileShare.Read)) shell.ChooseDrawn(row,to);
            row = shell.pane.Rows[id];
            need(File.ReadAllText(file) == before && LogicalTexts(shell.toastHost).Contains(shell.T("failedTitle")),id + ": not written, and said");
            need(row.Now.At == at && DrawnAt(row) == at,id + ": it shows what the file holds (" + row.Now.At + " and " + DrawnAt(row) + " for " + at + ")");
            shell.ChooseDrawn(row,to);
            row = shell.pane.Rows[id];
            need(File.ReadAllText(file) != before && row.Now.At == to && DrawnAt(row) == to,id + ": chosen again once the file is free, written");
            rows++;
        }
        Console.WriteLine("settingsPage: a file in use: " + rows + " rows of every kind go back to what the file holds when the save fails, and take the next choice");
    }

    internal static void SettingsDevicesChecks(string root) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, screens and sound outputs: " + what); };
        var shell = OwnSettings(Path.Combine(root,"settings-devices"));
        shell.displays = new List<Display>{ new Display { Device = "unplugged", Name = "unplugged", Width = 1920, Height = 1080, Primary = true } };
        shell.audioOutputs = new List<AudioOutput>{ new AudioOutput { Id = "unplugged", Name = "unplugged" } };
        Func<bool> kept = () => shell.Monitors().Any(m => m.Device == "unplugged") && shell.Outputs().Any(o => o.Id == "unplugged");
        shell.RowsShown("sound");
        need(kept() && shell.pane.Rows["audio.device"].Now.Labels.Contains("unplugged"),"read once while the page is open");
        shell.page = "library"; shell.RenderPage(false);
        shell.RowsShown("sound");
        need(!kept() && !shell.pane.Rows["audio.device"].Now.Labels.Contains("unplugged"),"read again when the page opens");
        Console.WriteLine("settingsPage: screens and sound outputs: read again each time the page opens");
    }

    internal static void SettingsLimitChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, limit: " + what); };
        const string limit = "frame_rate", counts = CapFrames.Field;
        var rates = GraphicsSettings.MenuFrameRates;
        var shell = SettingsWindow(home,"en");
        Func<string,string> under = page => shell.RowsShown(page).SkipWhile(id => id != limit).Skip(1).First();
        foreach (string page in new[]{MenuMap.Quick,"graphics"}) {
            foreach (string generation in new[]{"off","2x"}) for (int i = 0; i < rates.Length; i++) {
                shell.demoGraphics.FrameGeneration = generation;
                shell.RowChoose(limit,i);
                need(shell.demoGraphics.MenuFrameRate == rates[i] && under(page) == counts,page + ", generation " + generation + ": the limit " + (rates[i] ?? "of the game") + ", then " + under(page));
            }
            shell.RowChoose(limit,Array.IndexOf(rates,"60"));
            shell.RowChoose(counts,1);
            need(shell.demoGraphics.CapFramesCounted == GraphicsSettings.CapFramesWords[1] && shell.demoGraphics.MenuFrameRate == "60",page + ": the rendered frames counted, at 60");
            shell.RowChoose(counts,0);
            need(CapFrames.Displayed(shell.demoGraphics),page + ": the displayed frames again");
        }
        Console.WriteLine("settingsPage: limit: what it counts is chosen right under it, in the quick settings and in the graphics, whatever the limit and with frame generation off or on");
    }

    internal static void SettingsGenerationChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, frame generation: " + what); };
        const string generation = "frame_generation", generator = "frame_generator", automatic = FgAuto.Field;
        var shell = SettingsWindow(home,"en");
        int cards = 0;
        Action<Hardware,Dictionary<string,object>,bool,string,string> off = (hardware,caps,route,makes,name) => {
            shell.hardware = hardware; shell.demoCapabilities = caps;
            shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.FrameGeneration = "off"; DlssFgRtx2030.Set(shell.demoGraphics,route);
            var row = shell.RowNow(generator);
            need(row != null && row.Free && row.Value == makes && !row.Set && !row.Asks,name + ": off, the one that would run (" + (row == null ? "no row" : row.Value + ", not " + makes) + ")");
            var suspends = shell.RowNow(automatic);
            need(suspends != null && suspends.Free && suspends.At == 0,name + ": off, the automatic generation still to choose");
            var before = shell.RowsShown("graphics");
            shell.RowPick(generation,"\u00D72");
            var after = shell.RowsShown("graphics");
            need(shell.demoGraphics.FrameGeneration == "2x" && shell.RowNow(generator).Value == makes && after.SequenceEqual(before),
                name + ": on, the same rows and " + makes + " (" + shell.RowNow(generator).Value + "; " + String.Join(", ",after.Except(before).Concat(before.Except(after))) + ")");
            shell.RowPick(generation,shell.M("off"));
            shell.RowPick(generator,"XeSS");
            need(shell.demoGraphics.FrameGenerator == (makes == "XeSS" ? null : "xess") && shell.demoGraphics.FrameGeneration == "off" && shell.RowNow(generator).Value == "XeSS" && shell.RowNow(generator).When == SettingRow.Next,
                name + ": off, XeSS chosen ahead for the next start");
            cards++;
        };
        off(CardOf("NVIDIA GeForce RTX 5080",0x10de,16),null,true,"DLSS","RTX 5080");
        off(CardOf("NVIDIA GeForce RTX 4070",0x10de,12),null,true,"DLSS","RTX 4070");
        off(CardOf("NVIDIA GeForce RTX 3070",0x10de,8),null,true,"DLSS","RTX 3070");
        off(CardOf("NVIDIA GeForce RTX 3070",0x10de,8),null,false,"FSR","RTX 3070 without its DLSS frame generation");
        off(CardOf("AMD Radeon RX 7800 XT",0x1002,16),null,true,"FSR","RX 7800 XT");
        off(CardOf("Intel Arc B580 Graphics",0x8086,12),null,true,"XeSS","Arc B580");
        var held = ConfigReasonsChecks.Case("rtx4070-hags");
        off(held.Hardware,held.Caps,true,"FSR","RTX 4070 without Windows' GPU scheduling");
        shell.demoGraphics.FrameGenerator = null;
        need(shell.RowSaid(generator).Any(t => t.Contains(shell.T("fgNeedsHags"))),"why DLSS is not offered, said with frame generation off");
        Console.WriteLine("settingsPage: frame generation: off, its generator and its automatic mode stay to choose, with the generator that would run, on " + cards + " PCs");
    }

    internal static void SettingsStillChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, still rows: " + what); };
        var shell = KitWindow(home,"en");
        int clicks = 0;
        try {
            foreach (string card in new[]{"RTX 4070","RX 9070 XT"}) foreach (string page in new[]{MenuMap.Quick,"graphics"}) {
                shell.hardware = MappedCards.First(c => c.Key == card).Value; shell.demoCapabilities = card == "RX 9070 XT" ? RegenerationCapabilities() : null;
                var start = GraphicsSettings.Defaults(); start.Upscaler = "off"; start.FrameGeneration = "off"; start.RayTracingMode = "off";
                shell.demoGraphics = start;
                shell.current = shell.prefs.library[0]; shell.detailsTab = "settings"; shell.settingPage = page; shell.settingFolds.Clear();
                shell.page = "details"; shell.RenderPage(false); Settle();
                Func<string,double> top = id => shell.pane.Rows[id].View.Host.TranslatePoint(new Point(),shell.pane.List).Y;
                foreach (string id in shell.pane.Rows.Keys.ToList()) {
                    ShownRow row;
                    if (!shell.pane.Rows.TryGetValue(id,out row) || !row.Now.Free || row.Now.Pick == null) continue;
                    for (int i = row.Now.Labels.Length - 1; i >= 0; i--) {
                        if (row.Now.At == i || WhyNot(row.Now.Off,i) != null) continue;
                        double before = top(id);
                        shell.ChooseDrawn(row,i); Settle();
                        clicks++;
                        need(shell.pane.Rows.ContainsKey(id) && Math.Abs(top(id) - before) < 0.5,card + ", " + page + ": " + id + " set to " + row.Now.Labels[i] + " leaves the row where it was");
                        row = shell.pane.Rows[id];
                        if (row.Now.Labels.Length > 12) i = Math.Min(i,row.Now.Labels.Length / 2);
                    }
                }
            }
        } finally { shell.Close(); Motion.Still = still; }
        Console.WriteLine("settingsPage: still rows: " + clicks + " choices in the quick settings and in the graphics, none moves the row it is made on");
    }

    static string FocusCallers() {
        return String.Join(" < ",new System.Diagnostics.StackTrace(2,false).GetFrames().Select(f => f.GetMethod())
            .Where(m => m.DeclaringType != null && m.DeclaringType.Namespace == "Coroq").Select(m => m.Name).Take(6));
    }
    static void KeyTrail(Shell shell,Queue<string> trail) {
        Action<string> note = said => { trail.Enqueue(said); while (trail.Count > 16) trail.Dequeue(); };
        Func<object,string> name = e => e is DependencyObject ? e.GetType().Name + " " + NameOf((DependencyObject)e) : "nothing";
        shell.AddHandler(Keyboard.PreviewKeyDownEvent,new KeyEventHandler((s,e) => note(e.Key + " at " + name(Keyboard.FocusedElement) + ", modifiers " + Keyboard.Modifiers + ", window active " + shell.IsActive + ", taken " + e.Handled)),true);
        shell.AddHandler(Keyboard.GotKeyboardFocusEvent,new KeyboardFocusChangedEventHandler((s,e) => note("focus on " + name(e.NewFocus) + ", by " + FocusCallers())),true);
        shell.AddHandler(Keyboard.LostKeyboardFocusEvent,new KeyboardFocusChangedEventHandler((s,e) => { if (e.NewFocus == null) note("focus on nothing, by " + FocusCallers()); }),true);
        shell.Activated += delegate { note("window active"); };
        shell.Deactivated += delegate { note("window left, by " + FocusCallers()); };
    }
    internal static void SettingsPlaceKeptChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsKeys, place kept: " + what); };
        Func<string> at = () => { var e = Keyboard.FocusedElement as DependencyObject; return e == null ? "nothing" : e.GetType().Name + " " + NameOf(e); };
        var shell = KitWindow(home,"en");
        int kept = 0, chosen = 0, behind = 0, whole = 0;
        var lost = new List<string>();
        Action<bool,string> place = (ok,what) => { if (!ok) lost.Add(what); };
        Func<List<string>,string> firstOf = ids => ids.FirstOrDefault(id => shell.pane.Rows.ContainsKey(id) && (FieldOf(shell.pane.Rows[id].View.Host) != null || shell.pane.Rows[id].View.Host.Focusable));
        try {
            shell.hardware = Hardware.Sample(); shell.demoGraphics = GraphicsSettings.Defaults();
            shell.current = shell.prefs.library[0]; shell.detailsTab = "settings"; shell.settingFolds.Clear();
            foreach (string page in new[]{MenuMap.Quick,"graphics"}) {
                shell.demoGraphics.Upscaler = "dlss"; shell.settingPage = page; shell.page = "details"; shell.RenderPage(false); Settle();
                var part = shell.pane.Parts.FirstOrDefault(p => p.Models.Any(m => m.Id == "upscaler_mode"));
                need(part != null,page + ": the upscaler's mode is shown");
                foreach (string id in part.Models.Select(m => m.Id).SkipWhile(m => m != "upscaler_mode").Skip(1).ToList()) {
                    ShownRow row;
                    if (!shell.pane.Rows.TryGetValue(id,out row) || !FocusStop(row.View.Host)) continue;
                    Settle();
                    shell.demoGraphics.Upscaler = "off"; shell.RefreshSettings(); Settle();
                    need(!shell.pane.Rows.ContainsKey("upscaler_mode"),page + ": without an upscaler its mode goes");
                    if (shell.pane.Rows.TryGetValue(id,out row)) {
                        place(row.View.Host.IsKeyboardFocusWithin,page + ": " + id + " keeps the focus when a row above it goes, not " + at());
                        kept++;
                    }
                    shell.demoGraphics.Upscaler = "dlss"; shell.RefreshSettings(); Settle();
                    if (row != null) place(shell.pane.Rows[id].View.Host.IsKeyboardFocusWithin,page + ": " + id + " keeps it when the row comes back, not " + at());
                }
                FocusStop(shell.pane.Rows["upscaler_mode"].View.Host); Settle();
                var following = part.Models.Select(m => m.Id).SkipWhile(m => m != "upscaler_mode").Skip(1).ToList();
                shell.demoGraphics.Upscaler = "off"; shell.RefreshSettings(); Settle();
                string next = firstOf(following);
                place(shell.pane.Rows.Any(r => (next == null || r.Key == next) && r.Value.View.Host.IsKeyboardFocusWithin),page + ": the row in focus goes: the next one (" + next + ") has it, not " + at());
                var groups = shell.pane.Parts.Where(p => p.Open && p.Frame.IsVisible && p.Rows.Children.OfType<FrameworkElement>().Any(h => FieldOf(h) != null)).ToList();
                foreach (bool last in groups.Count > 1 ? new[]{false,true} : new bool[0]) {
                    var group = last ? groups.Last() : groups.First();
                    need(group.Rows.Children.OfType<FrameworkElement>().Any(FocusStop),page + ": a row to hold in the " + (last ? "last" : "first") + " group"); Settle(); whole++;
                    var order = shell.StopsFromHeld();
                    foreach (string id in group.Models.Select(m => m.Id)) shell.pane.Rows.Remove(id);
                    group.Rows.Children.Clear(); shell.KeepPlace(order); Settle();
                    place(shell.pane.Rows.Values.Any(r => r.View.Host.IsKeyboardFocusWithin) || shell.pane.Parts.Any(p => p.Head != null && p.Head.IsKeyboardFocusWithin),
                        page + ": a whole group goes, the " + (last ? "last" : "first") + ": a row of another one has it, not " + at());
                    shell.RefreshSettings(); Settle();
                }
                foreach (string id in new[]{"upscaler","upscaler_mode",next}.Where(i => i != null)) {
                    shell.demoGraphics.Upscaler = "dlss"; shell.RefreshSettings(); Settle();
                    need(shell.pane.Rows.ContainsKey(id) && FocusStop(shell.pane.Rows[id].View.Host),page + ": " + id + " takes the focus"); Settle();
                    var front = new Window { Width = 200, Height = 100, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.Manual, Left = 20, Top = 20 };
                    front.Show(); front.Activate();
                    PumpUntil(() => front.IsActive && !shell.IsActive,5000,"another window in front");
                    foreach (string upscaler in new[]{"off","dlss","off"}) { shell.demoGraphics.Upscaler = upscaler; shell.RefreshSettings(); Settle(); }
                    need(front.IsActive && !shell.IsActive && !shell.IsKeyboardFocusWithin,page + ": a change made while another window is in front never takes the keyboard from it");
                    front.Close(); shell.Activate();
                    PumpUntil(() => shell.IsActive,5000,"the launcher in front again"); Settle();
                    string back = id == "upscaler_mode" ? next : id;
                    place(shell.pane.Rows.Any(r => (back == null || r.Key == back) && r.Value.View.Host.IsKeyboardFocusWithin),page + ": changed behind another window, " + id + " held: " + back + " has the focus on the way back, not " + at());
                    behind++;
                }
                shell.demoGraphics.Upscaler = "dlss"; shell.RefreshSettings(); Settle();
                foreach (string id in shell.pane.Rows.Keys.ToList()) {
                    ShownRow row;
                    if (!shell.pane.Rows.TryGetValue(id,out row) || !row.Now.Free || row.Now.Pick == null || !FocusStop(row.View.Host)) continue;
                    int other = Enumerable.Range(0,row.Now.Labels.Length).Where(i => i != row.Now.At && WhyNot(row.Now.Off,i) == null).DefaultIfEmpty(-1).First();
                    if (other < 0) continue;
                    string label = row.Now.Labels[other];
                    Settle(); shell.ChooseDrawn(row,other); Settle();
                    place(shell.pane.Rows.ContainsKey(id) && shell.pane.Rows[id].View.Host.IsKeyboardFocusWithin,page + ": " + id + " set to " + label + " keeps the focus, not " + at());
                    chosen++;
                }
            }
            need(kept > 1 && whole == 2,"rows under the upscaler's mode (" + kept + "), and whole groups taken out (" + whole + ")");
            need(lost.Count == 0,lost.Count + " places lost\n  " + String.Join("\n  ",lost));
        } finally { Motion.Still = still; shell.Close(); }
        Console.WriteLine("settingsKeys: " + kept + " rows keep the focus when one above them goes and comes back, " + chosen + " when they are set, " + behind + " when the change comes behind another window");
    }
    internal static void SettingsKeyChecks(string home) {
        UiContext();
        bool still = Motion.Still;
        Motion.Still = true;
        var trail = new Queue<string>();
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("settingsPage, keyboard: " + what + "\n  " + String.Join("\n  ",trail)); };
        Func<string> at = () => { var e = Keyboard.FocusedElement as DependencyObject; return e == null ? "nothing" : e.GetType().Name + " " + NameOf(e); };
        var shell = KitWindow(home,"en");
        try {
            shell.hardware = Hardware.Sample(); shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.Upscaler = "dlss"; shell.demoGraphics.DlssMode = "quality";
            shell.current = shell.prefs.library[0]; shell.detailsTab = "settings"; shell.settingPage = "graphics"; shell.settingFolds.Clear();
            shell.page = "details"; shell.RenderPage(false); Settle();
            Func<string> row = () => { var held = shell.pane.Rows.Values.FirstOrDefault(r => r.View.Host.IsKeyboardFocusWithin); return held == null ? null : held.Id; };
            KeyTrail(shell,trail);
            FocusStop(shell.pane.Rows["upscaler"].View.Host); Settle();
            need(row() == "upscaler","the first row takes the focus, not " + at());
            PressKey(shell,Key.Down);
            need(row() == "upscaler_mode" && LogicalTexts(shell.pane.Help).First() == shell.pane.Rows["upscaler_mode"].Now.Label,"Down: the next row, its help beside it (" + row() + ", " + at() + ")");
            string mode = shell.demoGraphics.DlssMode;
            PressKey(shell,Key.Left);
            need(shell.demoGraphics.DlssMode == "balanced" && row() == "upscaler_mode","Left: one step lower, the focus stays (" + mode + " to " + shell.demoGraphics.DlssMode + ", " + at() + ")");
            PressKey(shell,Key.Right);
            need(shell.demoGraphics.DlssMode == "quality" && row() == "upscaler_mode","Right: back (" + shell.demoGraphics.DlssMode + ")");
            PressKey(shell,Key.Up); PressKey(shell,Key.Right);
            need(row() == "upscaler" && shell.demoGraphics.Upscaler != "dlss","Right among the segments (" + shell.demoGraphics.Upscaler + ", " + at() + ")");
            PressKey(shell,Key.Left);
            need(shell.demoGraphics.Upscaler == "dlss" && row() == "upscaler","and back (" + shell.demoGraphics.Upscaler + ")");
            for (int i = 0; i < 40 && row() != "ray_tracing_mode"; i++) PressKey(shell,Key.Down);
            need(row() == "ray_tracing_mode","down to a switch, not " + at());
            bool traced = shell.demoGraphics.RayTracingMode != "off";
            PressKey(shell,Key.Enter);
            need(shell.demoGraphics.RayTracingMode != "off" != traced && row() == "ray_tracing_mode","Enter turns it");
            PressKey(shell,Key.Delete);
            need(shell.demoGraphics.RayTracingMode != "off","Delete: its default");
            PressKey(shell,Key.Left);
            need(shell.demoGraphics.RayTracingMode == "off","Left turns it off");
            PressKey(shell,Key.Right);
            need(shell.demoGraphics.RayTracingMode != "off","Right on");
            var fold = shell.pane.Parts.First(p => p.Head != null);
            for (int i = 0; i < 60 && !fold.Head.IsKeyboardFocused; i++) PressKey(shell,Key.Down);
            need(fold.Head.IsKeyboardFocused && LogicalTexts(shell.pane.Help).First() == shell.M(fold.Part.Label),"down to the first fold, its members beside it, not " + at());
            PressKey(shell,Key.Right);
            need(fold.Open && fold.Rows.Children.Count > 0 && fold.Head.IsKeyboardFocused,"Right opens it");
            PressKey(shell,Key.Down);
            need(row() == fold.Models[0].Id,"Down: its first row, not " + at());
            PressKey(shell,Key.Up); PressKey(shell,Key.Left);
            need(!fold.Open && fold.Head.IsKeyboardFocused,"Left closes it");

            var pages = shell.pane.Pages.Children.OfType<RadioButton>().ToList();
            pages[1].Focus(); PressKey(shell,Key.Down);
            need(shell.settingPage == "display" && ((UIElement)Keyboard.FocusedElement).IsDescendantOf(shell.pane.Pages),"Down in the pages: the next one, the focus stays there (" + shell.settingPage + ", " + at() + ")");
            shell.NextSettingPage(1); Settle();
            need(shell.settingPage == "controls" && row() != null,"the controller's shoulder: the next page, on its first row (" + shell.settingPage + ", " + at() + ")");

            shell.bindAction = 0; shell.bindSlot = 0; shell.RefreshSection();
            need(shell.KeyAwaited,"a slot waits for its key");
            shell.OpenSettingPage("sound"); Settle();
            need(shell.bindAction < 0,"another page: the key is no longer waited for");
            shell.OpenSettingPage("controls"); shell.bindAction = 0; shell.RefreshSection();
            shell.OpenSettingsSearch(false); Settle();
            need(shell.settingsSearch.IsKeyboardFocused && !shell.KeyAwaited,"Ctrl+F: the search, which gets what is typed, not " + at());
            shell.settingsSearch.Text = "crowd"; Settle();
            need(shell.settingsSearch.IsKeyboardFocused && shell.pane.Rows.ContainsKey("crowd_density") && shell.bindAction < 0,"typed: the results, the focus stays in the field");
            PressKey(shell,Key.Enter);
            need(row() == shell.pane.Found.Keys.First(),"Enter: the first result, not " + at());
            PressKey(shell,Key.Escape); Settle();
            need(shell.settingsQuery.Length == 0 && shell.page == "details" && shell.pane.Parts.Count > 0,"Esc: the page again (" + shell.settingsQuery + ", " + shell.page + ")");

            shell.settingPage = MenuMap.Quick; shell.RenderPage(false); Settle();
            var picker = Below<Button>(shell.pane.Rows[MenuMap.Preset].View.Host).First();
            picker.Focus(); Settle();
            ClickOn(picker); Settle();
            need(shell.pageHeld == 1 && shell.TopLayer.Face.IsKeyboardFocusWithin,"the list of presets takes the focus, not " + at());
            PressKey(shell,Key.Escape);
            need(shell.pageHeld == 0 && row() == MenuMap.Preset,"Esc closes it, the focus back on the picker, not " + at());
            shell.bindAction = 0; shell.page = "library"; shell.RenderPage(false);
            need(shell.bindAction < 0,"the settings left: no key is waited for");
        } finally { Motion.Still = still; shell.Close(); }
        Console.WriteLine("settingsPage: keyboard: rows with Up and Down, values with Left and Right, Enter, Delete, folds opened and closed, pages, Ctrl+F, Enter to the first result, Esc back");
    }
}
}
