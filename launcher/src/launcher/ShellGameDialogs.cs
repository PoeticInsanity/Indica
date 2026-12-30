// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal sealed partial class Shell {
    void AskMemory(HardwareCheck room,Action proceed,Action closed = null) {
        var sheet = OpenSheet(T("memoryTitle"),room.Value,560);
        if (closed != null) sheet.Closed = closed;
        if (room.ByWindows) {
            StopLine(sheet.Body,room.Advice,"Ink",12);
            Button cancel = Btn(T("cancel"),sheet.Close,"Ghost"), play = Btn(T("playAnyway"),delegate { sheet.Closed = null; sheet.Close(); proceed(); },"Button");
            if (room.Fix == CheckFix.None) sheet.Foot(cancel,play);
            else sheet.Foot(cancel,play,Btn(FixWord(room),delegate { sheet.Close(); FixCheck(room,null); },"Primary"));
            return;
        }
        StopLine(sheet.Body,T("memoryBody"),"Ink",12);
        StopLine(sheet.Body,T("pageFileConsent"),"Muted",8);
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),Btn(T("playAnyway"),delegate { sheet.Closed = null; sheet.Close(); proceed(); },"Button"),
            Btn(T("memoryFix"),delegate { sheet.Close(); LetWindowsManagePageFile(); },"Primary"));
    }
    void AskFiles(HardwareCheck row,GameEntry g,Action proceed) {
        row.Fix = CheckFix.OpenGame;
        var sheet = OpenSheet(row.Label,row.Value,560);
        StopLine(sheet.Body,row.Advice,"Ink",12);
        sheet.Foot(Btn(T("cancel"),sheet.Close,"Ghost"),Btn(T("playAnyway"),delegate { sheet.Close(); proceed(); },"Button"),
            Btn(FixWord(row),delegate { sheet.Close(); FixCheck(row,g); },"Primary"));
    }
    void Remove(GameEntry g) {
        if (working || g == warmGame) return;
        Ask(T("removeGameTitle",g.Title),T("removeGameBody"),T("removeGameDo"),delegate {
            if (demo) return;
            prefs.library.Remove(g); warmQueue.Remove(g);
            Persist(); page = "library"; Draw();
        },true);
    }
}
}
