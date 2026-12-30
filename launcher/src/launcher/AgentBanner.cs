// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace Coroq {
internal static class AgentBanner {
    static readonly Palette Pal = new Palette(SystemDark());
    static bool SystemDark() {
        try { return Convert.ToInt32(Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize","AppsUseLightTheme",1) ?? 1) == 0; }
        catch (Exception e) { if (e is System.Security.SecurityException || e is System.IO.IOException || e is FormatException || e is InvalidCastException) return false; throw; }
    }
    static readonly Brush Panel = Pal.Brush("Surface"), Ink = Pal.Brush("Ink"), Edge = EdgeBrush();
    internal static Color EdgeColor { get { return Pal["EdgeStrong"]; } }
    static Brush EdgeBrush() {
        var edge = new SolidColorBrush(Pal["EdgeStrong"]);
        if (AgentPolicy.ShareEdge) edge.Freeze();
        return edge;
    }
    static TextBlock Line(string text,double size,Brush brush,FontWeight weight) {
        return new TextBlock { Text = text, FontSize = size, Foreground = brush, FontWeight = weight, FontFamily = weight == FontWeights.SemiBold ? Theme.Title : Theme.Text,
            TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0,0,0,8) };
    }
    static Button Button(string text,bool primary) {
        var b = GlassDialog.Pill(text,primary,Pal);
        b.BorderBrush = Edge; b.Margin = new Thickness(8,0,0,0);
        return b;
    }
    internal static Locale Words(string language) {
        try { return new Locale(language ?? "en"); } catch (Exception e) { if (e is ArgumentException || e is KeyNotFoundException || e is System.IO.IOException) return new Locale("en"); throw; }
    }

    internal static string Title(string kind) {
        switch (kind) {
            case "apply": return "agentConsentApply";
            case "apply-cli": return "agentConsentApplyCli";
            case "prep": return "agentConsentPrep";
            case "profile-save": return "agentConsentProfileSave";
            case "profile-replace": return "agentConsentProfileReplace";
            case "profile-delete": return "agentConsentProfileDelete";
            case "profile-replace-cli": return "agentConsentProfileReplaceCli";
            case "profile-delete-cli": return "agentConsentProfileDeleteCli";
            case "launch": return "agentConsentLaunch";
            case "stop-game": return "agentConsentStopGame";
            case "stop-game-cli": return "agentConsentStopGameCli";
            case "save-snapshot": return "agentConsentSaveSnapshot";
            case "save-snapshot-cli": return "agentConsentSaveSnapshotCli";
            case "save-restore": return "agentConsentSaveRestore";
            case "save-restore-cli": return "agentConsentSaveRestoreCli";
            case "mod-on": return "agentConsentModOn";
            case "mod-on-cli": return "agentConsentModOnCli";
            case "mod-add": return "agentConsentModAdd";
            case "mod-add-cli": return "agentConsentModAddCli";
            case "mod-off": return "agentConsentModOff";
            case "mod-off-cli": return "agentConsentModOffCli";
            case "shaders-clear": return "agentConsentShadersClear";
            case "shaders-clear-cli": return "agentConsentShadersClearCli";
            case "controls": return "agentConsentControls";
            case "controls-cli": return "agentConsentControlsCli";
            case "read": return "agentConsentRead";
            default: return "agentConsentBench";
        }
    }
    static List<string> NotesText(Locale words,AgentPolicy.Ask ask) {
        var notes = new List<string>();
        if (ask.Needs.Count > 0) { string why = words.T("modsWhyFiles",words.Listed(ask.Needs.ToArray())); notes.Add(Char.ToUpperInvariant(why[0]) + why.Substring(1)); }
        notes.AddRange(ask.Notes.Select(n => words.T(n)));
        return notes;
    }
    internal static string ChangesText(Locale l,AgentPolicy.Ask ask) { return l.T("agentConsentChanges",l.Series(ask.Changes)); }
    internal static List<string> Lines(Locale words,AgentPolicy.Ask ask) {
        var lines = new List<string> { words.T(Title(ask.Kind)) };
        if (ask.Game != null) lines.Add(words.T("agentConsentGame",ask.Game));
        if (ask.Profile != null) lines.Add(words.T("agentConsentProfile",ask.Profile));
        if (ask.DetailKey != null) lines.Add(words.T(ask.DetailKey,ask.DetailArgs ?? new object[0]));
        lines.AddRange(NotesText(words,ask));
        if (ask.Changes.Count > 0) lines.Add(ChangesText(words,ask));
        if (ask.WindowCloses) lines.Add(words.T("agentConsentScreen"));
        return lines;
    }
    internal static string AskConsent(AgentPolicy.Ask ask,int seconds) {
        if (Product.TestHeadless) return "refused";
        string answer = "refused";
        var thread = new Thread(() => {
            var dialog = new ConsentDialog(ask,seconds);
            dialog.View.Closed += delegate { Dispatcher.CurrentDispatcher.BeginInvokeShutdown(DispatcherPriority.Background); };
            dialog.View.Show();
            Dispatcher.Run();
            answer = dialog.Answer;
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.IsBackground = true;
        thread.Start();
        thread.Join();
        return answer;
    }

    internal sealed class ConsentDialog {
        internal readonly Window View;
        internal readonly Button Allow, Refuse;
        internal string Answer { get; private set; }
        readonly Locale words;
        readonly TextBlock countdown;
        readonly DispatcherTimer timer;
        int left;

        internal ConsentDialog(AgentPolicy.Ask ask,int seconds) {
            Answer = "refused";
            words = Words(ask.Language);
            var window = new GlassWindow(Pal.Dark,ProductNames.Product) { Width = 520, SizeToContent = SizeToContent.Height,
                Topmost = true, ShowInTaskbar = true, WindowStartupLocation = WindowStartupLocation.CenterScreen };
            TextSize.Fit(window,null);
            View = window;
            var body = new StackPanel { Margin = new Thickness(28,8,28,24) };
            var heading = Line(words.T(Title(ask.Kind)),Tokens.Number("type.sectionTitle.size"),Ink,FontWeights.SemiBold);
            heading.LineHeight = Tokens.Number("type.sectionTitle.line"); heading.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
            Theme.Face(heading,"title");
            body.Children.Add(heading);
            if (ask.Game != null) body.Children.Add(Line(words.T("agentConsentGame",ask.Game),14,Ink,FontWeights.Normal));
            if (ask.Profile != null) body.Children.Add(Line(words.T("agentConsentProfile",ask.Profile),14,Ink,FontWeights.Normal));
            if (ask.DetailKey != null) body.Children.Add(Line(words.T(ask.DetailKey,ask.DetailArgs ?? new object[0]),13,Ink,FontWeights.Normal));
            foreach (string note in NotesText(words,ask)) body.Children.Add(Line(note,13,Ink,FontWeights.Normal));
            if (ask.Changes.Count > 0) body.Children.Add(new ScrollViewer { MaxHeight = 240, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                Content = Line(ask.Kind == "read" ? words.T("agentConsentRequest",words.Series(ask.Changes)) : ChangesText(words,ask),13,Ink,FontWeights.Normal) });
            if (ask.Games > 0) body.Children.Add(Line(ask.Allowed > ask.Games ? words.T("agentConsentGamesUpTo",ask.Games,ask.Allowed,Math.Max(1,ask.Minutes))
                : words.T("agentConsentGames",ask.Games,Math.Max(1,ask.Minutes)),13,Ink,FontWeights.Normal));
            if (ask.WindowCloses) body.Children.Add(Line(words.T("agentConsentScreen"),13,Ink,FontWeights.Normal));
            countdown = Line(words.T("agentConsentCountdown",seconds),12,Ink,FontWeights.Normal);
            body.Children.Add(countdown);
            var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0,8,0,0) };
            Allow = Button(words.T("agentConsentAllow"),false);
            Refuse = Button(words.T("agentConsentRefuse"),true);
            Refuse.IsDefault = true; Refuse.IsCancel = true;
            Allow.Click += delegate { Answer = "granted"; View.Close(); };
            Refuse.Click += delegate { Answer = "refused"; View.Close(); };
            row.Children.Add(Allow); row.Children.Add(Refuse);
            body.Children.Add(row);
            View.Content = new Border { BorderBrush = Edge, BorderThickness = new Thickness(0), Child = body };
            left = seconds;
            timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
            timer.Tick += delegate { Tick(); };
            View.Loaded += delegate { View.Activate(); Refuse.Focus(); timer.Start(); };
            View.Closed += delegate { timer.Stop(); };
        }
        internal void Tick() {
            left--;
            countdown.Text = words.T("agentConsentCountdown",Math.Max(0,left));
            if (left <= 0) { Answer = "timeout"; timer.Stop(); View.Close(); }
        }
    }

    internal sealed class Banner {
        Window window;
        TextBlock text;
        System.Windows.Forms.NotifyIcon icon;
        readonly Locale words;
        internal Window View { get { return window; } }
        internal Banner(string language,Action stop,bool preview = false) {
            words = Words(language);
            if (Product.TestHeadless && !preview) return;
            text = new TextBlock { Foreground = Ink, FontSize = 13, FontFamily = Theme.Text, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(18,0,10,0) };
            var stopButton = Button(words.T("agentBannerStop"),false);
            stopButton.Height = 28; stopButton.MinWidth = 90;
            stopButton.Click += delegate { stop(); };
            var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0,6,6,6) };
            row.Children.Add(text); row.Children.Add(stopButton);
            double by = TextSize.In(TextSize.Chosen,WindowFit.Room(null));
            if (by != 1) row.LayoutTransform = TextSize.By(by);
            window = new Window { WindowStyle = WindowStyle.None, ResizeMode = ResizeMode.NoResize, Topmost = true, ShowInTaskbar = false, ShowActivated = false,
                AllowsTransparency = true, SizeToContent = SizeToContent.WidthAndHeight, Background = Brushes.Transparent, FontFamily = Theme.Text,
                Content = new Border { Background = Panel, BorderBrush = Edge, BorderThickness = new Thickness(1), CornerRadius = Theme.Round("toast"), Child = row } };
            if (preview) {
                window.Topmost = false;
                window.Left = window.Top = -32000;
                return;
            }
            window.Loaded += delegate { window.Left = (SystemParameters.PrimaryScreenWidth - window.ActualWidth) / 2; window.Top = 8; };
            try {
                icon = new System.Windows.Forms.NotifyIcon { Text = ProductNames.Product, Visible = true };
                icon.Icon = System.Drawing.Icon.ExtractAssociatedIcon(System.Reflection.Assembly.GetExecutingAssembly().Location);
                icon.Click += delegate { stop(); };
            } catch (Exception e) { if (!(e is ArgumentException || e is System.ComponentModel.Win32Exception || e is System.IO.IOException)) throw; icon = null; }
        }
        internal void Show(int step,int steps,int minutesLeft,bool measuring) {
            string said = words.T("agentBanner",step,steps,Math.Max(1,minutesLeft));
            if (icon != null) icon.Text = said.Length > 63 ? said.Substring(0,63) : said;
            if (window == null) return;
            text.Text = said;
            if (measuring) { if (window.IsVisible) window.Hide(); return; }
            if (!window.IsVisible) window.Show();
        }
        internal void Close() {
            if (window != null) window.Close();
            if (icon != null) { icon.Visible = false; icon.Dispose(); icon = null; }
        }
        internal void Summary(string title,string body) {
            if (icon == null) return;
            try { icon.ShowBalloonTip(8000,title,body,System.Windows.Forms.ToolTipIcon.Info); } catch (InvalidOperationException) {}
        }
    }

    internal static Func<int,int,bool> OpenProbe;
    internal static bool AskOpen(string language,int step,int steps) {
        if (OpenProbe != null) return OpenProbe(step,steps);
        if (Product.TestHeadless) return false;
        var l = Words(language);
        bool stop = true;
        var window = new GlassWindow(Pal.Dark,ProductNames.Product) { Width = 460, SizeToContent = SizeToContent.Height,
            Topmost = true, WindowStartupLocation = WindowStartupLocation.CenterScreen };
        TextSize.Fit(window,null);
        var body = new StackPanel { Margin = new Thickness(28,8,28,24) };
        body.Children.Add(Line(l.T("agentOpenTitle",step,steps),16,Ink,FontWeights.SemiBold));
        var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right, Margin = new Thickness(0,8,0,0) };
        var finish = Button(l.T("agentOpenFinish"),false);
        var open = Button(l.T("agentOpenStop"),true);
        open.IsDefault = true;
        finish.Click += delegate { stop = false; window.Close(); };
        open.Click += delegate { stop = true; window.Close(); };
        row.Children.Add(finish); row.Children.Add(open);
        body.Children.Add(row);
        window.Content = new Border { BorderBrush = Edge, BorderThickness = new Thickness(0), Child = body };
        window.Loaded += delegate { window.Activate(); open.Focus(); };
        window.ShowDialog();
        return stop;
    }
}
}
