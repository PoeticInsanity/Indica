// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

namespace Coroq {
internal sealed partial class Shell {
    static byte[] PagingRecords(long at,string[] paths,uint[] sizes,uint[] most) {
        var bytes = new byte[4096];
        for (int i = 0, from = 0; i < paths.Length; i++) {
            int next = i + 1 < paths.Length ? 128 : 0;
            BitConverter.GetBytes(next).CopyTo(bytes,from);
            BitConverter.GetBytes(sizes[i]).CopyTo(bytes,from + 4);
            BitConverter.GetBytes((ushort)(paths[i].Length * 2)).CopyTo(bytes,from + 16);
            BitConverter.GetBytes(at + from + 40).CopyTo(bytes,from + 24);
            BitConverter.GetBytes(most[i]).CopyTo(bytes,from + 36);
            Encoding.Unicode.GetBytes(paths[i]).CopyTo(bytes,from + 40);
            from += next;
        }
        return bytes;
    }

    internal static void PageFileDiskChecks(string home) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("pageFileDisk: " + what); };
        const long G = 1L << 30, at = 0x7ff600000000;
        const uint pages = 1 << 18;
        Func<string,long> room = root => root == @"C:\" ? 6 * G : root == @"D:\" ? 200 * G : -1, total = root => 500 * G;
        var two = PagingRecords(at,new[]{ @"\??\c:\pagefile.sys",@"\??\D:\pagefile.sys" },new[]{ 8 * pages,2 * pages },new[]{ 48 * pages,20 * pages });
        var read = PageFileRoom.Read(two,256,at,room,total);
        need(read.Count == 2 && read[0].Drive == "C:" && read[0].Size == 8 * G && read[0].Most == 48 * G && read[0].Growth == 5 * G && read[0].Held == 35 * G && read[0].Volume == 500 * G
            && read[1].Drive == "D:" && read[1].Growth == 18 * G && read[1].Held == 0,"two paging files");
        Func<byte[],int,long,bool> unread = (bytes,used,from) => PageFileRoom.Read(bytes,used,from,room,total) == null;
        need(unread(two,60,at) && unread(two,256,at + 4096) && unread(new byte[4096],0,at) && unread(PagingRecords(at,new[]{ @"\Device\x" },new[]{ pages },new[]{ pages }),64,at)
            && unread(PagingRecords(at,new[]{ @"\??\E:\pagefile.sys" },new[]{ pages },new[]{ pages }),80,at),"records Windows did not finish, or a drive that gives no figure");
        var here = PageFileRoom.Now();
        need(here != null && here.All(f => f.Size > 0 && f.Drive.Length == 2 && f.Growth >= 0 && f.Volume > f.Size),"the paging files of this PC");

        var managed = new[]{ @"?:\pagefile.sys" };
        Func<long,long,long,long,bool,List<PageFileRoom>> file = (size,most,free,volume,alone) => new List<PageFileRoom> {
            new PageFileRoom { Drive = "C:", Size = size * G, Most = most * G, Free = free * G, Volume = volume * G, Alone = alone } };
        var en = new Locale("en");
        Func<long,List<PageFileRoom>,HardwareCheck> row = (free,files) => CommitAdvice.Check(16 * G,24 * G,free * G,managed,en,files);
        var full = row(14,file(8,48,6,500,false));
        need(CommitAdvice.Warns(full) && full.Fix == CheckFix.FreeSpace && full.Value == en.T("commitRoom",34,19) && full.Advice == en.T("commitDiskFull","C:",15),"16 GB of RAM and 6 GB left on C: " + full.Value + " / " + full.Advice);
        need(!CommitAdvice.Warns(row(14,file(8,48,13,500,false))) && CommitAdvice.Warns(row(14,file(8,48,12,500,false))),"from 13 GB left on C:");
        need(row(14,file(8,48,60,500,false)).Value == en.T("commitManaged",34) && row(14,null).State == CheckState.Ok && row(14,new List<PageFileRoom>()).State == CheckState.Ok,"enough room, or a file nobody can read");
        var small = row(14,file(8,14,60,112,false));
        need(CommitAdvice.Warns(small) && small.Fix == CheckFix.PagingDrive && small.Advice.StartsWith(en.T("commitOtherDrive","C:"),StringComparison.Ordinal) && small.Advice.Contains(en.T("commitPath")),"a drive too small: " + small.Advice);
        var only = row(14,file(8,14,60,112,true));
        need(CommitAdvice.Warns(only) && only.Fix == CheckFix.None && only.Advice == en.T("commitCloseApps"),"a drive too small, the only one of the PC: " + only.Advice);
        need(row(14,file(8,8,60,500,false)).Value == en.T("commitManaged",34),"a fixed size given back to Windows, before the restart");
        need(CommitAdvice.Check(8 * G,12 * G,7 * G,managed,en,file(4,24,100,500,false)).State == CheckState.Ok,"8 GB of RAM and room on the drive");
        need(CommitAdvice.Check(32 * G,37 * G,27 * G,managed,en,file(5,96,5,500,false)).State == CheckState.Ok
            && CommitAdvice.Check(32 * G,37 * G,27 * G,managed,en,file(5,96,5,500,false),CommitAdvice.SessionBytes).Advice == en.T("commitDiskFull","C:",3),"32 GB of RAM and 5 GB left: said after a stop for want of memory only");
        Environment.SetEnvironmentVariable(CommitAdvice.DiskSwitch,"0");
        try { need(row(14,file(8,48,6,500,false)).State == CheckState.Ok,"switch off"); }
        finally { Environment.SetEnvironmentVariable(CommitAdvice.DiskSwitch,null); }

        UiContext();
        Motion.Still = true;
        var before = CommitRowProbe; var probe = OpenProbe;
        var opened = new List<string>();
        try {
            OpenProbe = opened.Add;
            foreach (string code in Locale.Codes) {
                var p = new Preferences { onboarded = true, language = code };
                var shell = new Shell(home,p,false) { hardware = Hardware.Sample() };
                foreach (var pc in new[]{ file(8,48,6,500,false), file(8,14,60,112,false), file(8,14,60,112,true) }) {
                    CommitRowProbe = () => CommitAdvice.Check(16 * G,24 * G,14 * G,managed,shell.locale,pc);
                    var said = CommitRowProbe();
                    string word = shell.FixWord(said), what = code + ", " + said.Fix + ": ";
                    string page = said.Fix == CheckFix.FreeSpace ? StoragePage : said.Fix == CheckFix.PagingDrive ? PerformanceOptions : null;
                    bool played = false;
                    shell.overlay.Children.Clear();
                    shell.AskCommit(said,delegate { played = true; });
                    need(LogicalTexts(shell.overlay).Contains(said.Advice) && !LogicalTexts(shell.overlay).Contains(shell.T("memoryBody")),what + "before Play");
                    var buttons = LogicalAll<Button>(shell.overlay).ToList();
                    need(!buttons.Any(b => NameOf(b) == shell.T("memoryFix")),what + "Windows already manages the file");
                    opened.Clear();
                    if (page != null) buttons.Single(b => NameOf(b) == word).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    need(opened.SequenceEqual(page == null ? new string[0] : new[]{ page }) && !played,what + word + " opens " + String.Join(",",opened));
                    shell.overlay.Children.Clear();
                    shell.AskCommit(said,delegate { played = true; });
                    LogicalAll<Button>(shell.overlay).Single(b => NameOf(b) == shell.T("playAnyway")).RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
                    need(played,what + "play anyway");
                    var fact = ReadyChecks.Rows(new ReadyFacts { Words = shell.locale, Size = shell.Size, Today = DateTime.Today, Pc = shell.hardware, Cache = home, SystemDrive = "C:", Commit = CommitRowProbe() })
                        .Single(c => c.Key == "commit");
                    need(fact.Fix == said.Fix && fact.Advice == said.Advice,what + "the row of the checks");
                    var found = StartObstacle.Behind("stopMemory",false,new[]{ said },home,"C:",null);
                    need(page == null ? found.Action == StartObstacle.Act.None : shell.T(StartObstacle.ActionKey(found.Action)) == word,what + "the same button after a stop");
                    var crash = new Crash { Game = p.library.FirstOrDefault(), Code = 1, EngineCode = 6, Cause = "out-of-memory", Summary = "The game ran out of memory.", Duration = TimeSpan.FromMinutes(9), Detail = "a line" };
                    crash.Hints.Add("pagefile");
                    shell.overlay.Children.Clear();
                    shell.BuildStopped(crash);
                    need(LogicalTexts(shell.overlay).Contains(said.Advice),what + "after a stop, " + String.Join(" | ",LogicalTexts(shell.overlay)));
                }
            }
        } finally { CommitRowProbe = before; OpenProbe = probe; }
        Console.WriteLine("pageFileDisk: the paging files of Windows and the room their drives leave them; before Play, in the checks and after a stop, in " + Locale.Codes.Length + " languages; " + here.Count + " file(s) on this PC");
    }
}
}
