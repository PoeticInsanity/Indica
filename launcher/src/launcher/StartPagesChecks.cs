// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    void RestateStart(string shot) {
        Demo.Fill(prefs); current = null; playing = false; warmGame = null; warmQueue.Clear(); warmThenPlay = null; warmReading = warmChecking = warmSkip = false;
        demoForeign = demoModsEmpty = demoSavesEmpty = removedOpen = false; hardware = Hardware.Sample();
        StartShot(shot,false); Draw(); Lay();
        StartShot(shot,true); Lay();
    }
    static bool Seen(FrameworkElement e,Visual within) {
        if (e.ActualWidth <= 0 || e.ActualHeight <= 0) return false;
        for (DependencyObject up = e; up != null && up != within; up = VisualTreeHelper.GetParent(up)) { var part = up as UIElement; if (part != null && (part.Visibility != Visibility.Visible || part.Opacity == 0)) return false; }
        return true;
    }

    static void SetupGameChecks(string home,Action<bool,string> need) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { view = PageSizes[0] };
        shell.RestateStart("setup-game-added");
        var found = shell.setupGame;
        string wrong = Path.Combine(home,"no game here"), why = shell.locale.Error(new Problem("noManifest"));
        Directory.CreateDirectory(wrong);
        shell.SetupTake(new[]{ wrong }); shell.Lay();
        Func<string,bool> says = text => Below<TextBlock>(shell.stage).Any(t => Seen(t,shell.root) && t.Text == text);
        need(shell.setupGame == found && says(found.Title) && says(why) && NameOf(shell.setupMain) == shell.T("continueStep"),"a wrong folder after a game was found: the game or the reason is missing");
        shell.Step(SetupIndex("pc")); shell.Step(SetupIndex("game")); shell.Lay();
        need(says(found.Title) && !says(why),"the reason of an earlier folder comes back with the step");
        shell.Close();
        foreach (string code in new[]{"en","de","ru"}) {
            var small = new Shell(home,new Preferences { onboarded = true, language = code },true) { view = PageSizes[PageSizes.Length - 1] };
            small.RestateStart("setup-game");
            small.SetupTake(new[]{ wrong }); small.Lay();
            Pump(TimeSpan.FromMilliseconds(50)); small.Lay();
            var said = Below<TextBlock>(small.stage).First(t => t.Text == small.locale.Error(new Problem("noManifest")));
            var at = said.TransformToAncestor(small.pageScroll).TransformBounds(new Rect(said.RenderSize));
            need(at.Top >= 0 && at.Bottom <= small.pageScroll.ActualHeight,code + ": the reason a folder is refused is out of sight in the smallest window, " + Math.Round(at.Top) + " to " + Math.Round(at.Bottom) + " of " + Math.Round(small.pageScroll.ActualHeight));
            small.Close();
        }
    }
    static void SetupChosenChecks(string home,Action<bool,string> need) {
        const long M = 1L << 20;
        foreach (string code in Locale.Codes) {
            var l = new Locale(code,code);
            string preset = GameMenu.Tr(code,GraphicsPresets.Find(GraphicsPresets.Quality).Label), series = l.T("setupSeriesS"), six = l.T("setupSixGb","6 " + l.T("gib"),preset), shared = l.T("setupIntegrated",preset);
            need(preset == GameMenu.Tr(code,"preset.ultra") && !preset.Equals(GameMenu.Choice("performance",code),StringComparison.Ordinal) && !six.Contains(GameMenu.Choice("performance",code)) && !shared.Contains(GameMenu.Choice("performance",code)),
                code + ": setup guidance names Ultra, not the removed Performance preset (" + six + " | " + shared + ")");
            Action<string,int,long,bool,string[]> card = (name,vendor,vram,meshes,want) => {
                var shell = new Shell(home,new Preferences { language = code, adviceOwed = true },true) { view = PageSizes[0], displays = new List<Display>(), demoGraphics = GraphicsSettings.Defaults() };
                shell.hardware = new Hardware { physical = 8, logical = 16, ram = 32L << 30, Cpu = "AMD Ryzen 7 5800X3D 8-Core Processor", Build = "26100", Release = "24H2", gpus = new[]{ new Gpu { name = name, vendor = vendor, vram = vram * M, uma = vram < 1024,
                    fl12 = true, sm66 = true, mesh = meshes, barycentrics = true, bindless = true, root11 = true, barriers = true, probed = true, dxr = 11, driver = "32.0.15.9649" } } };
                shell.OpenSetup(); shell.Step(SetupIndex("pc")); shell.Lay();
                var texts = LogicalTexts(shell.stage).ToList();
                var said = new[]{ series,six,shared }.Where(texts.Contains).ToList();
                need(said.SequenceEqual(want),"the first start on " + name + " in " + code + " says: " + String.Join(" | ",said));
                shell.Close();
            };
            var asked = new Shell(home,new Preferences { language = code },true) { view = PageSizes[0], displays = new List<Display>(), demoGraphics = GraphicsSettings.Defaults() };
            asked.OpenSetup(); asked.Step(SetupIndex("look")); asked.Lay();
            var looks = LogicalAll<RadioButton>(asked.stage).Where(b => b.Content as string == l.T("pictureLookConsole") || b.Content as string == l.T("pictureLookPc")).ToList();
            need(looks.Count == 2 && looks[0].IsChecked == true && asked.setupMain.IsEnabled && PictureLook.Of(asked.demoGraphics) == PictureLook.Console,"the first start in " + code + ": the image look, as on console beforehand");
            looks[1].IsChecked = true;
            need(asked.prefs.firstLook == PictureLook.Pc && PictureLook.Of(asked.demoGraphics) == PictureLook.Pc && asked.setupMain.IsEnabled,"the first start in " + code + ": PC look picked");
            asked.Close();
            card("NVIDIA GeForce GTX 1060 6GB",0x10de,6052,false,new[]{ series,six });
            card("NVIDIA GeForce RTX 3050 6GB",0x10de,5996,true,new[]{ series,six });
            card("AMD Radeon 780M Graphics",0x1002,512,true,new[]{ series,shared });
            card("NVIDIA GeForce RTX 4060",0x10de,8043,true,new[]{ series });
            card("NVIDIA GeForce RTX 5080",0x10de,16050,true,new string[0]);
        }
    }
    static void SetupWorkChecks(string home,Action<bool,string> need) {
        var shell = new Shell(home,new Preferences { onboarded = true, language = "en" },true) { view = PageSizes[0] };
        shell.RestateStart("setup-running");
        var g = shell.setupGame;
        Func<string,bool> says = text => Below<TextBlock>(shell.stage).Any(t => Seen(t,shell.root) && t.Text == text);
        Action<string,string,string,string> view = (at,title,main,small) => {
            shell.SetupMoved(shell.ShadersOf(g)); shell.Lay();
            var buttons = Below<Button>(shell.stage).Where(b => Seen(b,shell.root)).Select(NameOf).ToList();
            need(says(shell.T(title)) && NameOf(shell.setupMain) == shell.T(main) && (small == null || buttons.Contains(shell.T(small))),
                "the shaders of the first start, " + at + ": " + shell.ShadersOf(g).Phase + ", " + String.Join(", ",buttons));
        };
        view("at work","setupRunningTitle","setupToGame","pause");
        g.shaders = "ready"; shell.warmFull = true;
        view("Essential ready, Complete at work","setupRunningTitle","play","pause");
        Func<int> ticks = () => Below<RadioButton>(shell.layout).Count(b => b.GroupName == "setup" && !Below<TextBlock>(b).Any(t => t.Text.All(Char.IsDigit)));
        int working = ticks();
        shell.warmGame = null;
        view("ready","setupReadyTitle","play",null);
        need(ticks() == working + 1 && ticks() == SetupOrder.Length,"a step without its tick once all is ready: " + working + ", then " + ticks() + " of " + SetupOrder.Length);
        shell.warmGame = g;
        g.shaders = "needed"; shell.warmFull = false; shell.warmStart = shell.warmStart.AddSeconds(-200);
        view("no change for 200 s","setupRunningTitle","setupToGame","shadersRetry");
        shell.warmGame = null; g.prepPaused = true;
        view("paused","setupShadersTitle","resume",null);
        need(says(shell.T("shadersPaused")),"the shaders of the first start do not say they are paused");
        g.prepPaused = false; shell.prepFailures[g] = shell.T("warmupFailed");
        view("stopped","setupShadersTitle","resume",null);
        need(says(shell.T("shadersStopped")) && says(shell.T("warmupFailed")),"the shaders of the first start do not say they stopped, or why");
        shell.Close();
    }
    internal static void SizeChecks(string root) {
        UiContext();
        foreach (string code in Locale.Codes) {
            string home = Path.Combine(root,"sizes " + code);
            var shell = new Shell(Directory.CreateDirectory(home).FullName,new Preferences { onboarded = true, language = code, data = home + " data", cache = home + " cache" },false);
            var said = new[]{ 1L,1L << 10,1L << 20,1L << 30 }.Select(n => shell.Size(n)).ToList();
            if (said.Distinct().Count() != 4 || said.Any(s => !s.StartsWith("1 ") || String.IsNullOrWhiteSpace(s.Substring(2))))
                throw new InvalidOperationException("language: the sizes in " + code + ": " + String.Join("|",said));
        }
    }
    internal static void CopyDeleteChecks(string root,string home) {
        UiContext();
        bool still = Motion.Still, runs = false;
        Motion.Still = true;
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("saveDetails: " + what); };
        EngineRunningProbe = () => runs;
        try {
            var p = new Preferences { onboarded = true, language = "en", data = Path.Combine(root,"own"), cache = Path.Combine(root,"own cache") };
            var shell = new Shell(home,p,false) { view = PageSizes[0] };
            shell.Go("library"); shell.Lay();
            Directory.CreateDirectory(p.ActiveData); File.WriteAllText(Path.Combine(p.ActiveData,"slot"),"1");
            string copies = shell.history, named = Archives.Write(p.ActiveData,copies,"build","manual","Before the bridge"), other = Archives.Write(p.ActiveData,copies,"build","afterExit",null);
            Archives.Pin(copies,named,true); Archives.Pin(copies,other,true);
            Func<string,Snapshot> copy = path => Archives.History(copies).Single(s => s.Path == path);
            Func<string,bool> whole = path => File.Exists(path) && Archives.Pinned(copies).Contains(Path.GetFileName(path));
            Func<string,bool> told = text => LogicalTexts(shell.toastHost).Any(t => t.Contains(text));
            Action<string,string> delete = (path,name) => {
                bool busy = shell.working;
                shell.DeleteCopy(copy(path)); shell.Lay();
                var question = shell.TopLayer.Face;
                need(Below<TextBlock>(question).Any(t => t.Text == shell.T("saveDeleteOne",name)) && Below<TextBlock>(question).Any(t => t.Text.Contains(shell.T("modsDeleteBody"))),"the question names the copy and says it is for good");
                Below<Button>(question).First(b => NameOf(b) == shell.T("delete")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                if (!busy) Pump(() => !shell.working,8000);
            };
            var last = shell.CopyMenu(copy(named)).Last();
            need(last.Label == shell.T("snapshotDelete") && last.Danger && last.Off == null,"the last entry of a copy's menu deletes it");
            runs = true;
            string said = null;
            try { shell.DeleteCopy(copy(named)); } catch (Problem e) { said = e.Message; }
            need(said == "savesHeld" && shell.TopLayer == null && shell.CopyMenu(copy(named)).Last().Off == shell.T("savesHeld") && whole(named),"a copy offered for deletion while a game holds the saves");
            runs = false;
            shell.working = true; delete(named,"Before the bridge"); shell.working = false;
            need(whole(named),"a copy deleted while another action, such as a restore, is at work");
            using (File.Open(named,FileMode.Open,FileAccess.Read,FileShare.Read)) delete(named,"Before the bridge");
            need(whole(named) && told(shell.T("fileBusy")),"a copy Windows holds: the copy, its pin or the reason is missing");
            delete(named,"Before the bridge");
            need(!File.Exists(named) && Archives.Pinned(copies).SetEquals(new[]{ Path.GetFileName(other) }) && whole(other) && told(shell.T("snapshotDeleted")),"deleted: the copy, its pin, and nothing else");
            string pinned = Path.Combine(copies,Archives.PinsFile);
            File.WriteAllText(pinned,"{");
            delete(other,shell.Dated(copy(other).Time));
            need(File.Exists(other) && File.ReadAllText(pinned) == "{" && told(shell.T("pinsUnreadable")),"a copy deleted while the pinned ones are unknown");
        } finally { EngineRunningProbe = null; Motion.Still = still; }
        Console.WriteLine("saveDetails: one copy deleted with its pin; refused during a game, during another action, and when Windows holds the file");
    }
    internal static void StartPagesChecks(string home) {
        UiContext();
        Motion.Still = true;
        int seen = 0;
        var problems = new List<string>();
        foreach (string lang in Locale.Codes)
            foreach (var size in lang == "de" ? PageSizes : lang == "en" || lang == "ru" ? PageSizes.Take(2) : PageSizes.Skip(1).Take(1)) {
                var shell = new Shell(home,new Preferences { onboarded = true, language = lang },true) { view = size };
                var shots = new List<string>(); shell.StartShots(shots);
                foreach (string shot in shots) {
                    string at = shot + " " + lang + " " + size.Width + "x" + size.Height;
                    Action<bool,string> need = (ok,what) => { seen++; if (!ok) problems.Add(at + ": " + what); };
                    shell.RestateStart(shot);
                    problems.AddRange(PageFaults(shell,at));
                    bool asks = Below<Button>(shell.overlay).Any(b => Seen(b,shell.root) && (b.Style == shell.S("Primary") || b.Style == shell.S("DangerFill")));
                    var main = Below<Button>(asks ? (DependencyObject)shell.overlay : shell.root).Where(b => Seen(b,shell.root) && (b.Style == shell.S("Primary") || b.Style == shell.S("DangerFill"))).ToList();
                    need(main.Count <= 1,main.Count + " main buttons: " + String.Join(", ",main.Select(NameOf)));
                    need(!shot.StartsWith("setup-",StringComparison.Ordinal) || main.Count == 1 && NameOf(main[0]).Length > 0,"the step's own button");
                    need(Below<Button>(shell.root).Where(b => Seen(b,shell.root)).All(b => NameOf(b).Length > 0),"a button without a name");
                    need(shot != "empty-library" || !Below<Button>(shell.stage).Any(b => shell.navigation.Values.Any(n => NameOf(n) == NameOf(b))),"a link the side bar already has");
                    var odd = Below<TextBlock>(shell.root).Where(t => Seen(t,shell.root) && t.Text != null && (t.Text.IndexOf('·') >= 0 || t.Text.Contains("{0}"))).Select(t => t.Text).ToList();
                    need(odd.Count == 0,"written badly: " + String.Join(" | ",odd));
                }
            }
        Action<bool,string> also = (ok,what) => { seen++; if (!ok) problems.Add(what); };
        SetupGameChecks(home,also); SetupChosenChecks(home,also); SetupWorkChecks(home,also);
        if (problems.Count > 0) throw new InvalidOperationException("startPages: " + problems.Count + " problem(s): " + String.Join(" | ",problems.Take(40)));
        Console.WriteLine("startPages: " + seen + " checks: the first start, Saves, Mods and their dialogs in nine languages, one main button at a time, every button named; nothing cut from 960 x 520 to 3440 x 1440");
    }
}
}
