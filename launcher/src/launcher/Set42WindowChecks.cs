// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static void Set42WindowChecks(string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("set42Window: " + what); };
        const string prompts = "prompts.style", awake = "keep_awake", fill = "display.aspect", mode = "display.mode", opacity = "overlay.opacity";
        var styles = new[]{"auto","xbox","playstation","keyboard"};
        need(PromptStyles.SequenceEqual(styles),"the prompts' styles " + String.Join(",",PromptStyles) + ", F10's " + String.Join(",",styles));
        var variables = PerformanceVariables.Values.ToList();
        var kept = variables.Concat(new[]{"COROQ_SIMPLE_BACKGROUND","COROQ_OVERLAY_ADAPTER",LowLatency.OneRowSwitch}).ToDictionary(v => v,v => Environment.GetEnvironmentVariable(v));
        int rows = 0;
        try {
            foreach (string v in kept.Keys) Environment.SetEnvironmentVariable(v,null);
            foreach (string code in new[]{"en","fr"}) {
                var shell = SettingsWindow(home,code);
                need(shell.locale.Code == code,code + ": the window in its language");
                string off = shell.M("off"), on = shell.M("on");
                Func<string,SettingRow> row = id => shell.RowNow(id);
                Func<string,string> choices = id => String.Join(" | ",row(id).Labels);

                shell.demoMouse = "[prompts]\nstyle = \"keyboard\"\n";
                need(row(prompts).Label == shell.M("menu.prompts") && row(prompts).Labels.SequenceEqual(styles.Select(s => shell.M("menu.prompts." + s))),code + ": the prompts' choices (" + choices(prompts) + ")");
                need(row(prompts).At == 3,code + ": the keyboard's picked from the file");
                foreach (int at in new[]{1,3,0,2,3}) {
                    shell.RowPick(prompts,shell.M("menu.prompts." + styles[at]));
                    need(GameMenu.SectionField(shell.demoMouse,"prompts","style") == styles[at] && row(prompts).At == at,
                        code + ": " + styles[at] + " written and read back (" + GameMenu.SectionField(shell.demoMouse,"prompts","style") + ")");
                }

                var processor = MenuMap.HomeOf(PerformanceKeys[0]);
                shell.RowsShown(processor.Page.Id);
                var group = shell.pane.Parts.Single(p => p.Part == processor).Models;
                need(group.Select(m => m.Id).Where(id => PerformanceKeys.Contains(id)).SequenceEqual(PerformanceKeys),code + ": the five rows in the processor's group, in F10's order ("
                    + String.Join(" | ",group.Select(m => m.Label)) + ")");
                foreach (string key in PerformanceKeys) {
                    var now = row(key); var said = shell.RowSaid(key); bool live = key == "process_priority";
                    need(now.Label == shell.M(PerformanceLabels[key]) && said.Contains(shell.M(PerformanceLabels[key] + ".help")),code + " " + key + ": F10's name and line");
                    need(now.When == (live ? SettingRow.Live : SettingRow.Next) && said.Contains(shell.M(live ? "menu.when.live" : "menu.when.launch")),code + " " + key + ": " + (live ? "live" : "at the next start") + ", said in its help");
                    if (key == awake) {
                        need(now.Kind == RowKind.Switch && now.Value == on && now.Free,code + ": the screen kept on by default");
                        continue;
                    }
                    var words = shell.PerformanceChoices(key);
                    need(now.Labels.SequenceEqual(words.OrderBy(w => w == off ? 0 : 1)) && now.Value == words[0] && now.Free,code + " " + key + ": its choices, Off first, the default picked (" + choices(key) + ")");
                    rows++;
                }
                need(shell.PerformanceChoices("efficient_cores")[2] == off && shell.PerformanceChoices("pipeline_workers")[0] == shell.M("menu.pipeline_workers.auto")
                    && shell.PerformanceChoices("pipeline_workers").Skip(1).SequenceEqual(new[]{"1","2","4"}),code + ": F10's words for none and automatic");
                Action<string,int> pick = (key,i) => { if (key == awake) shell.RowChoose(key,i); else shell.RowPick(key,shell.PerformanceChoices(key)[i]); };
                Func<string,int,bool> picked = (key,i) => row(key).Value == (key == awake ? new[]{off,on} : shell.PerformanceChoices(key))[i];
                var chosen = new Dictionary<string,int> { {"process_priority",1}, {"cpu_placement",1}, {"efficient_cores",2}, {"pipeline_workers",3}, {awake,0} };
                foreach (var pair in chosen) pick(pair.Key,pair.Value);
                var g1 = shell.demoGraphics;
                need(g1.Field("process_priority") as string == "above_normal" && g1.Field("cpu_placement") as string == "title" && g1.Field("efficient_cores") as string == "off"
                    && g1.Field("pipeline_workers") is int && (int)g1.Field("pipeline_workers") == 4 && Equals(g1.Field(awake),false),
                    code + ": the choices in their forms (" + String.Join(",",PerformanceKeys.Select(k => Files.Json.Serialize(g1.Field(k)))) + ")");
                foreach (var pair in chosen) need(PerformanceIndex(shell.demoGraphics,pair.Key) == pair.Value && picked(pair.Key,pair.Value),code + " " + pair.Key + ": shown as chosen (" + row(pair.Key).Value + ")");
                foreach (string key in PerformanceKeys) pick(key,key == awake ? 1 : 0);
                need(PerformanceKeys.All(k => shell.demoGraphics.Field(k) == null),code + ": the defaults, no key");
                shell.demoGraphics = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"process_priority\":\"above_normal\",\"cpu_placement\":\"free\","
                    + "\"efficient_cores\":\"all\",\"pipeline_workers\":2,\"keep_awake\":false}");
                need(picked("process_priority",1) && picked("cpu_placement",2) && picked("efficient_cores",1) && picked("pipeline_workers",2) && picked(awake,0),code + ": the file's values picked");
                try {
                    var imposed = new Dictionary<string,string> { {"COROQ_PROCESS_PRIORITY","above_normal"}, {"COROQ_CORES","title"}, {"COROQ_ECORE_BACKGROUND","off"},
                        {"COROQ_PIPELINE_WORKERS","1"}, {"COROQ_KEEP_AWAKE","0"} };
                    foreach (var pair in imposed) {
                        foreach (string v in variables) Environment.SetEnvironmentVariable(v,v == pair.Key ? pair.Value : null);
                        foreach (string key in PerformanceKeys) {
                            bool locked = PerformanceVariables[key] == pair.Key;
                            string forced = GameMenu.Format(shell.M("menu.status.forced"),PerformanceVariables[key]);
                            need(row(key).Free == !locked && row(key).Lock == (locked ? forced : null) && shell.RowSaid(key).Contains(forced) == locked,
                                code + " " + pair.Key + ": " + key + (locked ? " locked with the variable named" : " free"));
                        }
                    }
                } finally { foreach (string v in variables) Environment.SetEnvironmentVariable(v,null); }

                shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.SetDisplay("shape","16:9");
                need(row(fill).Label == shell.M("panel.aspect") && row(fill).Labels.SequenceEqual(new[]{shell.M("panel.aspects.1"),shell.M("panel.aspects.2")}),code + ": the picture's fit, two choices (" + choices(fill) + ")");
                foreach (string word in GraphicsSettings.Aspects) {
                    shell.demoGraphics.SetDisplay("aspect",word);
                    need(row(fill).At == (word == "stretch" ? 1 : 0),code + ": " + word + " read (" + row(fill).Value + ")");
                }
                shell.RowPick(fill,shell.M("panel.aspects.2"));
                need(shell.demoGraphics.DisplayValue("aspect") as string == "stretch" && row(fill).At == 1,code + ": stretched written and read back");
                shell.RowPick(fill,shell.M("panel.aspects.1"));
                need(shell.demoGraphics.DisplayValue("aspect") as string == "pillarbox" && row(fill).At == 0,code + ": black bars written and read back");
                var older = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"display\":{\"mode\":\"borderless\",\"aspect\":\"screen\"}}");
                need(OutputShapes.ShapeOf(older) == "screen",code + ": an older file's screen is the shape");
                OutputShapes.SetFit(older,true);
                need(older.DisplayValue("shape") as string == "screen" && older.DisplayValue("aspect") as string == "stretch" && OutputShapes.ShapeOf(older) == "screen",code + ": its shape written down with the fit");

                var full = GraphicsSettings.FromText("{\"format\":\"coroq-graphics\",\"version\":1,\"display\":{\"mode\":\"fullscreen\"}}");
                shell.demoGraphics = full;
                need(row(mode).Label == shell.M("panel.display") && row(mode).Labels.SequenceEqual(new[]{shell.M("panel.windowed"),shell.M("panel.fullscreen")}) && row(mode).At == 1,
                    code + ": two modes, fullscreen shown as the borderless window (" + choices(mode) + ")");
                need(shell.RowDrawn(mode) != null && shell.demoGraphics == full && full.DisplayValue("mode") as string == "fullscreen",code + ": fullscreen not written by the page");
                shell.RowPick(mode,shell.M("panel.windowed"));
                need(shell.demoGraphics.DisplayValue("mode") as string == "windowed",code + ": windowed written");
                shell.RowPick(mode,shell.M("panel.fullscreen"));
                need(shell.demoGraphics.DisplayValue("mode") as string == "borderless",code + ": borderless written");

                shell.demoMouse = "[overlay]\nopacity = 88\n";
                Func<string> written = () => GameMenu.SectionField(shell.demoMouse,"overlay","opacity");
                var slider = LogicalAll<Slider>(shell.RowDrawn(opacity).Control).Single();
                need(row(opacity).Label == shell.M("panel.opacity") && row(opacity).Labels.SequenceEqual(Enumerable.Range(0,21).Select(i => i * 5).Union(new[]{88}).OrderBy(v => v).Select(v => shell.Percent(v))) && slider.Maximum == 21 && row(opacity).Value == shell.Percent(88) && written() == "88",
                    code + ": the opacity by steps of 5, the file's 88 among them, left as it is (" + row(opacity).Value + ")");
                slider.Value = 47 / 5.0;
                need(written() == "45" && row(opacity).Value == shell.Percent(45),code + ": 47 written on its step, 45 (" + written() + ")");

                Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,"0");
                foreach (var gpu in new Dictionary<string,int> { {"AMD Radeon RX 9070 XT",0x1002}, {"Intel Arc B580",0x8086}, {"NVIDIA GeForce RTX 4070",0x10de} }) {
                    bool nvidia = gpu.Value == 0x10de;
                    shell.demoGraphics = GraphicsSettings.Defaults(); shell.demoGraphics.Upscaler = nvidia ? "dlss" : "fsr"; shell.demoGraphics.FrameGeneration = "off"; shell.demoGraphics.Reflex = "on";
                    shell.hardware = Hardware.Sample();
                    shell.hardware.gpus[0].name = gpu.Key; shell.hardware.gpus[0].vendor = gpu.Value; shell.hardware.gpus[0].device = null;
                    var reflex = shell.RowDrawn("reflex");
                    need((reflex != null) == nvidia,code + " " + gpu.Key + ": Reflex's row " + (nvidia ? "shown" : "hidden"));
                    need(!nvidia || reflex.Now.Label == GameMenu.Label(Setting("reflex"),code,false) && reflex.Now.Labels.Length == 3 && reflex.Now.Value == on && reflex.Now.Free,code + " " + gpu.Key + ": the file's On, free");
                }
                Environment.SetEnvironmentVariable(LowLatency.OneRowSwitch,null);
            }
        } finally { foreach (var pair in kept) Environment.SetEnvironmentVariable(pair.Key,pair.Value); }
        Console.WriteLine("set42Window: the prompts' four styles (the keyboard's), the processor's group (" + rows / 2 + " rows of choices and the screen's switch, F10's"
            + " words, when each applies, forms, defaults as no key, each variable's lock), the fill's four (screen), two display modes with fullscreen as borderless, the opacity by 5,"
            + " Reflex hidden off NVIDIA with " + LowLatency.OneRowSwitch + "=0; English and French");
    }

    internal static void Set42SyncChecks(string root,string home) {
        UiContext();
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("set42Sync: " + what); };
        const string cores = "cpu_placement", priority = "process_priority", ecores = "efficient_cores", workers = "pipeline_workers", dlc = "dlc.enabled";
        Func<string,string> titleIn = name => {
            string folder = Path.Combine(root,"set42-" + name); Directory.CreateDirectory(folder);
            File.WriteAllText(Path.Combine(folder,"MicrosoftGame.config"),
                "<Game><ExecutableList><Executable Name='" + name + ".exe' TargetDeviceFamily='Scarlett'/></ExecutableList></Game>");
            File.WriteAllText(Path.Combine(folder,name + ".exe"),"a stand-in, not a title");
            return Path.Combine(folder,name + ".exe");
        };
        var p = new Preferences { onboarded = true, language = "en" };
        var shell = ShellIn(home,p);
        var game = shell.AddGame(titleIn("title"));
        var other = shell.AddGame(titleIn("other"));
        string gameHome = shell.TitleHome(game), otherHome = shell.TitleHome(other);
        string path = GraphicsSettings.PathIn(gameHome), overlay = OverlayKey.PathIn(gameHome);
        var homes = new[]{home,gameHome,otherHome};
        need(game != other && homes.All(h => File.Exists(GraphicsSettings.PathIn(h))) && homes.All(h => GraphicsSettings.LanguageIn(h) == "en"),"three settings files, in English");
        Action<Action<Dictionary<string,object>>> f10 = change => {
            var fields = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
            change(fields); fields["updated_by"] = "overlay";
            Files.WriteAtomic(path,Files.Json.Serialize(fields));
        };
        shell.current = game;
        need(shell.RowDrawn(cores) != null,"the page built");
        shell.SharedChanged();

        f10(fields => fields["language"] = "fr");
        string f10Text = File.ReadAllText(path); DateTime f10Time = File.GetLastWriteTimeUtc(path);
        shell.SharedChanged();
        need(shell.prefs.language == "fr" && shell.locale.Code == "fr","F10's French taken by the window (" + shell.prefs.language + ")");
        need(GraphicsSettings.LanguageIn(home) == "fr" && GraphicsSettings.LanguageIn(otherHome) == "fr","written into the launcher's and the other game's settings ("
            + String.Join(",",homes.Select(h => GraphicsSettings.LanguageIn(h))) + ")");
        need(File.ReadAllText(path) == f10Text && File.GetLastWriteTimeUtc(path) == f10Time,"F10's file not written again");
        var texts = homes.Select(h => File.ReadAllText(GraphicsSettings.PathIn(h))).ToList();
        var times = homes.Select(h => File.GetLastWriteTimeUtc(GraphicsSettings.PathIn(h))).ToList();
        shell.SharedChanged(); shell.SharedChanged();
        need(homes.Select(h => File.ReadAllText(GraphicsSettings.PathIn(h))).SequenceEqual(texts) && homes.Select(h => File.GetLastWriteTimeUtc(GraphicsSettings.PathIn(h))).SequenceEqual(times),
            "read again: nothing written (no loop)");

        shell.playing = true; shell.playGame = game;
        foreach (string code in new[]{ "it", "fr" }) {
            shell.current = other; f10(fields => fields["language"] = code); shell.SharedChanged();
            need(shell.locale.Code == code && homes.All(h => GraphicsSettings.LanguageIn(h) == code),"F10's language taken while the window shows another game (" + shell.locale.Code + ")");
        }
        shell.current = game;
        shell.TakeLaunched(gameHome);
        shell.RowsShown(MenuMap.HomeOf(cores).Page.Id);
        need(new[]{cores,priority,ecores,workers,dlc}.All(id => shell.pane.Rows.ContainsKey(id)),"the rows of the system's page (" + String.Join(",",shell.pane.Rows.Keys) + ")");
        Func<string,List<string>> seen = id => {
            var host = shell.pane.Rows[id].View.Host;
            host.Measure(new Size(900,Double.PositiveInfinity)); host.Arrange(new Rect(host.DesiredSize)); host.UpdateLayout();
            return LogicalTexts(host).Concat(Below<ComboBox>(host).SelectMany(list => Below<TextBlock>(list)).Where(VisibleInLayout).Select(text => text.Text)).ToList();
        };
        Func<string,bool> marked = id => seen(id).Contains(shell.M("menu.status.next"));
        need(!marked(cores) && !marked(priority) && !marked(dlc),"the game started: no mark");
        f10(fields => { fields["cpu_placement"] = "free"; fields["process_priority"] = "above_normal"; });
        string pad = File.Exists(overlay) ? File.ReadAllText(overlay) : null;
        Files.WriteAtomic(overlay,GameMenu.WithSectionField(pad,"dlc","enabled","false"));
        shell.SharedChanged();
        need(shell.lastPageFailure == null,"read again during the game: the page built" + (shell.lastPageFailure == null ? "" : " (" + shell.lastPageFailure.Message + ")"));
        need(marked(cores) && marked(dlc),"F10's cores and add-ons: Next launch");
        need(!marked(priority) && !marked(ecores),"the priority (now) and the efficient cores (unchanged): no mark");
        need(seen(cores).Contains(shell.PerformanceChoices(cores)[2]),"F10's choice shown (" + String.Join(" | ",seen(cores)) + ")");
        f10(fields => fields["cpu_placement"] = "fast");
        shell.SharedChanged();
        need(!marked(cores) && marked(dlc),"the cores back to the start's: no mark; the add-ons' stays");
        shell.RowPick(workers,shell.PerformanceChoices(workers)[1]);
        need(marked(workers) && GraphicsSettings.LoadFile(path).PipelineWorkers == 1,"a change made here during the game: marked");
        shell.playing = false; shell.playGame = null; shell.launchedNext = null; shell.RefreshSection();
        need(!marked(dlc) && !marked(workers),"the game over: no mark");

        shell.RowPick(cores,shell.PerformanceChoices(cores)[1]);
        shell.RowPick(ecores,shell.PerformanceChoices(ecores)[2]);
        shell.RowChoose("keep_awake",0);
        var disk = Files.Json.Deserialize<Dictionary<string,object>>(File.ReadAllText(path));
        need(disk.Get("cpu_placement") as string == "title" && disk.Get("efficient_cores") as string == "off" && disk.Get("pipeline_workers") is int && (int)disk["pipeline_workers"] == 1
            && Equals(disk.Get("keep_awake"),false) && disk.Get("process_priority") as string == "above_normal" && disk.Get("language") as string == "fr",
            "the game's file: the rows' forms, F10's priority and language kept (" + File.ReadAllText(path) + ")");
        Console.WriteLine("set42Sync: F10's language taken and written into every game's settings without a loop; during a game F10's changes of the next start marked"
            + " Next launch (the processor's cores, the add-ons), not the live priority, unmarked once back, cleared at the game's end; the rows on the real file");
    }
}
}
