// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal sealed class SetupFrame : Panel {
    internal const double Top = 48, Bottom = 36, Tallest = 760;
    static double Wide(double width) { return Math.Min(Math.Max(0,width - 88),Math.Max(340,Math.Min(460,Math.Round(width * 0.34)))); }
    static double Edge(double width) { return Math.Max(44,Math.Round(width * 0.042)); }
    static double Tall(double height) { return Math.Max(0,Math.Min(Tallest,height - Top - Bottom)); }
    internal SetupFrame(UIElement picture,UIElement column) { Children.Add(picture); Children.Add(column); }
    protected override Size MeasureOverride(Size available) {
        double wide = Wide(available.Width);
        InternalChildren[0].Measure(new Size(Math.Max(0,available.Width - wide - Edge(available.Width)),available.Height));
        InternalChildren[1].Measure(new Size(wide,Tall(available.Height)));
        return available;
    }
    protected override Size ArrangeOverride(Size final) {
        double wide = Wide(final.Width), edge = Edge(final.Width), tall = Tall(final.Height), left = Math.Max(0,final.Width - wide - edge);
        InternalChildren[0].Arrange(new Rect(0,0,left,final.Height));
        InternalChildren[1].Arrange(new Rect(left,Top + Math.Max(0,(final.Height - Top - Bottom - tall) / 2),wide,tall));
        return final;
    }
}

internal sealed partial class Shell {
    static readonly string[] SetupOrder = {"welcome","game","pc","look","shaders"};
    int setupStep, setupReached;
    string setupError, setupPicked;
    GameEntry setupGame;
    Button setupMain;
    bool setupFolders;

    bool FirstRun { get { return !prefs.onboarded && prefs.library.Count == 0; } }
    internal static int SetupIndex(string step) { return Array.IndexOf(SetupOrder,step); }
    string SetupAt { get { return SetupOrder[Math.Max(0,Math.Min(setupStep,SetupOrder.Length - 1))]; } }
    bool SetupShowsShaders { get { return page == "setup" && SetupAt == "shaders"; } }
    string SetupName(string step) { return T("step" + Char.ToUpperInvariant(step[0]) + step.Substring(1)); }
    bool SetupOpens(int step) { return step < SetupIndex("pc") || prefs.library.Count > 0; }

    void OpenSetup() {
        setupStep = setupReached = 0; setupError = setupPicked = null; setupFolders = prefs.expandSections;
        setupGame = current != null && prefs.library.Contains(current) ? current : Library.Recent(prefs.library) ?? prefs.library.FirstOrDefault();
        Go("setup");
    }
    void Step(int next) {
        int before = setupStep;
        setupStep = Math.Max(0,Math.Min(SetupOrder.Length - 1,next)); setupReached = Math.Max(setupReached,setupStep);
        if (setupStep != SetupIndex("game")) setupError = null;
        if (setupStep >= SetupIndex("pc")) Guard(AdviseConsole);
        RenderPage(true,content => stage.Turn(content,Rise(setupStep - before))); RefreshRail();
        if (setupMain != null) FocusLater(setupMain);
    }
    static bool AtWork(ShaderState s) { return s.Running || s.Phase == ShaderPhase.Queued || s.Phase == ShaderPhase.Paused || s.Phase == ShaderPhase.Stopped; }
    bool SetupReady { get { var s = SetupShaderGame == null ? null : ShadersOf(SetupShaderGame); return s != null && s.EssentialReady && !AtWork(s); } }
    bool setupTicked;
    partial void SetupRail(Panel steps,Panel foot) {
        setupTicked = SetupReady;
        for (int i = 0; i < SetupOrder.Length; i++) {
            int index = i;
            string name = SetupName(SetupOrder[i]);
            bool done = i < setupReached && i != setupStep || SetupOrder[i] == "shaders" && i <= setupReached && setupTicked;
            var row = new DockPanel();
            var mark = done ? Icons.Draw("check",16,P("Ok")) : Words((i + 1).ToString(locale.Culture),14,20,P("Faint"),500);
            mark.Width = 18; mark.Margin = new Thickness(0,0,12,0); mark.VerticalAlignment = VerticalAlignment.Center;
            if (mark is TextBlock) ((TextBlock)mark).TextAlignment = TextAlignment.Center;
            DockPanel.SetDock(mark,Dock.Left); row.Children.Add(mark);
            var words = new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
            Kit.SetCenterText(words,true); row.Children.Add(words);
            var item = new RadioButton { Style = S("Nav"), GroupName = "setup", IsChecked = i == setupStep, Content = row, IsEnabled = SetupOpens(i) };
            if (!item.IsEnabled) row.SetResourceReference(OpacityProperty,"Dim");
            AutomationProperties.SetName(item,name);
            item.Checked += delegate { if (item.IsLoaded && setupStep != index) Guard(delegate { Step(index); }); };
            steps.Children.Add(item);
        }
        if (SetupAt == "shaders") return;
        var line = new DockPanel();
        var arrow = Icons.Draw("arrow-right",18,P("Muted")); arrow.Margin = new Thickness(0,0,12,0); arrow.VerticalAlignment = VerticalAlignment.Center;
        DockPanel.SetDock(arrow,Dock.Left); line.Children.Add(arrow);
        var label = new TextBlock { Text = T("setupSkip"), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        Kit.SetCenterText(label,true); line.Children.Add(label);
        var skip = new Button { Style = S("Ghost"), Content = line, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(12,0,12,0), MinHeight = Tokens.Number("control.railItem"), FontSize = Tokens.Number("type.nav.size"), FontWeight = FontWeights.Medium };
        Kit.SetRole(skip,"nav");
        AutomationProperties.SetName(skip,T("setupSkip"));
        skip.Click += delegate { Guard(delegate { Go("library"); }); };
        foot.Children.Add(skip);
    }

    FrameworkElement SetupPage() {
        setupMain = null; setupBar = null;
        if (!setupListens) { setupListens = true; ShadersChanged += SetupMoved; ChecksChanged += SetupChecked; }
        if (setupGame != null && !prefs.library.Contains(setupGame)) setupGame = null;
        var body = new StackPanel { Margin = new Thickness(14,2,28,2) };
        var foot = new DockPanel { LastChildFill = false, Margin = new Thickness(0,20,0,0) };
        switch (SetupAt) {
            case "welcome": SetupWelcome(body,foot); break;
            case "game": SetupYourGame(body,foot); break;
            case "pc": SetupPc(body,foot); break;
            case "look": SetupLook(body,foot); break;
            default: SetupShaders(body,foot); break;
        }
        var column = new Grid();
        column.RowDefinitions.Add(new RowDefinition()); column.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var scroll = PageScroller(new ScrollViewer { Style = S("PageScroll"), Content = body, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Focusable = false, Margin = new Thickness(-14,-2,-28,-2) });
        ScrollFade.SetSoft(scroll,true);
        column.Children.Add(scroll);
        Grid.SetRow(foot,1); column.Children.Add(foot);
        return new SetupFrame(SetupPicture(),column);
    }
    FrameworkElement SetupPicture() {
        var scene = new Grid { ClipToBounds = true };
        if (Materials.Contrast) return scene;
        scene.Children.Add(setupGame == null ? FaintMark(view.Height) : CoverHost(setupGame,"banner"));
        var c = pal["Page"];
        var fade = new LinearGradientBrush { StartPoint = new Point(0,0.5), EndPoint = new Point(1,0.5) };
        var stops = pal.Dark ? new[]{ new[]{1.0,0.3}, new[]{0.8,0.54}, new[]{0.36,0.77}, new[]{0.08,0.92}, new[]{0.0,1.0} } :
            new[]{ new[]{1.0,0.44}, new[]{0.97,0.54}, new[]{0.87,0.64}, new[]{0.68,0.74}, new[]{0.43,0.83}, new[]{0.18,0.91}, new[]{0.05,0.96}, new[]{0.0,1.0} };
        foreach (var stop in stops)
            fade.GradientStops.Add(new GradientStop(Color.FromArgb((byte)Math.Round(255 * stop[0]),c.R,c.G,c.B),stop[1]));
        fade.Freeze();
        scene.OpacityMask = fade;
        return scene;
    }
    void SetupHead(Panel body,string title,string line = null) {
        body.Children.Add(Headline(title,28,32,P("Ink"),true));
        if (line == null) return;
        var words = Words(line,14,21,P("Muted"),400,true); words.Margin = new Thickness(0,10,0,0); body.Children.Add(words);
    }
    TextBlock SetupLabel(Panel body,string text,double top = 22) {
        var t = Words(text,13,18,P("Muted"),500); t.Margin = new Thickness(0,top,0,8); body.Children.Add(t);
        return t;
    }
    void SetupFoot(DockPanel foot,bool back,params Button[] forward) {
        if (back) {
            var b = Btn(T("backStep"),delegate { Step(setupStep - 1); },"Ghost"); b.Margin = new Thickness(-12,0,0,0);
            DockPanel.SetDock(b,Dock.Left); foot.Children.Add(b);
        }
        if (forward.Length == 0) return;
        var ahead = new StackPanel { Orientation = Orientation.Horizontal };
        foreach (var b in forward) { b.Margin = new Thickness(8,0,0,0); ahead.Children.Add(b); }
        DockPanel.SetDock(ahead,Dock.Right); foot.Children.Add(ahead);
        setupMain = forward[forward.Length - 1]; setupMain.IsDefault = true;
    }
    Button SetupNext() { return BtnAfter(T("continueStep"),delegate { Step(setupStep + 1); },"Primary",Icons.Of("arrow-right")); }

    void SetupWelcome(Panel body,DockPanel foot) {
        SetupHead(body,T("setupWelcomeTitle"));
        SetupLabel(body,T("language"));
        var tongue = Dropdown(T("language"),new[]{T("system")}.Concat(Locale.Names).ToArray(),Array.IndexOf(Locale.Codes,prefs.language) + 1,
            i => SetLanguage(i == 0 ? "system" : Locale.Codes[i - 1]));
        tongue.HorizontalAlignment = HorizontalAlignment.Stretch;
        body.Children.Add(tongue);
        var coroq = PaneLink(T("coroqImport"),AskCoroqImport,null);
        AutomationProperties.SetName(coroq,T("coroqImport"));
        coroq.HorizontalAlignment = HorizontalAlignment.Left;
        coroq.Margin = new Thickness(-8,18,0,0);
        body.Children.Add(coroq);
        SetupImport(body);
        SetupFoot(foot,false,SetupNext());
    }
    Problem demoImport;
    void SetupImport(Panel body) {
        var trouble = demo ? demoImport : KelvaroqImport.Trouble;
        if (trouble == null) return;
        var name = Words(T("kelvaroqImportTitle"),14.5,20,P("Ink"),600,true); name.Margin = new Thickness(0,30,0,4); body.Children.Add(name);
        body.Children.Add(Words(locale.Error(trouble),13.5,19,P("Muted"),400,true));
        var again = Small(Btn(T("updateRestart"),StartAgain,"Button")); again.HorizontalAlignment = HorizontalAlignment.Left; again.Margin = new Thickness(0,12,0,0);
        body.Children.Add(again);
    }
    void StartAgain() {
        if (demo || working) return;
        using (var own = Process.GetCurrentProcess()) {
            string exe = own.MainModule.FileName;
            using (Process.Start(new ProcessStartInfo(exe,"--after-agent library " + own.Id.ToString(System.Globalization.CultureInfo.InvariantCulture)) {
                UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(exe) })) {}
        }
        Close();
    }

    void SetupYourGame(Panel body,DockPanel foot) {
        if (setupGame != null) {
            SetupFound(body,setupGame);
            SetupSaid(body,"Danger");
            SetupFoot(foot,true,SetupNext());
            return;
        }
        SetupHead(body,T("setupGameTitle"),T("setupGameText"));
        var folder = Btn(T("chooseFolder"),SetupPickFolder,"Primary");
        var zone = DropZone(168,folder,Btn(T("findGames"),FindGames,"Ghost")); zone.Margin = new Thickness(0,20,0,0);
        body.Children.Add(zone);
        var exe = PaneLink(T("chooseExe"),SetupPickExe,null); exe.HorizontalAlignment = HorizontalAlignment.Left; exe.Margin = new Thickness(-8,8,0,0);
        body.Children.Add(exe);
        SetupSaid(body,setupPicked == null ? "Teal" : "Danger");
        SetupFoot(foot,true);
        folder.IsDefault = true; setupMain = folder;
    }
    void SetupSaid(Panel body,string tone) {
        if (setupError == null) return;
        var said = AddNote(setupError,setupPicked,tone);
        body.Children.Add(said);
        Dispatcher.BeginInvoke(new Action(delegate { said.BringIntoView(); }),DispatcherPriority.Input);
    }
    void SetupFound(Panel body,GameEntry g) {
        SetupHead(body,g.Title);
        var where = Words(demo ? Demo.Folder(g.Title) : Product.Shown(Path.GetDirectoryName(g.path)),12.5,18,P("Muted"),400,true); where.FontFamily = Mono; where.Margin = new Thickness(0,10,0,0);
        body.Children.Add(where);
        var list = new StackPanel { Margin = new Thickness(0,22,0,0) };
        foreach (var row in ChecksOf(g).Where(r => r.Key == "gameFiles" || r.Key == "gameBuild" || r.Key == TrueKeys.Key)) SetupCheck(list,row,g);
        body.Children.Add(list);
        int more = prefs.library.Count - 1;
        if (more > 0) { var rest = Words(T("setupOthers",more),13.5,19,P("Muted"),400,true); rest.Margin = new Thickness(0,4,0,0); body.Children.Add(rest); }
        var other = PaneLink(T("setupAnother"),SetupPickFolder,null); other.HorizontalAlignment = HorizontalAlignment.Left; other.Margin = new Thickness(-8,12,0,0);
        body.Children.Add(other);
    }
    void SetupCheck(Panel list,HardwareCheck row,GameEntry g) {
        string tone = row.State == CheckState.Fail ? "Danger" : row.State == CheckState.Warn ? "Amber" : row.State == CheckState.Ok ? "Ok" : "Faint";
        string icon = row.State == CheckState.Fail ? "circle-x" : row.State == CheckState.Warn ? "triangle-exclamation-point" : row.State == CheckState.Ok ? "check" : "info";
        var line = new DockPanel { Margin = new Thickness(0,0,0,16) };
        var mark = Icons.Draw(icon,16,P(tone)); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,12,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = new StackPanel();
        words.Children.Add(Words(row.Label,14,20,P("Ink"),600,true));
        words.Children.Add(Words(row.Value,13.5,19,P("Muted"),400,true));
        if (!String.IsNullOrEmpty(row.Advice)) { var advice = Words(row.Advice,13.5,19,P("Ink"),400,true); advice.Margin = new Thickness(0,4,0,0); words.Children.Add(advice); }
        string fix = FixWord(row);
        if (fix != null) {
            var act = Small(Btn(fix,delegate { FixCheck(row,g); },"Button")); act.HorizontalAlignment = HorizontalAlignment.Left; act.Margin = new Thickness(0,8,0,0);
            AutomationProperties.SetName(act,fix + ", " + row.Label); words.Children.Add(act);
        }
        line.Children.Add(words);
        AutomationProperties.SetName(line,row.Label + ", " + row.Value);
        list.Children.Add(line);
    }

    string PickerStart() {
        try {
            if (!String.IsNullOrEmpty(setupPicked)) return Directory.Exists(setupPicked) ? setupPicked : Path.GetDirectoryName(setupPicked);
            return Library.LastFolder(prefs.library);
        } catch (ArgumentException) {}
        return null;
    }
    void SetupPickFolder() { var picked = AskFolder(); if (picked != null) SetupTake(picked); }
    void SetupPickExe() { var picked = AskExe(null); if (picked != null) SetupTake(picked); }
    void SetupTake(IEnumerable<string> paths) {
        int added;
        var refused = new List<KeyValuePair<string,string>>();
        var taken = TakeGames(paths,out added,refused);
        if (taken != null) setupGame = taken;
        setupError = taken == null && refused.Count > 0 ? refused[0].Value : null;
        setupPicked = refused.Count > 0 ? refused[0].Key : null;
        Step(SetupIndex("game"));
    }

    static readonly string[] SetupFacts = {"gpu","cpu","ram","disk","windows"};
    void SetupPc(Panel body,DockPanel foot) {
        if (hardware == null) {
            SetupHead(body,T("setupPcReading"));
            var spin = Theme.Spinner(28,P("Accent")); spin.HorizontalAlignment = HorizontalAlignment.Left; spin.Margin = new Thickness(0,20,0,0); body.Children.Add(spin);
            SetupFoot(foot,true,SetupNext());
            return;
        }
        var rows = ChecksOf(setupGame).Where(r => r.Group == CheckGroup.Pc || r.Key == "commit").ToList();
        var wrong = rows.Where(r => r.State == CheckState.Fail).Concat(rows.Where(r => r.State == CheckState.Warn)).ToList();
        SetupHead(body,wrong.Any(r => r.State == CheckState.Fail) ? T("setupPcFix") : wrong.Count == 0 ? T("setupPcReady") : wrong.Count == 1 ? T("setupPcOne") : T("setupPcMany",wrong.Count));
        var list = new StackPanel { Margin = new Thickness(0,22,0,0) };
        foreach (var row in wrong) SetupCheck(list,row,setupGame);
        body.Children.Add(list);
        foreach (string key in SetupFacts) {
            var row = rows.FirstOrDefault(r => r.Key == key);
            if (row == null || wrong.Contains(row)) continue;
            var fact = new StackPanel { Margin = new Thickness(0,0,0,14) };
            fact.Children.Add(Words(row.Label,13,18,P("Muted")));
            string value = SetupFact(row);
            fact.Children.Add(Words(value,14.5,20,P("Ink"),500,true));
            AutomationProperties.SetName(fact,row.Label + ", " + value);
            list.Children.Add(fact);
        }
        foreach (string line in SetupChosen(rows)) list.Children.Add(Words(line,13.5,19,P("Muted"),400,true));
        SetupFoot(foot,true,SetupNext());
    }
    internal IEnumerable<string> SetupChosen(List<HardwareCheck> rows) {
        if (prefs.onboarded || rows.Any(r => r.Key == "gpu" && r.State == CheckState.Fail)) yield break;
        if (prefs.console == "series-s") yield return T("setupSeriesS");
        var small = prefs.firstPreset != null ? null : Tuned;
        if (small == null || !small.SixGb) yield break;
        string preset = PresetTitle(GraphicsPresets.Find(FirstPreset));
        yield return hardware.Preferred.uma == true ? T("setupIntegrated",preset) : T("setupSixGb",small.VideoGiB + " " + T("gib"),preset);
    }
    string SetupFact(HardwareCheck row) {
        var card = row.Key == "gpu" ? hardware.Preferred : null;
        if (card == null || String.IsNullOrWhiteSpace(card.name)) return row.Shown ?? row.Value;
        string name = BrandMarks.Shown(card.name,BrandMarks.HardwareBrand(card.name,card.vendor));
        return card.vram > 0 && card.uma != true ? T("gpuValue",name,Size(card.vram)) : name;
    }
    string AdvisedConsole() {
        var t = Tuned;
        return t != null ? t.Console : FirstPreset == GraphicsPresets.Balanced || Requirements.Tier(hardware) == "low" ? "series-s" : "series-x";
    }
    bool CardKnown { get { return hardware != null && hardware.Preferred != null; } }
    void AdviseConsole() {
        if (!CardKnown || !prefs.adviceOwed || prefs.onboarded && !Product.Enabled(SkippedAdvice)) return;
        if (Tuned != null) ApplyTuning(Tuned,false);
        if (prefs.firstPreset != null) ChooseFirstPreset(prefs.firstPreset,true);
        else if (FirstPreset != GraphicsPresets.Balanced) WriteFirstPreset(FirstPreset,true);
        string console = AdvisedConsole();
        if (prefs.console != console) {
            prefs.console = console;
            foreach (var g in prefs.library.Where(g => g.lastPlayed == 0)) if (ShaderPrep.PerConsole) MoveTo(g,console); else g.console = console;
        }
        prefs.adviceOwed = false;
        Persist();
    }
    IEnumerable<GraphicsSettings> OwnWritings(PresetPc pc) {
        foreach (var t in new[]{ null, Tuned }.Distinct()) foreach (var with in new[]{ null, prefs.firstPreset == null ? null : new PresetPc { Lines = pc.Lines }, pc }.Distinct()) foreach (string look in new[]{ PictureLook.Console, FirstLook }.Distinct()) {
            var own = GraphicsSettings.Defaults();
            if (t != null) { own.RecommendPicture(t); own.SetRecommended(t); }
            if (with != null) GraphicsPresets.Write(GraphicsPresets.Find(FirstPreset),own,with);
            if (hardware != null && ArcRt.OffByDefault(hardware.Preferred) && own.RayTracingMode == "dxr") own.RayTracingMode = "off";
            PictureLook.Write(look,own);
            yield return GraphicsSettings.Of(own.Written());
        }
    }
    bool LeftAlone(string where) {
        var g = GraphicsSettings.Load(where);
        return !g.ReadOnly && OwnWritings(PcFor(g)).Any(own => SettingsChanged.Between(g,own).Count == 0);
    }
    bool NothingPicked { get {
        var rest = new Preferences();
        return prefs.console == rest.console && prefs.library.All(g => g.console == rest.console) && !prefs.streamPicked && prefs.streamBudget == rest.streamBudget
            && prefs.cardBudget == rest.cardBudget && AllSettingsHomes().All(LeftAlone);
    } }
    internal const string SkippedAdvice = "COROQ_SKIPPED_ADVICE";
    bool AdviseSkipped() {
        if (demo || CliRun != null || !CardKnown || !prefs.adviceOwed || !Product.Enabled(SkippedAdvice)) return false;
        bool given = NothingPicked;
        if (given) AdviseConsole(); else { prefs.adviceOwed = false; Persist(); }
        if (Diagnostics.Enabled)
            Diagnostics.LauncherLog(home,"First start left before its page about this PC: " + (given ? "what suits this PC is written, " + prefs.console + " and the preset " + FirstPreset
                : "something was picked since, nothing is written"));
        return given;
    }

    RadioButton SetupChoice(Panel list,string group,string name,string line,string mark,TextBlock end,bool on,Action act,string warning = null,Action again = null) {
        var row = new DockPanel { Margin = new Thickness(0,9,0,10) };
        if (end != null) { end.Margin = new Thickness(14,0,0,0); end.VerticalAlignment = VerticalAlignment.Top; DockPanel.SetDock(end,Dock.Right); row.Children.Add(end); }
        var words = new StackPanel();
        var head = Words(name,14.5,20,P("Ink"),600);
        if (!String.IsNullOrEmpty(mark)) {
            head.Inlines.Add(new Run("  "));
            head.Inlines.Add(new Run(mark) { FontSize = 13, FontWeight = FontWeights.Medium, Foreground = P("AccentLine") });
        }
        words.Children.Add(head);
        if (!String.IsNullOrEmpty(line)) words.Children.Add(Words(line,13,18,P("Muted"),400,true));
        if (!String.IsNullOrEmpty(warning)) words.Children.Add(Words(warning,12,16,P("Amber"),400,true));
        row.Children.Add(words);
        var item = new PickButton { Style = S("Nav"), GroupName = group, Content = row, IsChecked = on, Margin = new Thickness(-12,0,-12,4) };
        if (again != null) item.Again = delegate { Guard(again); };
        AutomationProperties.SetName(item,name + (String.IsNullOrEmpty(mark) ? "" : ", " + mark) + (String.IsNullOrEmpty(line) ? "" : ", " + line) + (String.IsNullOrEmpty(warning) ? "" : ", " + warning));
        item.Checked += delegate { if (item.IsLoaded) Guard(act); };
        list.Children.Add(item);
        return item;
    }
    void SetupLook(Panel body,DockPanel foot) {
        SetupHead(body,T("setupLookTitle"),T(prefs.onboarded ? "setupLookOnboarded" : prefs.library.Any(g => g.lastPlayed != 0) ? "setupLookPlayed" : "setupLookText"));
        var list = new StackPanel { Margin = new Thickness(0,18,0,0) };
        KeyboardNavigation.SetDirectionalNavigation(list,KeyboardNavigationMode.Cycle);
        string group = "look" + Guid.NewGuid().ToString("N");
        foreach (var preset in FirstPresets()) {
            var p = preset;
            SetupChoice(list,group,p.Name,p.Line,p.Note,null,p.Id == FirstPreset,delegate { ChooseFirstPreset(p.Id); },p.Warning);
        }
        body.Children.Add(list);
        SetupImageLook(body);
        SetupFoot(foot,true,SetupNext());
    }

    GameEntry SetupShaderGame {
        get {
            var queue = ShaderQueue();
            if (queue.Count > 0) return queue[0].Game;
            return setupGame ?? prefs.library.FirstOrDefault();
        }
    }
    void SetupLeave() {
        var g = prefs.library.Count == 1 ? prefs.library[0] : null;
        if (g != null) { detailsTab = "overview"; Go("details",g); } else Go("library");
    }
    Button SetupLeaveButton(string style) { return Btn(T(prefs.library.Count == 1 ? "setupToGame" : "setupToLibrary"),SetupLeave,style); }
    void SetupShaders(Panel body,DockPanel foot) {
        var g = SetupShaderGame;
        var state = g == null ? null : ShadersOf(g);
        if (state != null && AtWork(state)) { SetupRunning(body,foot,state); return; }
        if (SetupReady) {
            SetupHead(body,T("setupReadyTitle"),T("setupReadyText"));
            SetupFoot(foot,true,SetupLeaveButton("Ghost"),Btn(T("play"),delegate { SetupLeave(); Launch(g); },"Primary",Icons.Of("play")));
            return;
        }
        if (state == null || !state.Offers(ShaderAct.Prepare)) {
            SetupHead(body,T("setupShadersTitle"),T("setupShadersAfter"));
            SetupFolders(body);
            SetupFoot(foot,true,SetupLeaveButton("Primary"));
            return;
        }
        SetupHead(body,T("setupShadersTitle"),T("setupShadersIntro"));
        TextBlock essential = Words("",13,20,P("Muted")), complete = Words("",13,20,P("Muted")), threads = null;
        Action say = delegate {
            string mode = Precompile.Intensity(prefs.warmMode);
            essential.Text = ShaderTimeText(ShaderTimeFor(g,false,mode)); complete.Text = ShaderTimeText(ShaderTimeFor(g,true,mode));
            if (threads != null) threads.Text = SetupEffort(mode);
        };
        var list = new StackPanel { Margin = new Thickness(0,18,0,0) };
        KeyboardNavigation.SetDirectionalNavigation(list,KeyboardNavigationMode.Cycle);
        string group = "level" + Guid.NewGuid().ToString("N");
        SetupChoice(list,group,T("levelEssential"),T("levelEssentialNote"),null,essential,!CompleteChosen,delegate { SetupLevel(false); });
        SetupChoice(list,group,T("levelComplete"),T("levelCompleteNote"),null,complete,CompleteChosen,delegate { SetupLevel(true); },null,KeepComplete);
        body.Children.Add(list);
        threads = SetupIntensity(body,say);
        say();
        SetupFolders(body);
        SetupFoot(foot,true,Btn(T("later"),SetupLeave,"Ghost"),Btn(T("setupPrepare"),SetupPrepare,"Primary"));
    }
    string SetupEffort(string mode) {
        int all = Environment.ProcessorCount;
        return T(mode == "gentle" ? "effortGentle" : mode == "fast" ? "effortFast" : "effortQuiet",ShaderPace.Threads(mode,all),all);
    }
    TextBlock SetupIntensity(Panel body,Action said) {
        SetupLabel(body,T("warmMode"),14);
        var pick = (FrameworkElement)Segmented(T("warmMode"),new[]{T("warmModeGentle"),T("warmModeQuiet"),T("warmModeFast")},
            Math.Max(0,Array.IndexOf(Precompile.Intensities,Precompile.Intensity(prefs.warmMode))),
            i => { prefs.warmMode = Precompile.Intensities[i]; Persist(); IntensityChanged(); said(); },Precompile.QuietForced != "1",wrap:false);
        pick.HorizontalAlignment = HorizontalAlignment.Stretch;
        body.Children.Add(pick);
        var threads = Words(SetupEffort(Precompile.Intensity(prefs.warmMode)),13,18,P("Faint"),400,true); threads.Margin = new Thickness(0,8,0,0);
        body.Children.Add(threads);
        return threads;
    }
    void SetupLevel(bool complete) {
        prefs.prepLevel = complete ? "complete" : "essential";
        foreach (var g in prefs.library) if (complete) RequestComplete(g); else g.fullWanted = false;
        Persist();
    }
    void SetupPrepare() {
        var games = prefs.library.Where(g => ShadersOf(g).Offers(ShaderAct.Prepare)).ToList();
        foreach (var g in games.OrderBy(g => g == setupGame ? 0 : 1)) DoShaders(g,ShaderAct.Prepare);
        Step(SetupIndex("shaders"));
    }

    sealed class SetupBar { internal GameEntry Game; internal string Key; internal TextBlock Word, Percent, Count; internal ScaleTransform Fill; }
    SetupBar setupBar;
    bool setupListens;
    static string SetupKey(ShaderState s) { return String.Join("|",s.Phase,s.EssentialReady,s.Can,s.Percent.HasValue); }
    void SetupRunning(Panel body,DockPanel foot,ShaderState state) {
        var g = state.Game;
        bool stopped = state.Phase == ShaderPhase.Stopped, halted = stopped || state.Phase == ShaderPhase.Paused;
        SetupHead(body,T(halted ? "setupShadersTitle" : "setupRunningTitle"),stopped ? PaneMade(state) : T(halted ? "setupShadersIntro" : "setupRunningText"));
        var bar = new SetupBar { Game = g, Key = SetupKey(state) };
        var line = new DockPanel { Margin = new Thickness(0,24,0,8) };
        bar.Percent = Words("",14,20,P("Ink"),600); bar.Percent.Margin = new Thickness(14,0,0,0);
        Typography.SetNumeralAlignment(bar.Percent,FontNumeralAlignment.Tabular);
        DockPanel.SetDock(bar.Percent,Dock.Right); line.Children.Add(bar.Percent);
        bar.Word = Words("",14,20,P("Ink"),500,true); line.Children.Add(bar.Word);
        body.Children.Add(line);
        if (PaneBarShown(state)) {
            var track = Progress(state.Percent ?? -1,out bar.Fill,6);
            if (halted) track.Opacity = 0.55;
            body.Children.Add(track);
        }
        bar.Count = Words("",12.5,18,P("Faint")); bar.Count.FontFamily = Mono; bar.Count.Margin = new Thickness(0,8,0,0);
        body.Children.Add(bar.Count);
        SetupIntensity(body,delegate {});
        var act = halted ? ShaderAct.Resume : state.Offers(ShaderAct.Retry) ? ShaderAct.Retry : ShaderAct.Pause;
        Func<string,Button> move = style => Btn(ShaderActWord(act),delegate { DoShaders(g,act); },style,Icons.Of(ActIcon(act)));
        bool leads = halted && !state.EssentialReady && state.Offers(act);
        if (!leads && state.Offers(act)) {
            var small = Small(move("Button")); small.HorizontalAlignment = HorizontalAlignment.Left; small.Margin = new Thickness(0,18,0,0); body.Children.Add(small);
        }
        setupBar = bar;
        SetupSay(state);
        if (state.EssentialReady) SetupFoot(foot,true,SetupLeaveButton("Ghost"),Btn(T("play"),delegate { SetupLeave(); Launch(g); },"Primary",Icons.Of("play")));
        else if (leads) SetupFoot(foot,true,SetupLeaveButton("Ghost"),move("Primary"));
        else SetupFoot(foot,true,SetupLeaveButton("Primary"));
    }
    string SetupWord(ShaderState s) {
        string said = s.Phase == ShaderPhase.Stalled ? ShaderWord(s) : s.Phase == ShaderPhase.Preparing ? RunStep(s) : "";
        return said.Length > 0 ? said : T(ShaderState.WordKey(s.Phase));
    }
    void SetupSay(ShaderState s) {
        setupBar.Word.Text = SetupWord(s);
        setupBar.Percent.Text = PaneBarShown(s) ? ShaderPercent(s) : "";
        setupBar.Count.Text = s.Total > 0 ? T("updateAmount",Grouped(s.Done),Grouped(s.Total)) : "";
        if (setupBar.Fill != null && s.Percent.HasValue) Motion.To(setupBar.Fill,ScaleTransform.ScaleXProperty,s.Percent.Value,400);
    }
    void SetupChecked() {
        if (page != "setup" || Locked) return;
        if (setupStep >= SetupIndex("pc")) Guard(AdviseConsole);
        if (SetupAt == "pc" || SetupAt == "game") DrawAgain(() => setupMain);
    }
    void SetupMoved(ShaderState s) {
        if (!SetupShowsShaders || Locked) return;
        if (setupBar == null || SetupShaderGame != setupBar.Game || s.Game == setupBar.Game && SetupKey(s) != setupBar.Key) { DrawAgain(() => setupMain); if (SetupReady != setupTicked) RefreshRail(); }
        else if (s.Game == setupBar.Game) SetupSay(s);
    }

    internal const string CacheChoiceVariable = "COROQ_SETUP_CACHE_CHOICE";
    internal static bool CacheChoiceOffered(Preferences p) {
        return Product.Enabled(CacheChoiceVariable) && Product.Enabled("COROQ_LAUNCHER_STORAGE")
            && !p.library.Any(g => g.shaders == "ready" || g.prepared > 0);
    }
    void SetupFolders(Panel body) {
        bool data = StorageChoice.Enabled && Product.Enabled("COROQ_LAUNCHER_STORAGE") && PlayerProfiles.InUse(prefs) == null, cache = CacheChoiceOffered(prefs);
        if (!data && !cache) return;
        string root = (Path.GetPathRoot(CheckedCache ?? "") ?? "").TrimEnd('\\');
        long? free = demo ? 412L << 30 : Requirements.FreeBytes(prefs.ActiveCache);
        var fold = Fold(body,T("setupFolders"),setupFolders,on => setupFolders = on,free.HasValue ? T("diskValue",Size(free.Value),root) : null);
        ((FrameworkElement)body.Children[body.Children.Count - 1]).Margin = new Thickness(-12,18,-12,0);
        if (cache) SetupFolder(fold,true);
        if (data) SetupFolder(fold,false);
    }
    void SetupFolder(Panel list,bool cache) {
        string label = T(cache ? "stepShaders" : "gameTabSaves"), path = demo ? (cache ? @"C:\Indica\cache" : @"C:\Indica\data") : Product.Shown(cache ? prefs.cache : prefs.data);
        var move = Small(Btn(T("move"),delegate { MoveStorage(cache); },"Button"));
        AutomationProperties.SetName(move,label + ", " + T("move"));
        Entry(list,label,move,cache ? path + "\n" + T("setupCacheHint") : path);
    }
    void LeaveSetup() {
        Guard(delegate { AdviseSkipped(); });
        prefs.onboarded = true; setupStep = setupReached = 0; setupError = setupPicked = null; setupGame = null; setupBar = null;
        Guard(Persist);
        if (!demo)
            try { GraphicsSettings.Ensure(home,prefs.language); SharedWritten(); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        TourWhenReady();
    }
}
}
