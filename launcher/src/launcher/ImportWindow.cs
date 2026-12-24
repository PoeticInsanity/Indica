// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Runtime.ExceptionServices;
using System.Threading;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Threading;

namespace Coroq {
internal static class ImportWindow {
    internal static int DelayMs = 400;

    internal sealed class View {
        internal readonly GlassWindow Window;
        internal readonly TextBlock Line;
        readonly Locale words;
        readonly ColumnDefinition done = new ColumnDefinition(), left = new ColumnDefinition();

        internal View(Locale locale,bool dark) {
            words = locale;
            var pal = new Palette(dark);
            Window = new GlassWindow(dark,ProductNames.Product) { Width = 480, SizeToContent = SizeToContent.Height, ShowInTaskbar = true,
                WindowStartupLocation = WindowStartupLocation.CenterScreen };
            TextSize.Fit(Window,null);
            var body = new StackPanel { Margin = new Thickness(24,8,24,28) };
            body.Children.Add(new TextBlock { Text = words.T("kelvaroqImportTitle"), FontFamily = Theme.Title, FontWeight = Theme.WeightOf("title"), FontStretch = Theme.StretchOf("title"),
                FontSize = Tokens.Number("type.sectionTitle.size"), Foreground = pal.Brush("Ink"), TextWrapping = TextWrapping.Wrap });
            Line = new TextBlock { FontFamily = Theme.Text, FontSize = Tokens.Number("type.body.size"), Foreground = pal.Brush("Muted"), TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0,8,0,16) };
            AutomationProperties.SetLiveSetting(Line,AutomationLiveSetting.Polite);
            body.Children.Add(Line);
            var bar = new Grid { Height = 4 };
            bar.ColumnDefinitions.Add(done); bar.ColumnDefinitions.Add(left);
            var track = new Border { Background = pal.Brush("Edge"), CornerRadius = Theme.Round("bar") };
            Grid.SetColumnSpan(track,2);
            bar.Children.Add(track);
            bar.Children.Add(new Border { Background = pal.Brush("Accent"), CornerRadius = Theme.Round("bar") });
            body.Children.Add(bar);
            Window.Content = body;
            Show(0,0);
        }
        internal void Show(long at,long total) {
            Line.Text = total > 0 ? words.T("kelvaroqImportCopying",Mb(at),Mb(total)) : "\u00a0";
            double share = total > 0 ? Math.Max(0,Math.Min(1,(double)at / total)) : 0;
            done.Width = new GridLength(share,GridUnitType.Star); left.Width = new GridLength(1 - share,GridUnitType.Star);
        }
        string Mb(long bytes) { return ((bytes + (1 << 20) - 1) >> 20).ToString("N0",words.Culture); }
    }

    internal static void Run(Func<Locale> words,bool dark,Action<Action<long,long>> work,Action stop) {
        long done = 0, total = 0;
        ExceptionDispatchInfo failed = null;
        var worker = new Thread(() => {
            try { work((at,of) => { Interlocked.Exchange(ref total,of); Interlocked.Exchange(ref done,at); }); }
            catch (Exception e) { failed = ExceptionDispatchInfo.Capture(e); }
        }) { IsBackground = true, Name = "import" };
        worker.Start();
        if (!worker.Join(DelayMs)) {
            var view = new View(words(),dark);
            var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(150) };
            timer.Tick += delegate {
                view.Show(Interlocked.Read(ref done),Interlocked.Read(ref total));
                if (!worker.IsAlive) view.Window.Close();
            };
            view.Window.Closing += (s,e) => { if (!worker.IsAlive) return; e.Cancel = true; stop(); };
            timer.Start();
            view.Window.ShowDialog();
            timer.Stop();
        }
        worker.Join();
        if (failed != null) failed.Throw();
    }
}
}
