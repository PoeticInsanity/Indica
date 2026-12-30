// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    const string KeptShot = "settings-updates-kept", KeptAskShot = "settings-updates-kept-ask", MfgDriverShot = "settings-pc-mfg", Windows10Shot = "settings-pc-windows10";
    static readonly string[] AppPages = { "settings-general","settings-pc","settings-pc-asking","settings-pc-unsupported","settings-pc-hybrid",Windows10Shot,"settings-pc-nvidia","settings-storage",
        "settings-storage-menu","settings-storage-end","settings-updates","settings-updates-waiting","settings-updates-downloading","settings-updates-ready","settings-updates-login","settings-updates-closed","settings-updates-blocked",
        "settings-privacy","settings-agents","settings-agents-end","settings-about","settings-about-broken","news","news-waiting","news-downloading","news-ready","news-refused","news-login","news-closed","news-blocked","news-all","news-earlier","whats-new","help","help-end","help-quiet",
        "report-problem","report-preview","report-saved","report-export" };

    partial void AppShots(List<string> names) {
        names.AddRange(AppPages);
        if (KeptVersion.Enabled) names.AddRange(new[]{ KeptShot,KeptAskShot });
        if (Product.Enabled(Requirements.MfgDriverSwitch)) names.Add(MfgDriverShot);
    }
    partial void AppShot(string shot,bool drawn) {
        if (drawn) { AppDrawn(shot); AppReset(); return; }
        AppReset();
        var parts = shot.Split('-');
        page = parts[0] == "settings" || parts[0] == "news" ? parts[0] : shot == "whats-new" ? "library" : "help";
        if (page == "settings") section = parts[1];
        if (section == "pc") AppPc(shot);
        if (shot == "settings-updates-ready" || shot == "news-ready") { feedReady = DemoNext(); updateRebuilds = true; }
        demoFeed = DemoFeedOf(parts[parts.Length - 1]);
        if (shot == KeptShot || shot == KeptAskShot) demoKept = new Kept { Version = DemoPrevious(Product.Version), Folder = "" };
        if (shot == "settings-about-broken") demoComponents = ComponentFiles.Samples().Select(f => f.Label == "FSR" ? new ComponentFiles.Found { Label = f.Label, Version = f.Version, State = "changed" } : f).ToList();
        if (News != null && (shot == "news-all" || shot == "news-earlier")) { newsShown = News.releases[shot == "news-all" ? 0 : 1].version; newsOpen.Add(newsShown); }
        if (page == "help" && shot != "help-quiet") demoStops = DemoStops();
        prefs.updateDownload = shot != "settings-updates-waiting" && shot != "news-waiting";
    }
    void AppReset() {
        feedReady = null; updateRebuilds = false;
        demoFeed = null; demoKept = null; demoStops = null; demoComponents = null; demoOs = null;
        newsOpen.Clear(); newsShown = null;
    }
    EngineOs demoOs;
    partial void CheckMfgCapture(TextBlock message);
    static void SetMfgLaptop(Gpu gpu) {
        gpu.name = "NVIDIA GeForce RTX 5070 Ti Laptop GPU";
        gpu.driver = "32.0.15.7215";
        gpu.driver_date = null;
    }
    void AppPc(string shot) {
        var gpu = hardware.gpus[0];
        if (shot == "settings-pc-asking") { demoGameModeOff = true; gpu.upload_heap = false; gpu.cpu_visible = 256L << 20; }
        if (shot == MfgDriverShot) SetMfgLaptop(gpu);
        if (shot == Windows10Shot) {
            gpu.name = "NVIDIA GeForce RTX 5070"; gpu.vram = 12L << 30; gpu.cpu_visible = null; gpu.upload_heap = null;
            hardware.Build = "19045"; hardware.Release = "22H2";
            demoOs = new EngineOs { Build = 19045, Windows11 = false, Supported = true };
            demoOs.Missing.Add(new KeyValuePair<string,int>("gpu_upload_heap",Requirements.UploadHeapBuild));
        }
        if (shot == "settings-pc-hybrid") {
            gpu.name = "NVIDIA GeForce RTX 4070 Laptop GPU"; gpu.vram = 8L << 30;
            hardware.gpus = new[]{ new Gpu { name = "Intel Iris Xe Graphics", vendor = 0x8086, vram = 128L << 20, fl12 = true, uma = true,
                sm66 = true, mesh = true, bindless = true, root11 = true }, gpu };
        }
        if (shot == "settings-pc-unsupported") {
            gpu.name = "Intel UHD Graphics"; gpu.vendor = 0x8086; gpu.vram = 128L << 20; gpu.mesh = false; gpu.uma = true; gpu.driver = null; gpu.dxr = 0;
            hardware.Cpu = "Intel Core i5"; hardware.physical = 4; hardware.logical = 8; hardware.ram = 8L << 30;
        }
    }
    static string DemoNext() {
        var core = ReleaseNumber.Parse(Product.Version).Core;
        return new Version(core.Major,core.Minor,core.Build + 1).ToString(3);
    }
    FeedView DemoFeedOf(string state) {
        string next = DemoNext();
        if (state == "waiting") return FeedAs(FeedPhase.Available,next,T("updateAvailable",next),null);
        if (state == "ready") return FeedAs(FeedPhase.Ready,next,T("updateReadyTitle",next),UpdateReadyText());
        if (state == "downloading") {
            var loading = FeedAs(FeedPhase.Downloading,next,T("updateDownloading",next),T("updateAmountLeft",Size(31L << 20),Size(48L << 20),Duration(14)));
            loading.Fraction = 31.0 / 48;
            return loading;
        }
        if (state == "closed") return FeedAs(FeedPhase.Unwritable,next,T("updateAvailable",next),FeedReason(new FeedResult { Error = new Problem("updateFolderUnwritable",@"C:\Program Files\Indica","Access is denied") }));
        if (state == "refused") return FeedAs(FeedPhase.Refused,next,T("updateRefused"),T("updateUntrusted"));
        if (state == "blocked") {
            var blocked = FeedAs(FeedPhase.Available,next,T("updateAvailable",next),Follow(T("updateWhy." + UpdateFeed.Server),FeedDirect()));
            blocked.Link = ProductNames.Latest;
            return blocked;
        }
        if (state != "login") return null;
        var asked = FeedAs(FeedPhase.Unreachable,null,T("updateUnreachable"),Follow(T("updateWhy." + UpdateFeed.Login),T("updateKeeps",Product.Version)));
        asked.Page = true;
        return asked;
    }
    List<PastStop> DemoStops() {
        Func<int,double,double,string,int,bool,PastStop> stop = (game,hours,minutes,cause,code,frozen) => new PastStop { At = Demo.Clock.AddHours(-hours),
            Crash = new Crash { Game = prefs.library[game], Code = 1, EngineCode = code, Cause = cause, Frozen = frozen, Duration = TimeSpan.FromMinutes(minutes) } };
        return new List<PastStop> { stop(0,2,42,"device-removed",4,false), stop(0,26,16,"crash",3,true), stop(2,75,3,"out-of-memory",6,false) };
    }
    void AppDrawn(string shot) {
        LayRoot();
        if (shot == "settings-pc-nvidia") ScrollToShow(nvRepairButton);
        if (shot == MfgDriverShot) {
            var advice = LogicalAll<TextBlock>(root).Single(t => t.Text == "572.15\n" + T("adviceMfgDriver","572.16"));
            ScrollToShow(advice);
            CheckMfgCapture(advice);
        }
        if (shot.EndsWith("-end",StringComparison.Ordinal)) ScrollDown(stage);
        if (shot == "settings-storage-menu") Push(Logical(stage).OfType<Button>().First(b => NameOf(b).StartsWith(T("more") + ", ",StringComparison.Ordinal)));
        if (shot == KeptAskShot) AskRollback(demoKept);
        if (shot == "whats-new" && News != null) WhatsNewCard(News.releases[0]);
        if (shot.StartsWith("report-",StringComparison.Ordinal)) ShowReport(null,shot == "report-problem" || shot == "report-preview");
        if (shot == "report-saved") ReportSaved(reportResult,@"C:\Reports\indica-diagnostics-" + Demo.Clock.ToString("yyyyMMdd-HHmmss",CultureInfo.InvariantCulture) + ".zip");
        if (shot == "report-preview") {
            var fold = LogicalAll<ToggleButton>(overlay).Single(b => NameOf(b) == T("reportPreview"));
            fold.IsChecked = true; Push(fold);
        }
        if (shot == "report-saved" || shot == "report-preview") ScrollDown(overlay);
    }
    static void Push(ButtonBase button) { button.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent)); }
    void ScrollDown(DependencyObject inside) {
        LayRoot();
        var scroller = Below<ScrollViewer>(inside).Where(s => s.ScrollableHeight > 0).OrderByDescending(s => s.ActualHeight).FirstOrDefault();
        if (scroller == null) return;
        scroller.ScrollToBottom();
        root.UpdateLayout();
    }
}
}
