// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;

namespace Coroq {
internal sealed class ShaderPrep {
    internal const string Switch = "COROQ_PREP_PER_CONSOLE";
    internal static bool PerConsole { get { return Product.Enabled(Switch); } }

    public string shaders { get; set; }
    public int pipelines { get; set; }
    public int prepared { get; set; }
    public int gamesSincePrep { get; set; }
    public string gamesKey { get; set; }
    public int waiting { get; set; }
    public int manifestTotal { get; set; }
    public bool manifestRefused { get; set; }
    public int manifestBuildable { get; set; }
    public int manifestWaiting { get; set; }
    public int fullLeft { get; set; }
    public bool fullChecked { get; set; }
    public int essentialTotal { get; set; }
    public string shaderBuild { get; set; }
    public string shaderDriver { get; set; }
    public string shaderCache { get; set; }
    public string shaderPlace { get; set; }
    public bool autoPrepare { get; set; }
    public bool prepPaused { get; set; }
    public string staleBy { get; set; }
    public Dictionary<string,WarmRetry> prepRetries { get; set; }
    public bool prepPartial { get; set; }
    public int prepMissing { get; set; }
    public int prepFailed { get; set; }
    public int renewed { get; set; }
    public long renewedWork { get; set; }
    public int renewedLongest { get; set; }
    public long prepAt { get; set; }
    public long worldAt { get; set; }
    public long prepCheckedWorldAt { get; set; }
    public long readCutAt { get; set; }
    public ShaderPrep() { shaders = "never"; }

    static readonly KeyValuePair<PropertyInfo,PropertyInfo>[] Pairs = typeof(ShaderPrep).GetProperties()
        .Select(p => new KeyValuePair<PropertyInfo,PropertyInfo>(p,typeof(GameEntry).GetProperty(p.Name))).ToArray();
    internal static IEnumerable<string> Names { get { return Pairs.Select(p => p.Key.Name); } }
    internal static ShaderPrep Of(GameEntry g) {
        var kept = new ShaderPrep();
        foreach (var pair in Pairs) pair.Key.SetValue(kept,pair.Value.GetValue(g,null),null);
        return kept;
    }
    internal void Give(GameEntry g) { foreach (var pair in Pairs) pair.Value.SetValue(g,pair.Key.GetValue(this,null),null); }
    internal bool Blank { get {
        var fresh = new ShaderPrep();
        return Pairs.All(p => Equals(p.Key.GetValue(this,null),p.Key.GetValue(fresh,null)));
    } }
    static bool Short(string s) { return s == null || s.Length <= 128; }
    internal bool Valid { get {
        return GameEntry.ShaderStates.Contains(shaders) && pipelines >= 0 && prepared >= 0 && fullLeft >= 0 && essentialTotal >= 0
            && renewed >= 0 && renewedWork >= 0 && renewedLongest >= 0
            && Short(shaderBuild) && Short(shaderDriver) && Short(shaderCache) && Short(shaderPlace);
    } }
}

internal sealed partial class Shell {
    string warmOn;

    bool MoveTo(GameEntry g,string console) {
        if (g == null || g.console == console) return false;
        g.TakeConsole(console);
        ConsoleMoved(g);
        return true;
    }
    void ConsoleMoved(GameEntry g) {
        if (!ShaderPrep.PerConsole) return;
        bgHeld.Remove(g); prepFailures.Remove(g);
        if (warmGame != g || warmOn == g.console || warmSkip) return;
        ShadersLog("Preparation of " + g.Title + " for " + warmOn + " stopped, what is made is kept: the game is now on " + g.console);
        warmAgain = null; warmYield = true; warmSkip = true;
        UpdateWarm();
    }
    void AfterConsole() { if (ShaderPrep.PerConsole && !GoOnPreparing()) RefreshWarm(); LookForEmptied(true); }
    void TakeAskedConsole(GameEntry g) {
        if (!ShaderPrep.PerConsole) return;
        try {
            var asked = GraphicsFor(g);
            if (asked.ConsoleRequest == null) return;
            if (asked.TakeConsoleRequest(g,TitleHome(g))) { ConsoleMoved(g); Persist(); }
            SharedWritten();
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }

    string BenchConsole(GameEntry g) { return BenchStandard.Valid(prefs.benchStandard) ? BenchStandard.Console : g.console; }
    bool PrepIncompleteOn(GameEntry g,string console,bool essentialOnly = false) {
        return g.Is(console,x => PrepIncomplete(x,ShaderPrep.PerConsole && warmOn != null && warmOn != x.console ? null : warmGame,essentialOnly));
    }
}
}
