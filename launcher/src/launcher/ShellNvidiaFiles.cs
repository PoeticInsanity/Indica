// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;

namespace Coroq {
internal sealed partial class Shell {
    string neuralHeld;
    static string NeuralFolder { get { return Dlss5.Folder(EngineFolderProbe ?? Engine.Folder,Environment.GetEnvironmentVariable); } }
    NvidiaFiles.State NvidiaState(string name) {
        if (demo && EngineFolderProbe == null && !NvidiaFiles.Imposed.ContainsKey(name)) return NvidiaFiles.Enabled ? NvidiaFiles.State.Verified : NvidiaFiles.State.Unknown;
        return NvidiaFiles.Known(name == NvidiaFiles.NeuralRendering ? NeuralFolder : NvidiaFiles.Folder(Engine.Folder),name);
    }
    string NvidiaFileWhyNot(string name) {
        string key = NvidiaFiles.SentenceKey(NvidiaState(name));
        return key == null ? null : T(key,name);
    }
    string NeuralWhyNot(Dictionary<string,object> caps) {
        string name = NvidiaFiles.NeuralRendering, why = NvidiaFileWhyNot(name);
        if (why == null && NvidiaState(name) == NvidiaFiles.State.OtherVersion && Dlss5.Unlocked(SettingsGpu,caps)) why = T("dlss5NotForRtx40",name);
        return why == null ? null : Follow(why,T("nvidiaFileFolder",Unbroken(NeuralFolder)));
    }
    static List<string> NvidiaFilesInUse(GraphicsSettings g) {
        var names = new List<string> { NvidiaFiles.Dlss };
        if (g != null && g.RayReconstruction) names.Add(NvidiaFiles.RayReconstruction);
        return names;
    }
    void CheckNvidiaFiles() {
        if (demo || !NvidiaFiles.Enabled) return;
        NvidiaFiles.Changed += delegate {
            Dispatcher.BeginInvoke(new Action(delegate { if (page == "details" && detailsTab == "settings") Guard(RefreshSection); }));
        };
        GraphicsSettings g = null;
        try { g = GraphicsSettings.Load(SettingsHome); } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
        var names = NvidiaFilesInUse(g);
        string folder = NvidiaFiles.Folder(Engine.Folder);
        var states = new List<KeyValuePair<string,NvidiaFiles.State>>();
        Task.Run(delegate {
            foreach (string name in names) states.Add(new KeyValuePair<string,NvidiaFiles.State>(name,NvidiaFiles.Verify(folder,name)));
        }).ContinueWith(t => {
            if (t.Exception != null) return;
            Dispatcher.BeginInvoke(new Action(delegate { Guard(delegate { SayNvidiaFiles(states); }); }));
        },TaskScheduler.Default);
    }
    void SayNvidiaFiles(List<KeyValuePair<string,NvidiaFiles.State>> states) {
        var lines = states.Where(s => NvidiaFiles.SentenceKey(s.Value) != null).Select(s => T(NvidiaFiles.SentenceKey(s.Value),s.Key)).ToList();
        if (Diagnostics.Enabled) Diagnostics.LauncherLog(home,"NVIDIA files: " + String.Join(", ",states.Select(s => s.Key + " " + s.Value)));
        if (lines.Count == 0) return;
        EndRepairToast(Toast(T("engineDamagedTitle"),String.Join("\n",lines),"error",Btn(T("repair"),RepairEngine,"Primary",GlyphOf(0xE90F)),true));
    }
}
}
