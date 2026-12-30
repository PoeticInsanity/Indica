// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    bool PortableHeld {
        get {
            return working || playing || warmGame != null || warmQueue.Count > 0 || UpdateWork.Busy ||
                (EngineRunningProbe != null ? EngineRunningProbe() : Product.Engines() != EngineState.None);
        }
    }
    void PortableRow(Panel list) {
        if (!PortableMode.Enabled) return;
        bool on = PortableMode.On;
        if (!demo && !on && PortableMode.Reserved) { SettingLine(list,T("portable"),null,T("portableNotHere")); return; }
        string label = T(on ? "portableOff" : "portableOn");
        var change = RowButton(label,on ? (Action)AskLeavePortable : AskPortable);
        WhilePlaying(change); AutomationProperties.SetName(change,label.TrimEnd('\u2026') + ", " + T("portable"));
        SettingLine(list,T("portable"),change,on ? T("portableHere",Product.Shown(PortableMode.Root)) : T("portableHint"));
    }
    void AskPortable() {
        if (demo) return;
        if (PortableHeld) throw new Problem("storageBusy");
        PortableMode.Check();
        Ask(T("portable"),T("portableAsk",Product.Shown(PortableMode.Folder)),T("portableCopy"),EnterPortable);
    }
    void EnterPortable() {
        if (PortableHeld) throw new Problem("storageBusy");
        var reporter = Progressing(T("portable"));
        bool ready = false;
        Work(async delegate {
            var parts = await Task.Run(() => PortableMode.Copy(prefs,home,FormerFolders.Free,reporter.Report));
            string settings = prefs.Snapshot();
            await Task.Run(() => PortableMode.Finish(parts,settings));
            ready = true;
        },T("busy"),null,delegate { if (ready) StartAgain("--after-agent settings:storage"); });
    }
    void AskLeavePortable() {
        if (demo) return;
        if (PortableHeld) throw new Problem("storageBusy");
        Ask(T("portable"),T("portableOffAsk",Path.GetFileName(PortableMode.Aside()),T("gameTabSaves")),T("portableOff").TrimEnd('\u2026'),delegate {
            if (PortableHeld) throw new Problem("storageBusy");
            StartAgain(PortableMode.LeaveArgument);
        });
    }
    internal void StillPortable(Exception why) { Toast(T("failedTitle"),locale.Error(why),"error",null,true); }
}
}
