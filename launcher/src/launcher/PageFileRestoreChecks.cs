// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal static class PageFileRestoreChecks {
    static void Need(bool ok,string what) {
        if (!ok) throw new InvalidOperationException("pageFileRestore: " + what);
    }

    internal static void Run(string home) {
        var files = new[]{@"C:\pagefile.sys 4096 4096",@"E:\pagefile.sys 1024 1024"};
        var managed = new[]{@"?:\pagefile.sys"};
        var mixed = new[]{@"C:\pagefile.sys 0 0",files[1]};
        Func<string[],long?> low = entries => 12L << 30;
        int calls = 0;
        Func<string,string,int> succeed = (program,args) => {
            calls++;
            var start = WindowsPowerShell.StartInfo(program,args);
            Need(start.UseShellExecute && start.Verb == "runas" && start.WorkingDirectory == Environment.SystemDirectory
                && start.FileName == Path.Combine(Environment.SystemDirectory,@"WindowsPowerShell\v1.0\powershell.exe"),"system elevation");
            string command = DefenderChecks.Command(args);
            Need(command == PageFileRestore.Command && start.WindowStyle == System.Diagnostics.ProcessWindowStyle.Normal
                && command.Contains("Get-CimInstance -ClassName Win32_ComputerSystem")
                && command.Contains("Set-CimInstance -InputObject $pc -Property @{AutomaticManagedPagefile = $true}")
                && command.Contains("Get-CimInstance -ClassName Win32_PageFileSetting")
                && command.Contains("if ($file.InitialSize -gt 0) {") && !command.Contains("$files.Count")
                && command.Contains("@{InitialSize = [uint32]0; MaximumSize = [uint32]0}")
                && command.Contains("$file.InitialSize -ne 0 -or $file.MaximumSize -ne 0")
                && command.Contains("$true -ne (Get-CimInstance -ClassName Win32_ComputerSystem).AutomaticManagedPagefile")
                && !command.Contains("Remove-") && !command.Contains("Restart-") && !command.Contains("pagefile.sys"),"scoped command and readback");
            return 0;
        };
        var ample = new[]{@"C:\pagefile.sys 32768 32768"};
        foreach (long? margin in new long?[]{null,-1,CommitAdvice.SessionBytes,51L << 30}) {
            Need(PageFileRestore.Notice(ample,false,margin) == PageFileNotice.None,"no warning with enough or unknown headroom");
            Need(PageFileRestore.Restore(() => ample,succeed,entries => margin) == PageFileResult.Unchanged && calls == 0,
                "recheck margin before elevation");
        }
        Need(PageFileRestore.Notice(ample,false,CommitAdvice.SessionBytes - 1) == PageFileNotice.Fixed,"one byte short");
        Need(PageFileRestore.Notice(new[]{files[0]},false,low(null)) == PageFileNotice.Fixed,"small fixed file under pressure");
        Need(PageFileRestore.Notice(files,true,low(null)) == PageFileNotice.Fixed,"fixed again after a restore");
        foreach (var entries in new[]{null,managed,mixed,new[]{@"C:\pagefile.sys 0 0"},
            new[]{@"C:\pagefile.sys"},new[]{@"C:\pagefile.sys 0 4096"},new[]{"bad"}}) {
            Need(PageFileRestore.Notice(entries,false,low(entries)) == PageFileNotice.None,"no size chosen by the player");
            Need(PageFileRestore.Restore(() => entries,succeed,low) == PageFileResult.Unchanged,"stale button");
        }
        Need(calls == 0,"no implicit elevation");
        int reads = 0;
        foreach (var entries in new[]{new string[0],new[]{""},new[]{@"C:\pagefile.sys 16 32"}}) {
            Need(PageFileRestore.Notice(entries,false,low(entries)) == PageFileNotice.Fixed
                && PageFileRestore.Notice(entries,false,CommitAdvice.SessionBytes) == PageFileNotice.None,"no paging file, or a range: said when memory is short");
            reads = calls = 0;
            Need(PageFileRestore.Restore(() => ++reads == 1 ? entries : managed,succeed,low) == PageFileResult.Verified && calls == 1,"given back to Windows");
        }
        reads = 0;
        Need(PageFileRestore.Restore(() => { reads++; return files; },delegate {
            throw new Win32Exception(1223);
        },low) == PageFileResult.Refused && reads == 1 && PageFileRestore.Notice(files,false,low(null)) == PageFileNotice.Fixed,"UAC refused");
        Need(PageFileRestore.Restore(() => files,delegate { throw new Win32Exception(5); },low) == PageFileResult.Failed,"access denied");
        foreach (int code in new[]{-1,1,2,3})
            Need(PageFileRestore.Restore(() => files,delegate { return code; },low) == PageFileResult.Failed,"command failed " + code);
        Need(PageFileRestore.Restore(() => files,succeed,low) == PageFileResult.Failed,"still fixed after exit zero");
        foreach (var after in new[]{null,new string[0],new[]{"bad"},mixed,new[]{@"C:\pagefile.sys 0 4096"}}) {
            reads = 0;
            Need(PageFileRestore.Restore(() => ++reads == 1 ? files : after,succeed,low) == PageFileResult.Failed,"unverified result");
        }
        foreach (var after in new[]{managed,new[]{@"C:\pagefile.sys 0 0",@"E:\pagefile.sys 0 0"}}) {
            reads = calls = 0;
            Need(PageFileRestore.Restore(() => ++reads == 1 ? files : after,succeed,low) == PageFileResult.Verified
                && reads == 2 && calls == 1 && PageFileRestore.Notice(after,true,null) == PageFileNotice.Restart,"verified restart");
        }
        const string set = "function Set-CimInstance { param($InputObject,$Property) foreach ($key in $Property.Keys) { $InputObject.$key = $Property[$key] }; 'set ' + (($Property.Keys | Sort-Object) -join ' ') }; ";
        Action<string,string,string,int,string> played = (what,pc,change,code,lines) => {
            string said;
            int got = DefenderChecks.Played("function Get-CimInstance { param($ClassName) if ($ClassName -eq 'Win32_ComputerSystem') { $script:onePc } else { $script:someFiles } }; "
                + "$script:onePc = [pscustomobject]@{AutomaticManagedPagefile = " + pc + "; " + change + PageFileRestore.Command,out said);
            Need(got == code && String.Join(", ",said.Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries)) == lines,what + ": PowerShell ended with " + got + ", " + said);
        };
        const string two = "$false}; $script:someFiles = @([pscustomobject]@{InitialSize = 4096; MaximumSize = 4096},[pscustomobject]@{InitialSize = 1024; MaximumSize = 2048})";
        played("two fixed files given back",two,set,0,"set AutomaticManagedPagefile, set InitialSize MaximumSize, set InitialSize MaximumSize");
        played("no paging file at all","$false}; $script:someFiles = @()",set,0,"set AutomaticManagedPagefile");
        played("already managed by Windows","$true}; $script:someFiles = @()",set,2,"");
        played("a file whose size Windows chooses","$false}; $script:someFiles = @([pscustomobject]@{InitialSize = 0; MaximumSize = 0})",set,2,"");
        played("a change that Windows refuses",two,"function Set-CimInstance { throw 'refused' }; ",1,"");
        played("a change that does nothing",two,"function Set-CimInstance { }; ",3,"");
        Shell.PageFileWindowChecks(home,Need);
        Environment.SetEnvironmentVariable(CommitAdvice.HeadroomSwitch,"0");
        try {
            Need(PageFileRestore.Notice(ample,false,51L << 30) == PageFileNotice.Fixed,"size-based banner");
        } finally { Environment.SetEnvironmentVariable(CommitAdvice.HeadroomSwitch,null); }
        foreach (string key in new[]{PageFileRestore.Switch,CommitAdvice.Switch}) {
            Environment.SetEnvironmentVariable(key,"0");
            calls = 0;
            Need(PageFileRestore.Notice(files,false,low(null)) == PageFileNotice.None && PageFileRestore.Notice(managed,true,null) == PageFileNotice.None
                && PageFileRestore.Restore(() => files,succeed,low) == PageFileResult.Unchanged && calls == 0,"disabled " + key);
            Environment.SetEnvironmentVariable(key,null);
        }
        Console.WriteLine("pageFileRestore: headroom rechecked, simulated UAC, both home views, 7 languages, switches off");
    }
}

internal sealed partial class Shell {
    internal static void PageFileWindowChecks(string home,Action<bool,string> need) {
        UiContext();
        Motion.Still = true;
        foreach (string code in Locale.Codes) {
            var p = new Preferences { onboarded = true, language = code };
            var shell = new Shell(home,p,true);
            shell.current = p.library[0];
            need(shell.locale.Code == code && shell.T("pageFileFailed").Length > 0,code + " language");
            foreach (string viewName in new[]{"library","details"}) {
                shell.page = viewName;
                shell.demoPageFile = DemoPageFileNotice(viewName + "-pagefile-room");
                shell.RenderPage(false);
                need(shell.shownPageFile == PageFileNotice.None && !LogicalTexts(shell.stage).Contains(shell.T("pageFileRestore")),
                    code + " adequate fixed file on " + viewName);
                shell.demoPageFile = DemoPageFileNotice(viewName + "-pagefile");
                shell.playing = true;
                need(shell.ReadPageFileNotice() == PageFileNotice.None,"session already in progress");
                shell.playing = false;
                shell.warmGame = shell.current;
                need(shell.ReadPageFileNotice() == PageFileNotice.None,"preparation in progress");
                shell.warmGame = null;
                shell.RenderPage(false);
                var action = Logical(shell.stage).OfType<Button>().SingleOrDefault(b => NameOf(b) == shell.T("pageFileRestore"));
                need(shell.shownPageFile == PageFileNotice.Fixed && (action != null) == (viewName == "library"),code + " one button, in the library's line; the game page keeps it among its checks");
                if (action != null) {
                    var red = Logical(shell.stage).OfType<Border>().FirstOrDefault(b => b.Background == shell.P("DangerSoft") && LogicalTexts(b).Contains(shell.T("commitGateTitle")));
                    need(red != null && (red.ToolTip as string) == shell.T("pageFileConsent") && Logical(red).Contains(action),code + " red line with consent");
                    action.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    need(!shell.working && shell.shownPageFile == PageFileNotice.Fixed,"inert demo");
                }
                shell.demoPageFile = DemoPageFileNotice("library-pagefile-restart");
                shell.RenderPage(false);
                need(Logical(shell.stage).OfType<Border>().Any(b => b.Background == shell.P("AmberSoft")
                    && LogicalTexts(b).Contains(shell.T("pageFileRestart"))) && !LogicalTexts(shell.stage).Contains(shell.T("pageFileRestore")),
                    code + " restart without action");
                shell.demoPageFile = PageFileNotice.None;
                shell.RenderPage(false);
                need(!LogicalTexts(shell.stage).Contains(shell.T("commitGateTitle")) && !LogicalTexts(shell.stage).Contains(shell.T("pageFileRestart")),
                    code + " managed silently");
            }
        }
        try {
            int asked = 0, ended = 0;
            PageFileRestoreProbe = delegate { asked++; return PageFileResult.Verified; };
            var elsewhere = new Shell(home,new Preferences { onboarded = true, language = "en" },true);
            elsewhere.page = "settings"; elsewhere.RenderPage(false);
            elsewhere.demoPageFile = PageFileNotice.Fixed;
            need(elsewhere.shownPageFile == PageFileNotice.None,"no notice drawn on the settings");
            elsewhere.RestorePageFile(delegate { ended++; });
            Pump(() => ended == 1,5000);
            need(asked == 1 && ended == 1 && elsewhere.pageFilePending,"given back to Windows from another page: asked " + asked + ", ended " + ended);
            elsewhere.demoPageFile = PageFileNotice.None;
            elsewhere.RestorePageFile(delegate { ended++; });
            need(asked == 1 && ended == 2,"nothing left to give back: nothing asked, the page told");
        } finally { PageFileRestoreProbe = null; }
    }
}
}
