// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    internal static Func<PageFileResult> PageFileRestoreProbe;
    PageFileNotice demoPageFile, shownPageFile;
    bool pageFilePending;

    bool SessionUsesCommit {
        get { return CommitAdvice.HeadroomOnly && (playing || warmGame != null); }
    }

    static PageFileNotice DemoPageFileNotice(string shot) {
        switch (shot) {
            case "library-pagefile-restart":
                return PageFileRestore.Notice(new[]{@"?:\pagefile.sys"},true,null);
            case "library-pagefile":
            case "details-pagefile":
                return PageFileRestore.Notice(new[]{@"C:\pagefile.sys 4096 4096"},false,12L << 30);
            case "library-pagefile-room":
                return PageFileRestore.Notice(new[]{@"C:\pagefile.sys 32768 32768"},false,50L << 30);
            case "details-pagefile-room":
                return PageFileRestore.Notice(new[]{@"C:\pagefile.sys 24576 24576"},false,58L << 30);
            default:
                return PageFileNotice.None;
        }
    }

    PageFileNotice ReadPageFileNotice() {
        if (!PageFileRestore.Enabled || SessionUsesCommit) return PageFileNotice.None;
        if (demo) return demoPageFile;
        if (Product.TestHeadless || CliRun != null) return PageFileNotice.None;
        var entries = Requirements.PagingFiles();
        return PageFileRestore.Notice(entries,pageFilePending,CommitAdvice.RoomNow(entries));
    }

    void RefreshPageFileNotice() {
        if (!working && (page == "library" || page == "details") && shownPageFile != ReadPageFileNotice())
            RenderPage(false);
    }

    void AddPageFileNotice(Panel body,bool restartOnly = false) {
        shownPageFile = ReadPageFileNotice();
        if (shownPageFile == PageFileNotice.Fixed) pageFilePending = false;
        if (shownPageFile == PageFileNotice.Restart) body.Children.Add(Warning(T("pageFileRestart")));
        if (restartOnly || shownPageFile != PageFileNotice.Fixed) return;
        var strip = Warning(T(CommitAdvice.HeadroomOnly ? "commitGateTitle" : "pageFileFixed"),working ? null : T("pageFileRestore"),delegate { RestorePageFile(); },null,"Danger");
        strip.ToolTip = T("pageFileConsent"); AutomationProperties.SetHelpText(strip,T("pageFileConsent"));
        body.Children.Add(strip);
    }

    void RestorePageFile(Action after = null) {
        if (((demo || Product.TestHeadless) && PageFileRestoreProbe == null) || CliRun != null || working || SessionUsesCommit) return;
        if (ReadPageFileNotice() != PageFileNotice.Fixed) { if (after != null) after(); return; }
        var result = PageFileResult.Unchanged;
        Work(() => Task.Run(delegate {
            result = PageFileRestoreProbe != null ? PageFileRestoreProbe()
                : PageFileRestore.Restore(Requirements.PagingFiles,WindowsPowerShell.Elevated,CommitAdvice.RoomNow);
        }),null,delegate {
            pageFilePending = result == PageFileResult.Verified;
        },delegate {
            if (after != null) after();
            if (result == PageFileResult.Failed) Toast(T("failedTitle"),T("pageFileFailed"),"error");
        });
    }
}
}
